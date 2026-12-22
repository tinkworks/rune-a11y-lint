//! Runs the built binary the way CI does.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The exit code, standard output and standard error of a run in `tests/fixtures`.
fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let out = Command::new(env!("CARGO_BIN_EXE_rune-a11y-lint")).args(args).current_dir(fixtures).output().expect("run rune-a11y-lint");
    let text = |b: Vec<u8>| String::from_utf8(b).expect("UTF-8");
    (out.status.code(), text(out.stdout), text(out.stderr))
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("make a directory");
    dir
}

#[test]
fn prints_its_version() {
    let (code, out, _) = run(&["--version"]);
    assert_eq!((code, out.trim()), (Some(0), concat!("rune-a11y-lint ", env!("CARGO_PKG_VERSION"))));
}

#[test]
fn checking_nothing_is_not_a_pass() {
    assert_eq!(run(&[]).0, Some(2), "no root");
    let (code, _, err) = run(&["no-such-directory"]);
    assert!(code == Some(2) && err.contains("no-such-directory: ") && err.contains("nothing was checked"), "{err}");

    let empty = scratch("empty");
    let root = empty.to_str().expect("UTF-8");
    let (code, _, err) = run(&[root]);
    assert!(code == Some(2) && err.contains("no .rs file"), "{err}");

    std::fs::write(empty.join("lib.rs"), "fn main() {}").expect("write a file");
    let (code, _, err) = run(&[root]);
    assert!(code == Some(2) && err.contains("no view in 1 files"), "{err}");

    std::fs::write(empty.join("tests.rs"), "fn view() -> El { row().role(\"button\") }").expect("write a file");
    let (code, _, err) = run(&[root]);
    assert!(code == Some(2) && err.contains("no view in 2 files"), "only a test's view: {err}");
    assert_eq!(run(&[root, "--chains"]).0, Some(0));
}

#[test]
fn a_file_that_does_not_parse_is_named() {
    let (code, out, err) = run(&["broken"]);
    assert_eq!((code, out.as_str()), (Some(2), ""));
    assert!(err.starts_with("broken/src/lib.rs:") && err.contains("nothing was checked"), "{err}");

    let dir = scratch("bytes");
    std::fs::write(dir.join("a.rs"), b"fn a() {}\xff").expect("write a file");
    std::fs::write(dir.join("b.rs"), "fn b(").expect("write a file");
    let (code, _, err) = run(&[dir.to_str().expect("UTF-8")]);
    assert_eq!(code, Some(2));
    assert!(err.contains("a.rs: isn't UTF-8 text"), "{err}");
}

#[test]
fn every_chain_is_listed_once() {
    let (code, out, err) = run(&["app", "--chains"]);
    assert_eq!(code, Some(0));
    assert_eq!(
        out,
        "\
app/src/lib.rs:7:20: view: col .key .child
app/src/lib.rs:10:13: view: text
app/src/lib.rs:13:16: view: <page> .child
app/src/lib.rs:13:27: view: line()
app/src/lib.rs:15:5: view: <page> .children .children
app/src/lib.rs:15:24: view: el
app/src/lib.rs:15:30: view: row .gap
app/src/lib.rs:17:13: view: row .role .child
app/src/lib.rs:19:24: view: text
app/src/surfaces/mod.rs:4:5: line: row .key .role .focusable .child .on_press
app/src/surfaces/mod.rs:4:60: line: text
"
    );
    assert_eq!(err, "11 chains in 2 files, 0 with a start out of sight; 0 macros not read\n");
}

#[test]
fn a_control_without_a_name_is_found() {
    let (code, out, _) = run(&["unnamed"]);
    let shown: Vec<&str> = out.lines().map(|l| l.split(": ").next().unwrap_or(l)).collect();
    let file = "unnamed/src/lib.rs";
    assert_eq!(shown, [format!("{file}:14:16"), format!("{file}:15:16"), format!("{file}:16:16"), format!("{file}:18:16")], "{out}");
    assert!(out.lines().all(|l| l.contains(": unnamed-control (WCAG 4.1.2): ")), "{out}");
    assert!(out.lines().last().is_some_and(|l| l.contains("needs a reason")), "{out}");
    assert_eq!(code, Some(1));
}

#[test]
fn a_control_with_a_name_or_out_of_sight_is_not() {
    let (code, out, _) = run(&["named"]);
    assert_eq!((code, out.as_str()), (Some(0), ""));
}
