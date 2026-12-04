//! `loopcraft-cli`: LoopCraft without a window. The program is [`loopcraft_cli::run`].

fn main() {
    let code = loopcraft_cli::run(std::env::args_os(), &mut std::io::stdout(), &mut std::io::stderr());
    std::process::exit(code);
}
