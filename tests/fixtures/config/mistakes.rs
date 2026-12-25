//! Mistakes that only show once `a11y.toml` says what the names stand for.

use rune::{El, col, row, text};

trait Ours {
    fn titled(self, name: &str) -> El;
}

fn view() -> El {
    let mut rows = Vec::new();
    rows.push(row().kind("button").takes_focus(true));
    col()
        .with(row().kind("button").takes_focus(true).titled(" "))
        .with(row().kind("switch").named("On"))
        .with(row().kind("heading").with(text("Sales")))
        .with_all(rows)
}
