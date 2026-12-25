use rune::{El, col, row, text};

fn title(words: &str) -> El {
    text(words).role("heading")
}

fn view(s: &State) -> El {
    let mut last = title("Older");
    if s.deep {
        last = last.level(3);
    }
    col()
        .child(title("Runs").level(1))
        .child(title("Today").level(s.level))
        .child(last)
        .child(text("Just text"))
        .child(row().a11y_hidden().child(title("Twice")))
        // a11y-ok(heading-without-level): the only one in this window
        .child(title("About"))
}
