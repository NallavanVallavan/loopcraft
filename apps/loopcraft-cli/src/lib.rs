//! `loopcraft-cli`: LoopCraft without a window. `main` only wires the process; [`run`] is the program,
//! so tests call it with their own streams.

mod cli;
mod error;

use std::ffi::OsString;
use std::io::{BufReader, Write};
use std::path::Path;

use clap::{CommandFactory, FromArgMatches};
use loopcraft_audiofile::{WavFormat, decode, encode_wav};
use loopcraft_automation::{Backend, Bridge, Headless, serve};
use loopcraft_engine::package::{Format, Range, RenderOptions, Split};
use loopcraft_engine::{COMMANDS, Session};
use serde_json::{Value, json};

pub use cli::Cli;
use cli::{Command, ConvertArgs, McpArgs, RenderArgs, RunArgs, Source, TailArg};
use error::{Failure, UsageError};

/// Exit code of a command that failed.
const FAILED: i32 = 1;

/// Runs the command line `args` (the program name first) and returns the exit code: 0 done, 1 the
/// command failed, 2 a usage error. Results go to `out`, errors and warnings to `err`.
pub fn run(args: impl IntoIterator<Item = OsString>, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let matches = match Cli::command().try_get_matches_from(args) {
        Ok(matches) => matches,
        Err(e) => return finish_clap(e, out, err),
    };
    let cli = match Cli::from_arg_matches(&matches) {
        Ok(cli) => cli,
        Err(e) => return finish_clap(e, out, err),
    };
    // `-c` and `--script` run in the order they were given, which the derive types do not keep.
    let order = matches.subcommand_matches("run").map(run_order).unwrap_or_default();
    match execute(cli.command, &order, out, err) {
        Ok(()) => 0,
        Err(Outcome::Usage(e)) => finish_clap(e.into_clap(), out, err),
        Err(Outcome::Failed(e)) => {
            let _ = writeln!(err, "error: {e}");
            FAILED
        }
    }
}

/// Prints a clap error or help text where clap would (stdout for help and version) and gives its exit code.
fn finish_clap(e: clap::Error, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let text = e.render().to_string();
    // A closed stdout (piping into `head`) is not worth a second error.
    let _ = if e.use_stderr() { write!(err, "{text}") } else { write!(out, "{text}") };
    e.exit_code()
}

enum Outcome {
    Usage(UsageError),
    Failed(Failure),
}

impl<T: Into<Failure>> From<T> for Outcome {
    fn from(value: T) -> Self {
        Outcome::Failed(value.into())
    }
}

/// One step of `run`: a `-c` line or a `--script` file.
enum Step {
    Line(usize),
    Script(usize),
}

fn run_order(matches: &clap::ArgMatches) -> Vec<Step> {
    let mut steps: Vec<(usize, Step)> = Vec::new();
    for (position, index) in matches.indices_of("commands").into_iter().flatten().enumerate() {
        steps.push((index, Step::Line(position)));
    }
    for (position, index) in matches.indices_of("scripts").into_iter().flatten().enumerate() {
        steps.push((index, Step::Script(position)));
    }
    steps.sort_by_key(|(index, _)| *index);
    steps.into_iter().map(|(_, step)| step).collect()
}

fn execute(command: Command, order: &[Step], out: &mut dyn Write, err: &mut dyn Write) -> Result<(), Outcome> {
    match command {
        Command::Commands { json } => {
            if json {
                say(out, Session::default().control("engine.commands", &Value::Null).and_then(Result::ok).unwrap_or_default());
            } else {
                for c in COMMANDS.iter() {
                    say(out, format!("{:<22} {:<28} {}", c.id, c.label, c.params));
                }
            }
        }
        Command::Info(source) => say(out, format!("{:#}", open(&source, err)?.inspect())),
        Command::Run(args) => run_commands(args, order, out, err)?,
        Command::Render(args) => render(args, out, err)?,
        Command::Convert(args) => convert(args, out, err)?,
        Command::Mcp(args) => mcp(args, out, err)?,
        Command::Control(args) => {
            let params = args.params.unwrap_or_else(|| json!({}));
            let mut bridge = Bridge::connect(args.port).map_err(|source| Failure::Unreachable { port: args.port, source })?;
            say(out, bridge.call(&args.method, &params).map_err(Failure::Control)?);
        }
    }
    Ok(())
}

