//! Finds accessibility mistakes in Rune views from their source, without building the app.

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use rune_a11y_lint::{Chain, Names, Start, Tree, read, read_some, rules};

mod change;
mod config;

const FOUND: u8 = 1;
/// No answer: nothing was checked.
const NO_ANSWER: u8 = 2;
/// Nothing was checked, because the change touches no view.
const NO_VIEW_CHANGED: u8 = 3;

#[derive(Parser)]
#[command(name = "rune-a11y-lint", version, about)]
struct Cli {
    /// The directory of the app's source, or one file
    root: PathBuf,
    /// List the builder chains instead of checking them
    #[arg(long)]
    chains: bool,
    /// The app's own names for Rune's methods, a TOML file: `[methods]` with `label = ["named"]`
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,
    /// Only what the working tree adds since it left this commit, reading only the files that changed
    #[arg(long, value_name = "REV", conflicts_with = "chains")]
    base: Option<String>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let nothing = |why: String, code: u8| {
        eprintln!("{why}\nrune-a11y-lint: nothing was checked");
        ExitCode::from(code)
    };
    let names = match cli.config.as_deref().map_or_else(|| Ok(Names::default()), config::read) {
        Ok(names) => names,
        Err(why) => return nothing(why, NO_ANSWER),
    };
    let change = match cli.base.as_deref().map(|rev| change::since(&cli.root, rev)).transpose() {
        Ok(change) => change,
        Err(why) => return nothing(why, NO_ANSWER),
    };
    let read = match &change {
        Some(change) => read_some(&cli.root, change.keys().cloned().collect(), &names),
        None => read(&cli.root, &names),
    };
    let tree = match read {
        Ok(tree) => tree,
        Err(why) => return nothing(why.to_string(), NO_ANSWER),
    };
    // Only tests hold views: the rules would pass over all of them.
    if tree.chains.iter().all(|c| c.test && !cli.chains) {
        let root = cli.root.display();
        return match &cli.base {
            Some(rev) => nothing(format!("{root}: the change since {rev} touches no view"), NO_VIEW_CHANGED),
            None => nothing(format!("{root}: no view in {} files", tree.files.len()), NO_ANSWER),
        };
    }
    let mut findings = if cli.chains { Vec::new() } else { rules::check(&tree) };
    if let Some(change) = &change {
        let all = findings.len();
        findings = rules::on_lines(&tree, findings, |file, line| {
            let added = tree.files.get(file).and_then(|file| change.get(&file.path));
            added.is_some_and(|added| added.iter().any(|a| a.contains(&line)))
        });
        eprintln!(
            "{} findings on lines the change doesn't add; what other files say wasn't read, so `missing-glyph` and a \
             control that can't take focus weren't checked",
            all - findings.len()
        );
    }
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
        "{} chains in {} files, {unseen} with a start out of sight; {} other calls out of sight; {} macros not read",
        tree.chains.len(),
        tree.files.len(),
        tree.unseen_calls.len(),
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
