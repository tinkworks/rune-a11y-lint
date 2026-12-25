use rune::{El, col, text};

fn view() -> El {
    col()
        // The system has a font for each of these.
        .child(text("✕ ◐ ⌘ é 漢字 🎉"))
        // Inter, which Rune brings, has this one.
        .child(text("\u{e010}"))
        // a11y-ok(missing-glyph): shows what a missing glyph looks like
        .child(text("\u{f013}"))
}
