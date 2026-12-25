use rune::{El, col, text};

fn view(s: &State) -> El {
    col()
        .child(text("\u{f013}").font(BODY))
        .child(text(if s.on { "On" } else { "\u{f0001} Off" }))
        .child(text(format!("{} \u{f00c}", s.count)))
}
