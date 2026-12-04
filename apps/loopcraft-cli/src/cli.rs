//! The command line of `loopcraft-cli`. The doc comments are the `--help` text.

use std::path::PathBuf;
use std::str::FromStr;

use clap::{ArgGroup, Args, Parser, Subcommand, ValueEnum};
use loopcraft_engine::package::{Range, Tail};
use serde_json::Value;

use crate::error::{BadJson, BadLevel, BadPatterns, BadTail, BadTicks, UnknownDemo};

/// LoopCraft without a window: render, inspect, run commands, convert audio and serve MCP.
///
/// Follows RFC-0018 (command-line conventions). Exit codes: 0 done, 1 the command failed, 2 usage error.
#[derive(Debug, Parser)]
#[command(name = "loopcraft-cli", version, propagate_version = true, arg_required_else_help = true)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List every command with its parameters.
    Commands {
        /// Print the list as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Print a project's state as JSON.
    #[command(group(ArgGroup::new("source").required(true).args(["project", "demo"])))]
    Info(Source),
    /// Run commands on a project (a new one when none is given).
    ///
    /// A script holds one '<command> [json params]' per line, with variables, repeats and `stop if`
    /// (see docs/manual/scripts.md); each runs whole or not at all. Results are printed as JSON lines.
    Run(RunArgs),
    /// Render to a WAV, FLAC or MP3 file, or to one WAV per mixer track.
    ///
    /// The output is FLAC when it ends in .flac (16 or 24 bits) and MP3 when it ends in .mp3
    /// (32000, 44100 or 48000 Hz), else WAV. The song is rendered when the project has an
    /// arrangement, else (or with --pattern) its first pattern.
    Render(RenderArgs),
    /// Convert audio to WAV, a MIDI file to a project, or a project to a MIDI file.
    ///
    /// Audio: decodes WAV, AIFF, FLAC, MP3, Ogg Vorbis, AAC/M4A, ALAC or CAF and writes WAV.
    /// MIDI to project: a channel for each track (or MIDI channel, or one for all), one pattern (or
    /// one every N bars, or from marker to marker), the tempo map, time signature and markers. What
    /// the project has no place for is listed as `dropped`, and warnings go to stderr.
    /// Project or MIDI to MIDI: the song when there is an arrangement, else (or with --what pattern)
    /// its first pattern.
    Convert(ConvertArgs),
    /// Serve the Model Context Protocol on stdio: headless, or bridged to a running app.
    ///
    /// A running app is started with `loopcraft --control <port>`; bridging adds the UI tools.
    Mcp(McpArgs),
    /// Send one control-channel request to a running app and print the reply.
    Control(ControlArgs),
}

/// Where a project comes from: a file, or a demo song.
#[derive(Debug, Args)]
pub struct Source {
    /// The project file to open.
    pub project: Option<PathBuf>,
    /// Open a demo song instead (first-light, after-hours, rainy-window or tide-pools; First Light
    /// without a name).
    #[arg(long, value_name = "SONG", num_args = 0..=1, conflicts_with = "project", value_parser = demo_name)]
    pub demo: Option<Option<String>>,
}

#[derive(Debug, Args)]
pub struct RunArgs {
    #[command(flatten)]
    pub source: Source,
    /// A command to run, as '<command> [json params]'. Repeatable; runs in order with --script.
    #[arg(short = 'c', value_name = "COMMAND")]
    pub commands: Vec<String>,
    /// A script file to run. Repeatable; runs in order with -c.
    #[arg(long = "script", value_name = "FILE")]
    pub scripts: Vec<PathBuf>,
    /// Save the project afterwards, to PATH or to where it was opened from.
    #[arg(long, value_name = "PATH", num_args = 0..=1)]
    pub save: Option<Option<PathBuf>>,
}

