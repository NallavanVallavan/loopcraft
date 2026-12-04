//! The command line's interface, through `run` (RFC-0018 rule 2.7).

use std::ffi::OsString;
use std::path::PathBuf;

use loopcraft_cli::{Cli, run};

struct Ran {
    code: i32,
    out: String,
    err: String,
}

fn cli(args: &[&str]) -> Ran {
    cli_os(std::iter::once("loopcraft-cli").chain(args.iter().copied()).map(OsString::from))
}

fn cli_os(args: impl IntoIterator<Item = OsString>) -> Ran {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(args, &mut out, &mut err);
    Ran { code, out: String::from_utf8_lossy(&out).into_owned(), err: String::from_utf8_lossy(&err).into_owned() }
}

/// A folder of its own, so tests that write files do not meet.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("loopcraft-cli-it-{}-{name}", std::process::id()));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).expect("create scratch folder");
    dir
}

const SUBCOMMANDS: [&str; 7] = ["commands", "info", "run", "render", "convert", "mcp", "control"];

#[test]
fn help_and_version_print_to_stdout_and_succeed() {
    for args in [&["--help"][..], &["-h"], &["--version"], &["-V"], &["help", "render"]] {
        let ran = cli(args);
        assert_eq!(ran.code, 0, "{args:?}");
        assert!(!ran.out.is_empty(), "{args:?}");
        assert!(ran.err.is_empty(), "{args:?}: {}", ran.err);
    }
    assert!(cli(&["--version"]).out.contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn version_works_on_every_subcommand() {
    for sub in SUBCOMMANDS {
        let ran = cli(&[sub, "--version"]);
        assert_eq!((ran.code, ran.out.contains(env!("CARGO_PKG_VERSION"))), (0, true), "{sub}");
    }
}

#[test]
fn no_version_subcommand() {
    assert_eq!(cli(&["version"]).code, 2);
}

#[test]
fn an_unknown_flag_is_a_usage_error_on_every_subcommand() {
    for sub in SUBCOMMANDS {
        let ran = cli(&[sub, "--fromat"]);
        assert_eq!(ran.code, 2, "{sub}");
        assert!(ran.out.is_empty(), "{sub}: nothing on stdout");
        assert!(ran.err.starts_with("error:") && ran.err.contains("--fromat"), "{sub}: {}", ran.err);
    }
}

#[test]
fn no_subcommand_is_a_usage_error_that_shows_the_usage() {
    let ran = cli(&[]);
    assert_eq!(ran.code, 2);
    assert!(ran.err.contains("Usage:"));
}

#[test]
fn a_repeated_flag_is_refused_but_a_repeatable_one_is_taken() {
    assert_eq!(cli(&["render", "--demo", "-o", "a.wav", "-o", "b.wav"]).code, 2);
    let ran = cli(&["run", "-c", "file.demos", "-c", "file.demos"]);
    assert_eq!(ran.code, 0, "{}", ran.err);
    assert_eq!(ran.out.lines().count(), 2);
}

#[test]
fn a_bad_value_is_refused_before_any_file_is_written() {
    let dir = scratch("bad-value");
    let out = dir.join("a.wav");
    let out = out.to_str().expect("utf-8 path");
    for flags in [&["--bits", "20"][..], &["--kbps", "100"], &["--rate", "0"], &["--tail", "soon"], &["--normalize", "3"], &["--mode", "never"]] {
        let mut args = vec!["render", "--demo", "-o", out];
        args.extend_from_slice(flags);
        let ran = cli(&args);
        assert_eq!(ran.code, 2, "{flags:?}: {}", ran.err);
        assert!(!dir.join("a.wav").exists(), "{flags:?}");
    }
}

#[test]
fn negative_numbers_are_taken_where_they_mean_something() {
    let dir = scratch("negative");
    let out = dir.join("a.wav");
    let ran = cli(&["render", "--demo", "-o", out.to_str().expect("utf-8 path"), "--tail", "0.5", "--normalize", "-3"]);
    assert_eq!(ran.code, 0, "{}", ran.err);
    assert!(out.exists());
}

#[test]
fn conflicting_and_missing_flags_are_usage_errors() {
    assert_eq!(cli(&["render", "--demo", "-o", "a.wav", "--pattern", "--mode", "song"]).code, 2);
    assert_eq!(cli(&["render", "--demo", "-o", "a.wav", "--stems", "dir"]).code, 2);
    assert_eq!(cli(&["render", "--demo"]).code, 2, "an output is needed");
    assert_eq!(cli(&["info"]).code, 2, "a project or --demo is needed");
    assert_eq!(cli(&["info", "a.loopproj", "--demo"]).code, 2);
    assert_eq!(cli(&["mcp", "--bridge", "4000", "--demo"]).code, 2);
}

#[test]
fn flags_the_mode_does_not_use_are_refused_before_any_work() {
    let dir = scratch("mode");
    let out = dir.join("a.mid");
    let out = out.to_str().expect("utf-8 path");
    // `--bits` is for audio; converting a project to MIDI has no bits.
    let ran = cli(&["convert", "missing.loopproj", out, "--bits", "16"]);
    assert_eq!(ran.code, 2, "{}", ran.err);
    assert!(!dir.join("a.mid").exists());
    // A MIDI flag on an audio conversion.
    assert_eq!(cli(&["convert", "a.wav", "b.wav", "--quantize", "10"]).code, 2);
    // Neither side is notes.
    assert_eq!(cli(&["convert", "a.txt", "b.txt"]).code, 1, "an unreadable audio input is a failure, not a usage error");
}

#[test]
fn an_output_that_would_replace_its_input_is_refused() {
    let dir = scratch("replace");
    let song = dir.join("song.loopproj");
    let song = song.to_str().expect("utf-8 path");
    assert_eq!(cli(&["run", "--demo", "--save", song]).code, 0);
    let before = std::fs::read(song).expect("saved project");
    let ran = cli(&["convert", song, song]);
    assert_eq!(ran.code, 2, "{}", ran.err);
    assert_eq!(std::fs::read(song).expect("project"), before, "the input is untouched");
}

#[test]
fn convert_needs_both_paths() {
    let ran = cli(&["convert", "a.wav"]);
    assert_eq!(ran.code, 2);
    assert!(ran.err.contains("convert needs <input> <output>"));
}

#[test]
fn a_command_that_fails_exits_1_with_the_error_on_stderr() {
    let ran = cli(&["info", "no-such-file.loopproj"]);
    assert_eq!(ran.code, 1);
    assert!(ran.out.is_empty());
    assert!(ran.err.starts_with("error:"), "{}", ran.err);
}

#[test]
fn an_unreachable_app_is_a_failure_not_a_usage_error() {
    let ran = cli(&["control", "1", "ping"]);
    assert_eq!(ran.code, 1);
    assert!(ran.err.starts_with("error: cannot reach the app on port 1"));
}

#[test]
fn malformed_json_params_are_refused_before_connecting() {
    let ran = cli(&["control", "1", "ping", "{not json"]);
    assert_eq!(ran.code, 2);
    assert!(ran.err.contains("not JSON"));
}

#[test]
fn json_alone_is_on_stdout_with_json() {
    let ran = cli(&["commands", "--json"]);
    assert_eq!(ran.code, 0);
    assert!(ran.err.is_empty());
    assert!(serde_json::from_str::<serde_json::Value>(&ran.out).is_ok(), "stdout is one JSON document");
}

#[test]
fn run_executes_commands_in_the_order_given() {
    let dir = scratch("order");
    let script = dir.join("one.loopscript");
    std::fs::write(&script, "file.demos\n").expect("write script");
    let script = script.to_str().expect("utf-8 path");
    let ran = cli(&["run", "--demo", "-c", "file.demos", "--script", script, "-c", "file.templates"]);
    assert_eq!(ran.code, 0, "{}", ran.err);
    let commands: Vec<String> = ran.out.lines().map(|l| serde_json::from_str::<serde_json::Value>(l).expect("JSON line")["command"].to_string()).collect();
    assert_eq!(commands, ["\"file.demos\"", "\"file.demos\"", "\"file.templates\""]);
}

#[test]
fn a_demo_renders_to_a_file() {
    let dir = scratch("render");
    let out = dir.join("demo.wav");
    let ran = cli(&["render", "--demo", "tide-pools", "-o", out.to_str().expect("utf-8 path"), "--tail", "cut", "--bits", "16"]);
    assert_eq!(ran.code, 0, "{}", ran.err);
    assert!(std::fs::metadata(&out).expect("rendered file").len() > 1000);
    assert!(cli(&["render", "--demo", "no-such-song", "-o", "x.wav"]).err.contains("is not a demo song"));
}

#[cfg(unix)]
#[test]
fn a_path_that_is_not_unicode_reaches_the_command() {
    use std::os::unix::ffi::OsStringExt;
    let name = OsString::from_vec(b"no-such-\xff.loopproj".to_vec());
    let ran = cli_os([OsString::from("loopcraft-cli"), OsString::from("info"), name]);
    assert_eq!(ran.code, 1, "the file is looked for, not refused as an argument: {}", ran.err);
}

#[test]
fn completions_and_man_pages_come_from_the_same_command() {
    use clap::CommandFactory;
    let mut command = Cli::command();
    command.build();
    for sub in command.get_subcommands() {
        let mut page = Vec::new();
        clap_mangen::Man::new(sub.clone()).render(&mut page).expect("man page");
        assert!(!page.is_empty(), "{}", sub.get_name());
    }
    for shell in [clap_complete::Shell::Bash, clap_complete::Shell::Zsh, clap_complete::Shell::Fish] {
        let mut script = Vec::new();
        clap_complete::generate(shell, &mut Cli::command(), "loopcraft-cli", &mut script);
        assert!(String::from_utf8_lossy(&script).contains("render"), "{shell}");
    }
}
