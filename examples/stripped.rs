//! `cargo run --release --example stripped -- ROOT`: how many of an app's controls the rules would find if none had a
//! name. Lists the others. It changes no file.

use std::path::Path;

use rune_a11y_lint::{Names, read};

#[path = "../tests/stripped/mod.rs"]
mod stripped;

fn main() {
    let root = std::env::args().nth(1).expect("the directory of the app's source");
    let tree = read(Path::new(&root), &Names::default()).unwrap_or_else(|e| panic!("{e:?}"));
    let answer = stripped::check(&tree);
    for m in &answer.missed {
        println!("{} ({})", m.shown, m.key.as_deref().unwrap_or("no literal key"));
    }
    let found = answer.controls - answer.missed.len();
    println!("{found} of {} controls found, by {} findings", answer.controls, answer.findings);
}
