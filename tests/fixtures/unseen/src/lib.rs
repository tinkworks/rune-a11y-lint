//! What a view or a spec gets from where the reader can't see.

use rune::{AppSpec, El, col, row};

fn list(s: &State, given: impl Fn(u8) -> El) -> El {
    let make = s.maker;
    // Seen: a closure that gives an element, and one that doesn't.
    let line = || row();
    let double = |n: u8| n * 2;
    let list = col().child((s.make)()).child(make()).child(line()).gap(double(2));
    let first = given(1);
    list.child(first)
}

fn begun(s: &State) {
    (s.make)().key("made");
}

fn poll() {}

fn specs(base: AppSpec) {
    // The fields that a base sets, `poll` maybe, are its own.
    rune::run(AppSpec { title: "a", ..AppSpec::default() });
    rune::run(AppSpec { title: "b", poll: Some(poll), ..base });
    rune::run(AppSpec { title: "c" });
}

#[test]
fn in_a_test() {
    let given = pick();
    let two = (given(2), Pair { 0: poll, ..pair() });
}
