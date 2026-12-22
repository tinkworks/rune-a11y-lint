//! Finds accessibility mistakes in Rune views from their source, without building the app.

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use rune_a11y_lint::{Chain, Names, Start, Tree, read, rules};

const FOUND: u8 = 1;
/// No answer: nothing was checked.
const NO_ANSWER: u8 = 2;

#[derive(Parser)]
#[command(name = "rune-a11y-lint", version, about)]
struct Cli {
    /// The directory of the app's source, or one file
    root: PathBuf,
    /// List the builder chains instead of checking them
    #[arg(long)]
    chains: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let tree = match read(&cli.root, &Names::default()) {
        Ok(tree) => tree,
        Err(why) => {
            eprintln!("{why}\nrune-a11y-lint: nothing was checked");
            return ExitCode::from(NO_ANSWER);
        }
    };
    // Only tests hold views: the rules would pass over all of them.
    if tree.chains.iter().all(|c| c.test && !cli.chains) {
        eprintln!("{}: no view in {} files\nrune-a11y-lint: nothing was checked", cli.root.display(), tree.files.len());
        return ExitCode::from(NO_ANSWER);
    }
    let findings = if cli.chains { Vec::new() } else { rules::check(&tree) };
    let mut out = String::new();
    if cli.chains {
        tree.chains.iter().for_each(|c| out.push_str(&line(&tree, c)));
    }
    for f in &findings {
        out.push_str(&format!("{}: {} (WCAG {}): {}\n", tree.show(&f.place), f.rule, f.wcag, f.message));
    }
    // A reader that has seen enough (`| head`) closes the pipe: the exit code still answers.
    let _ = io::stdout().write_all(out.as_bytes());
    for u in tree.unread.iter().filter(|u| u.builds) {
        eprintln!("{}: not read: the arguments of `{}!` aren't expressions", tree.show(&u.place), u.name);
    }
    let unseen = tree.chains.iter().filter(|c| matches!(c.start, Start::Unknown { .. })).count();
    eprintln!(
        "{} chains in {} files, {unseen} with a start out of sight; {} macros not read",
        tree.chains.len(),
        tree.files.len(),
        tree.unread.len()
    );
    if findings.is_empty() { ExitCode::SUCCESS } else { ExitCode::from(FOUND) }
}

/// `src/ui.rs:12:5: toolbar: row .key .child`
fn line(tree: &Tree, c: &Chain) -> String {
    let function = c.function.and_then(|f| tree.functions.get(f)).map_or("-", |f| f.name.as_str());
    let start = match &c.start {
        Start::Builder { name, .. } => name.clone(),
        Start::Function { name, .. } => format!("{name}()"),
        Start::Element { name: Some(name), .. } => format!("<{name}>"),
        Start::Element { .. } => "<block>".into(),
        Start::Unknown { name: Some(name), .. } => format!("?{name}()"),
        _ => "?".into(),
    };
    let mut line = format!("{}: {function}: {start}", tree.show(&c.place));
    for call in &c.calls {
        line.push_str(" .");
        line.push_str(&call.name);
    }
    line.push('\n');
    line
}
