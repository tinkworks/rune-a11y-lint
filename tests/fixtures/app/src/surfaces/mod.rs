use rune::{El, row, text};

pub fn line(run: &Run) -> El {
    row().key(run.id).role("button").focusable(true).child(text(&run.name)).on_press(|s: &mut State| s.open = true)
}
