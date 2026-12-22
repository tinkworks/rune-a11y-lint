//! `unnamed-control` finds nothing here.
use rune::{El, Tx, col, el, icon, row, text};

fn button(key: &str) -> El {
    row().key(key).role("button")
}

fn view(s: &State, given: El) -> El {
    // `.label()` names it, whichever function calls it.
    col().child(button("a").label("Save"))
        // So does text inside it, at any depth.
        .child(button("b").child(row().child(text("Save"))))
        // This isn't a control.
        .child(row().role("status").child(el()))
        .child(el().role("separator").on_press(|s: &mut State| s.open = true))
        // What these hold is out of sight.
        .child(button("c").child(given))
        .child(button("d").children(s.names.iter().map(name)))
        .child(button("e").child(icon(SAVE, 16.0)))
        .child(row().role(s.role).on_press(go))
        .child(button("g").label_static("Save"))
        // Nothing reads what is hidden.
        .child(row().a11y_hidden().child(button("h")))
        // a11y-ok(unnamed-control): the toolbar's own tooltip names it
        .child(button("f"))
}