#[derive(Debug, Args)]
#[command(group(ArgGroup::new("target").required(true).args(["out", "stems"])))]
pub struct RenderArgs {
    #[command(flatten)]
    pub source: Source,
    /// The file to write: out.wav, out.flac or out.mp3.
    #[arg(short = 'o', value_name = "FILE")]
    pub out: Option<PathBuf>,
    /// Write one WAV per mixer track into this folder instead.
    #[arg(long, value_name = "FOLDER")]
    pub stems: Option<PathBuf>,
    /// Render the first pattern instead of the song.
    #[arg(long, conflicts_with = "mode")]
    pub pattern: bool,
    /// What to render.
    #[arg(long, value_enum)]
    pub mode: Option<RangeArg>,
    /// Sample rate in Hz.
    #[arg(long, value_name = "HZ", value_parser = clap::value_parser!(u32).range(1..))]
    pub rate: Option<u32>,
    /// Bits per sample.
    #[arg(long, value_enum)]
    pub bits: Option<Bits>,
    /// MP3 bitrate in kbit/s (192 unless given).
    #[arg(long, value_enum)]
    pub kbps: Option<Kbps>,
    /// How long effects may ring on after the end: seconds (4), `cut` to end on the last bar, or
    /// `wrap` to mix the remainder into the start for a seamless loop.
    #[arg(long, value_name = "SECONDS|cut|wrap")]
    pub tail: Option<TailArg>,
    /// Bring the peak of each file to this level in dBFS (0 or below).
    #[arg(long, value_name = "DBFS", allow_negative_numbers = true, value_parser = level)]
    pub normalize: Option<f32>,
}

#[derive(Debug, Args)]
pub struct ConvertArgs {
    /// The file to read.
    #[arg(value_name = "INPUT")]
    pub input: Option<PathBuf>,
    /// The file to write.
    #[arg(value_name = "OUTPUT")]
    pub output: Option<PathBuf>,
    /// Bits per sample of the WAV file (audio only).
    #[arg(long, value_enum)]
    pub bits: Option<Bits>,
    /// How the MIDI file is split into channels, or with `single` how it is written (MIDI only).
    #[arg(long, value_enum)]
    pub split: Option<SplitArg>,
    /// How the MIDI file becomes patterns: `one`, `perBars:N` or `byMarkers`.
    #[arg(long, value_name = "HOW")]
    pub patterns: Option<PatternsArg>,
    /// Do not take the MIDI file's tempo map.
    #[arg(long)]
    pub no_tempo: bool,
    /// Quantize note starts to a grid of this many ticks.
    #[arg(long, value_name = "TICKS", value_parser = positive)]
    pub quantize: Option<f64>,
    /// Play every channel on this SoundFont's preset of its program instead of a built-in synth.
    #[arg(long, value_name = "FILE")]
    pub soundfont: Option<PathBuf>,
    /// What to write to a MIDI file.
    #[arg(long, value_enum)]
    pub what: Option<What>,
    /// Write what is heard (arpeggios, echoes, layers, swing) instead of the notes as written.
    #[arg(long)]
    pub expand: bool,
}

#[derive(Debug, Args)]
pub struct McpArgs {
    #[command(flatten)]
    pub source: Source,
    /// Bridge to an app started with `loopcraft --control <PORT>`.
    #[arg(long, value_name = "PORT", conflicts_with_all = ["project", "demo"], value_parser = clap::value_parser!(u16).range(1..))]
    pub bridge: Option<u16>,
}

