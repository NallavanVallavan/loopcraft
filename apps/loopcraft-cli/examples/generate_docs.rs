//! Writes shell completions and man pages from the command line's own definition:
//! `cargo run -p loopcraft-cli --example generate_docs -- <out dir>`.
//! Completions for bash, zsh, fish, elvish and PowerShell go to `<out>/completions`, a man page
//! per command to `<out>/man`.

use std::path::{Path, PathBuf};

use clap::CommandFactory;
use clap_complete::Shell;
use loopcraft_cli::Cli;

const NAME: &str = "loopcraft-cli";

fn main() -> std::io::Result<()> {
    let out: PathBuf = std::env::args_os().nth(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("target/cli-docs"));
    let completions = out.join("completions");
    let man = out.join("man");
    std::fs::create_dir_all(&completions)?;
    std::fs::create_dir_all(&man)?;

    for shell in [Shell::Bash, Shell::Zsh, Shell::Fish, Shell::Elvish, Shell::PowerShell] {
        clap_complete::generate_to(shell, &mut Cli::command(), NAME, &completions)?;
    }
    let mut command = Cli::command();
    command.build();
    write_page(&man, NAME, &command)?;
    for sub in command.get_subcommands().filter(|s| s.get_name() != "help") {
        write_page(&man, &format!("{NAME}-{}", sub.get_name()), sub)?;
    }
    Ok(())
}

fn write_page(dir: &Path, name: &str, command: &clap::Command) -> std::io::Result<()> {
    let mut page = Vec::new();
    clap_mangen::Man::new(command.clone().name(name.to_string())).render(&mut page)?;
    std::fs::write(dir.join(format!("{name}.1")), page)
}
