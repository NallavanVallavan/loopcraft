//! The errors of `loopcraft-cli`: a usage error is the user's to fix (exit 2), a failure is not (exit 1).

use std::path::PathBuf;

use clap::error::ErrorKind;
use clap::{Command, CommandFactory};

use crate::cli::Cli;

/// A command that ran and failed.
#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error("{0}")]
    Engine(#[from] loopcraft_engine::Error),
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },
    #[error("{path}: {message}")]
    Audio { path: PathBuf, message: String },
    #[error("{origin}: {source}")]
    Script { origin: String, source: loopcraft_engine::Error },
    #[error("cannot reach the app on port {port}: {source} (start it with `loopcraft --control {port}`)")]
    Unreachable { port: u16, source: std::io::Error },
    #[error("{0}")]
    Control(String),
    #[error("MCP session: {0}")]
    Serve(#[source] std::io::Error),
}

/// A command line the parser accepted but whose parts do not fit together.
#[derive(Debug, thiserror::Error)]
pub enum UsageError {
    #[error("convert needs <input> <output>")]
    ConvertNeedsTwoPaths,
    #[error("convert makes a project or a MIDI file of a MIDI file or a project: '{}' is neither (see `render` for sound)", .input.display())]
    NotNotes { input: PathBuf },
    #[error("convert writes a project (.{extension}) or a MIDI file (.mid) of '{}': see `render` for sound", .input.display())]
    NotAProjectOrMidi { input: PathBuf, extension: &'static str },
    #[error("the output would replace the input: {}", .path.display())]
    OutputIsInput { path: PathBuf },
    #[error("{flags} only apply when converting {to}")]
    FlagNotUsed { flags: &'static str, to: &'static str },
}

impl UsageError {
    /// The error as clap prints it: `error: <message>`, the usage line, exit code 2.
    pub fn into_clap(self) -> clap::Error {
        let mut command: Command = Cli::command();
        command.error(ErrorKind::ArgumentConflict, self)
    }
}

/// A demo song name `--demo` does not know.
#[derive(Debug, thiserror::Error)]
#[error("'{name}' is not a demo song (there are: {available})")]
pub struct UnknownDemo {
    pub name: String,
    pub available: String,
}

/// A `--tail` value that is neither `cut`, `wrap` nor a number of seconds.
#[derive(Debug, thiserror::Error)]
#[error("'{0}' is not `cut`, `wrap` or a number of seconds (0 or more)")]
pub struct BadTail(pub String);

/// A `--normalize` value that is not a level in dBFS at or below 0.
#[derive(Debug, thiserror::Error)]
#[error("'{0}' is not a level in dBFS (0 or below)")]
pub struct BadLevel(pub String);

/// A `--quantize` value that is not a number of ticks above 0.
#[derive(Debug, thiserror::Error)]
#[error("'{0}' is not a number of ticks above 0")]
pub struct BadTicks(pub String);

/// A `--patterns` value that is not `one`, `perBars:N` or `byMarkers`.
#[derive(Debug, thiserror::Error)]
#[error("'{0}' is not `one`, `perBars:N` or `byMarkers`")]
pub struct BadPatterns(pub String);

/// A control-channel parameter that is not JSON.
#[derive(Debug, thiserror::Error)]
#[error("parameters are not JSON: {0}")]
pub struct BadJson(#[source] pub serde_json::Error);
