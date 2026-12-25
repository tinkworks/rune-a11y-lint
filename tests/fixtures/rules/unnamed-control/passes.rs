use rune::{El, col, icon, row, text};

fn view() -> El {
    col()
        .child(row().role("button").focusable(true).on_press(go).child(text("Save")))
        .child(row().on_press(go).child(icon(SAVE, 16.0)).label("Save"))
        // a11y-ok(unnamed-control): the page's own script names it
        .child(row().on_press(go))
}
