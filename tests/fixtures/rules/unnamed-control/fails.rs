use rune::{El, col, icon, row};

fn view() -> El {
    col()
        .child(row().role("button").focusable(true).on_press(go))
        .child(row().on_press(go).child(icon(SAVE, 16.0)))
}
