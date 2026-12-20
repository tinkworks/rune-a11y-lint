//! Finds accessibility mistakes in Rune views from their source, without building the app.

use std::process::ExitCode;

use clap::Parser;

#[derive(Parser)]
#[command(name = "rune-a11y", version, about)]
struct Cli {}

fn main() -> ExitCode {
    let Cli {} = Cli::parse();
    ExitCode::SUCCESS
}
