//! Runs the built binary the way CI does.

use std::process::Command;

#[test]
fn prints_its_version() {
    let out = Command::new(env!("CARGO_BIN_EXE_rune-a11y")).arg("--version").output().expect("run rune-a11y");
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), concat!("rune-a11y ", env!("CARGO_PKG_VERSION")));
}

#[test]
fn checking_nothing_is_not_a_pass() {
    let out = Command::new(env!("CARGO_BIN_EXE_rune-a11y")).output().expect("run rune-a11y");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("nothing was checked"));
}