/// Prints a line. A closed pipe (`loopcraft-cli commands | head`) is not worth a panic, which is
/// what `println!` makes of it: the rest of the output is dropped.
fn say(out: &mut dyn Write, line: impl std::fmt::Display) {
    drop(writeln!(out, "{line}"));
}

/// The session a subcommand works on: `--demo`, a project file, or a new project.
fn open(source: &Source, err: &mut dyn Write) -> Result<Session, Failure> {
    let mut session = Session::default();
    if let Some(name) = &source.demo {
        session.execute("file.openDemo", &json!({"name": name}))?;
    } else if let Some(path) = &source.project {
        let opened = session.execute("file.open", &json!({"path": path}))?;
        warn(err, &opened);
    }
    Ok(session)
}

fn warn(err: &mut dyn Write, answer: &Value) {
    for warning in answer["warnings"].as_array().into_iter().flatten() {
        drop(writeln!(err, "warning: {}", warning.as_str().unwrap_or_default()));
    }
}

fn run_commands(args: RunArgs, order: &[Step], out: &mut dyn Write, err: &mut dyn Write) -> Result<(), Failure> {
    let mut session = open(&args.source, err)?;
    // Each -c line and each --script file runs as a script of its own (see `docs/manual/scripts.md`).
    for step in order {
        let (params, origin) = match step {
            Step::Line(i) => (json!({"text": args.commands[*i]}), "-c".to_string()),
            Step::Script(i) => (json!({"path": args.scripts[*i]}), args.scripts[*i].display().to_string()),
        };
        let ran = session.execute("script.run", &params).map_err(|source| Failure::Script { origin, source })?;
        for entry in ran["log"].as_array().into_iter().flatten() {
            let command = entry["text"].as_str().unwrap_or_default().split_whitespace().next().unwrap_or_default();
            say(out, json!({"line": entry["line"], "command": command, "result": entry["result"]["Ok"]}));
        }
    }
    if let Some(save) = args.save {
        let saved = session.execute("file.save", &json!({"path": save}))?;
        say(out, json!({"command": "file.save", "result": saved}));
    }
    Ok(())
}

fn render(args: RenderArgs, out: &mut dyn Write, err: &mut dyn Write) -> Result<(), Failure> {
    let stems = args.stems.as_deref();
    let Some(path) = stems.or(args.out.as_deref()) else { return Ok(()) };
    let defaults = RenderOptions::default();
    let (tail_mode, tail) = match args.tail {
        Some(TailArg::Seconds(seconds)) => (TailArg::Seconds(seconds).mode(), seconds),
        Some(other) => (other.mode(), defaults.tail),
        None => (defaults.tail_mode, defaults.tail),
    };
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    let options = RenderOptions {
        format: match extension.as_str() {
            "flac" if stems.is_none() => Format::Flac,
            "mp3" if stems.is_none() => Format::Mp3,
            _ => Format::Wav,
        },
        mode: if args.pattern { Range::Pattern } else { args.mode.map_or(defaults.mode, Range::from) },
        sample_rate: args.rate.unwrap_or(defaults.sample_rate),
        bits: args.bits.map_or(defaults.bits, cli::Bits::bits),
        bitrate: args.kbps.map_or(defaults.bitrate, cli::Kbps::kbps),
        tail_mode,
        tail,
        normalize: args.normalize,
        split: if stems.is_some() { Split::Tracks } else { Split::Single },
        ..defaults
    };
    // The options are the command's parameters.
    let mut params = json!(options);
    params["path"] = json!(path);
    say(out, open(&args.source, err)?.execute("file.export", &params)?);
    Ok(())
}

/// What a path holds, by its extension.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Midi,
    Project,
    Audio,
}

fn kind(path: &Path) -> Kind {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("mid" | "midi") => Kind::Midi,
        Some(loopcraft_engine::PROJECT_EXTENSION) => Kind::Project,
        _ => Kind::Audio,
    }
}

