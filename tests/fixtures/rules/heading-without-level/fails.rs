use rune::{El, col, row, text};

fn title(words: &str) -> El {
    text(words).role("heading")
}

fn view() -> El {
    col()
        .child(title("Runs"))
        .child(row().role("section-header").child(text("Today")))
}
