//! The two halves of `scripts/scoreboard.sh` that read the source. `scoreboard mark APP COPY` writes APP's files into COPY
//! with a mark on each element; `scoreboard score APP AUDIT` compares APP's findings with the audit's.
//!
//! Exit code 1: a finding here isn't in the audit. 2: no answer.

use std::path::Path;
use std::process::ExitCode;

use rune_a11y_lint::{Names, read};

#[path = "../tests/scoreboard/mod.rs"]
mod scoreboard;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args.iter().map(String::as_str).collect::<Vec<_>>()) {
        Ok(missing) => ExitCode::from(u8::from(missing > 0)),
        Err(why) => {
            eprintln!("scoreboard: {why}");
            ExitCode::from(2)
        }
    }
}

fn run(args: &[&str]) -> Result<usize, String> {
    let [what @ ("mark" | "score"), app, other] = args else {
        return Err("give it `mark APP COPY` or `score APP AUDIT`".into());
    };
    let tree = read(Path::new(app), &Names::default()).map_err(|e| e.to_string())?;
    if *what == "score" {
        let audit = std::fs::read_to_string(other).map_err(|e| format!("{other}: {e}"))?;
        let score = scoreboard::score(&tree, &audit)?;
        print!("{}", score.show());
        return Ok(score.missing());
    }
    let files = scoreboard::mark(&tree);
    if files.is_empty() {
        return Err(format!("{app}: no element to mark"));
    }
    for (path, text) in files {
        let to = Path::new(other).join(path.strip_prefix(app).map_err(|e| e.to_string())?);
        std::fs::write(&to, text).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    Ok(0)
}
