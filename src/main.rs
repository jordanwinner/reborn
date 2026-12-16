use std::process::ExitCode;

const USAGE: &str = "Usage: reborn [--version | --help]\n\nBring your Linux session back after any crash, power cut or forced shutdown.\n";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["--version" | "-V"] => {
            println!("reborn {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        [] | ["--help" | "-h"] => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        [other, ..] => {
            eprint!("reborn: unknown argument: {other}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
