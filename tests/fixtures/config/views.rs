//! An app with its own names for Rune's methods. `a11y.toml` says what they stand for.

use rune::{El, canvas, col, row};

/// A method of the app's own: without the config, nothing says what it does.
trait Ours {
    fn titled(self, name: &str) -> El;
}

fn view() -> El {
    let mut rows = Vec::new();
    rows.push(row().kind("button").takes_focus(true).named("Save"));
    col()
        .with(row().role("button").takes_focus(true).named("Open"))
        .with(canvas(chart()).named("Sales"))
        .with(row().role("button").focusable(true).titled("Close"))
        .with_all(rows)
}