fn convert(args: ConvertArgs, out: &mut dyn Write, err: &mut dyn Write) -> Result<(), Outcome> {
    let (Some(input), Some(output)) = (&args.input, &args.output) else { return Err(Outcome::Usage(UsageError::ConvertNeedsTwoPaths)) };
    if input == output {
        return Err(Outcome::Usage(UsageError::OutputIsInput { path: input.clone() }));
    }
    // Notes, not sound: a MIDI file or a project in, a project or a MIDI file out.
    if (kind(input), kind(output)) != (Kind::Audio, Kind::Audio) {
        return convert_notes(&args, input, output, out, err);
    }
    let midi_flags = [
        (args.split.is_some(), "--split"),
        (args.patterns.is_some(), "--patterns"),
        (args.no_tempo, "--no-tempo"),
        (args.quantize.is_some(), "--quantize"),
        (args.soundfont.is_some(), "--soundfont"),
        (args.what.is_some(), "--what"),
        (args.expand, "--expand"),
    ];
    if midi_flags.iter().any(|(given, _)| *given) {
        return Err(Outcome::Usage(UsageError::FlagNotUsed {
            flags: "--split, --patterns, --no-tempo, --quantize, --soundfont, --what and --expand",
            to: "notes (a MIDI file or a project)",
        }));
    }
    let format = match args.bits {
        None => WavFormat::default(),
        Some(bits) => WavFormat::from_bits(u64::from(bits.bits())).unwrap_or_default(),
    };
    let ext = input.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    let bytes = std::fs::read(input).map_err(|source| Failure::Io { path: input.clone(), source })?;
    let audio = decode(bytes, ext.as_deref()).map_err(|e| Failure::Audio { path: input.clone(), message: e.to_string() })?;
    std::fs::write(output, encode_wav(&audio, format)).map_err(|source| Failure::Io { path: output.clone(), source })?;
    say(out, json!({"path": output, "sample_rate": audio.sample_rate, "channels": audio.channels.len(), "frames": audio.frames()}));
    Ok(())
}

fn convert_notes(args: &ConvertArgs, input: &Path, output: &Path, out: &mut dyn Write, err: &mut dyn Write) -> Result<(), Outcome> {
    if args.bits.is_some() {
        return Err(Outcome::Usage(UsageError::FlagNotUsed { flags: "--bits", to: "audio to WAV" }));
    }
    let mut session = Session::default();
    let split = args.split.map(cli::SplitArg::as_param);
    let read = match kind(input) {
        Kind::Midi => session.execute(
            "file.importMidi",
            &json!({
                "path": input, "mode": "newProject", "split": split, "patterns": args.patterns.as_ref().map(cli::PatternsArg::as_param),
                "tempo": !args.no_tempo, "quantize": args.quantize, "soundfont": args.soundfont,
            }),
        )?,
        Kind::Project => session.execute("file.open", &json!({"path": input}))?,
        Kind::Audio => return Err(Outcome::Usage(UsageError::NotNotes { input: input.to_path_buf() })),
    };
    let written = match kind(output) {
        Kind::Midi => session.execute(
            "file.exportMidi",
            &json!({
                "path": output, "what": args.what.map(cli::What::as_param),
                "split": split.filter(|s| *s == "single"), "expand": args.expand,
            }),
        )?,
        Kind::Project => session.execute("file.save", &json!({"path": output}))?,
        Kind::Audio => {
            return Err(Outcome::Usage(UsageError::NotAProjectOrMidi { input: input.to_path_buf(), extension: loopcraft_engine::PROJECT_EXTENSION }));
        }
    };
    for answer in [&read, &written] {
        warn(err, answer);
    }
    say(out, json!({"read": read, "written": written}));
    Ok(())
}

fn mcp(args: McpArgs, out: &mut dyn Write, err: &mut dyn Write) -> Result<(), Failure> {
    let mut backend: Box<dyn Backend> = match args.bridge {
        Some(port) => Box::new(Bridge::connect(port).map_err(|source| Failure::Unreachable { port, source })?),
        None => Box::new(Headless(open(&args.source, err)?)),
    };
    serve(backend.as_mut(), BufReader::new(std::io::stdin()), out).map_err(Failure::Serve)
}
