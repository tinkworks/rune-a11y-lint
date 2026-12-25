use rune::{El, col, el, row, text};

fn chip(name: &str) -> El {
    row().focusable(true).child(text(name))
}

fn view() -> El {
    col()
        // Controls that can't take focus.
        .child(el().role("checkbox").label("Agree"))
        .child(el().role("slider").label("Zoom").on_press(go))
        .child(el().role("button").label("Save").focusable(false))
        // These take it, and are no controls.
        .child(el().role("status").label("Saved").focusable(true))
        .child(chip("Draft"))
        // a11y-ok(focus-role-mismatch):
        .child(el().role("switch").label("On"))
}
