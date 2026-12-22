//! Each way a struct's field is given a value.

use rune::{AppSpec, State, Tx};

mod spec;

// Two functions of this tree called `poll`: which one is built depends on a feature.
#[cfg(feature = "fast")]
fn poll(s: &mut State, _: f64, _: &mut Tx) -> bool {
    s.step()
}

#[cfg(not(feature = "fast"))]
fn poll(s: &mut State, _: f64, _: &mut Tx) -> bool {
    s.wait()
}

fn on_key(s: &mut State) {
    s.key();
}

pub fn main() {
    rune::run(AppSpec { poll: Some(other_crate::poll), ..AppSpec::default() });
    rune::run(AppSpec { poll: Some(poll), ..AppSpec::default() });
    rune::run(AppSpec { poll: Some(spec::make_poll()), ..AppSpec::default() });
    rune::run(AppSpec { poll: Some(|s, _, _| s.step()), on_key: Some(on_key), title: "Hooks", ..AppSpec::default() });
}