#[derive(Debug, Args)]
pub struct ControlArgs {
    /// The port the app was started with (`loopcraft --control <PORT>`).
    #[arg(value_parser = clap::value_parser!(u16).range(1..))]
    pub port: u16,
    /// The control-channel method.
    pub method: String,
    /// The request's parameters, as JSON.
    #[arg(value_parser = json)]
    pub params: Option<Value>,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum RangeArg {
    Auto,
    Song,
    Pattern,
    Loop,
}

impl From<RangeArg> for Range {
    fn from(value: RangeArg) -> Self {
        match value {
            RangeArg::Auto => Range::Auto,
            RangeArg::Song => Range::Song,
            RangeArg::Pattern => Range::Pattern,
            RangeArg::Loop => Range::Loop,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum Bits {
    #[value(name = "16")]
    B16,
    #[value(name = "24")]
    B24,
    #[value(name = "32")]
    B32,
}

impl Bits {
    pub fn bits(self) -> u8 {
        match self {
            Bits::B16 => 16,
            Bits::B24 => 24,
            Bits::B32 => 32,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum Kbps {
    #[value(name = "128")]
    K128,
    #[value(name = "160")]
    K160,
    #[value(name = "192")]
    K192,
    #[value(name = "256")]
    K256,
    #[value(name = "320")]
    K320,
}

impl Kbps {
    pub fn kbps(self) -> u32 {
        match self {
            Kbps::K128 => 128,
            Kbps::K160 => 160,
            Kbps::K192 => 192,
            Kbps::K256 => 256,
            Kbps::K320 => 320,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum SplitArg {
    #[value(name = "byTrack")]
    ByTrack,
    #[value(name = "byChannel")]
    ByChannel,
    #[value(name = "single")]
    Single,
}

impl SplitArg {
    pub fn as_param(self) -> &'static str {
        match self {
            SplitArg::ByTrack => "byTrack",
            SplitArg::ByChannel => "byChannel",
            SplitArg::Single => "single",
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum What {
    Song,
    Pattern,
}

impl What {
    pub fn as_param(self) -> &'static str {
        match self {
            What::Song => "song",
            What::Pattern => "pattern",
        }
    }
}

/// `--tail`: how effects ring on after the end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TailArg {
    Cut,
    Wrap,
    Seconds(f32),
}

impl TailArg {
    pub fn mode(self) -> Tail {
        match self {
            TailArg::Cut => Tail::Cut,
            TailArg::Wrap => Tail::Wrap,
            TailArg::Seconds(_) => Tail::Leave,
        }
    }
}

impl FromStr for TailArg {
    type Err = BadTail;

    fn from_str(text: &str) -> Result<Self, BadTail> {
        match text {
            "cut" => Ok(TailArg::Cut),
            "wrap" => Ok(TailArg::Wrap),
            _ => text.parse::<f32>().ok().filter(|s| s.is_finite() && *s >= 0.0).map(TailArg::Seconds).ok_or_else(|| BadTail(text.to_string())),
        }
    }
}

/// `--patterns`: how a MIDI file becomes patterns.
#[derive(Clone, Debug, PartialEq)]
pub enum PatternsArg {
    One,
    PerBars(u32),
    ByMarkers,
}

impl PatternsArg {
    pub fn as_param(&self) -> String {
        match self {
            PatternsArg::One => "one".to_string(),
            PatternsArg::PerBars(bars) => format!("perBars:{bars}"),
            PatternsArg::ByMarkers => "byMarkers".to_string(),
        }
    }
}

impl FromStr for PatternsArg {
    type Err = BadPatterns;

    fn from_str(text: &str) -> Result<Self, BadPatterns> {
        match text {
            "one" => Ok(PatternsArg::One),
            "byMarkers" => Ok(PatternsArg::ByMarkers),
            _ => text
                .strip_prefix("perBars:")
                .and_then(|bars| bars.parse::<u32>().ok())
                .filter(|bars| *bars > 0)
                .map(PatternsArg::PerBars)
                .ok_or_else(|| BadPatterns(text.to_string())),
        }
    }
}

fn demo_name(text: &str) -> Result<String, UnknownDemo> {
    match loopcraft_engine::songs::find(text) {
        Some(demo) => Ok(demo.id.to_string()),
        None => Err(UnknownDemo { name: text.to_string(), available: loopcraft_engine::songs::DEMOS.iter().map(|d| d.id).collect::<Vec<_>>().join(", ") }),
    }
}

fn level(text: &str) -> Result<f32, BadLevel> {
    text.parse::<f32>().ok().filter(|v| v.is_finite() && *v <= 0.0).ok_or_else(|| BadLevel(text.to_string()))
}

fn positive(text: &str) -> Result<f64, BadTicks> {
    text.parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0).ok_or_else(|| BadTicks(text.to_string()))
}

fn json(text: &str) -> Result<Value, BadJson> {
    serde_json::from_str(text).map_err(BadJson)
}
