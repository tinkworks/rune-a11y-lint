//! `unnamed-control` finds four mistakes here.
use rune::{El, col, el, row};

fn button(key: &str) -> El {
    row().key(key).role("button")
}

fn view(s: &State) -> El {
    let mut close = button("close").focusable(true);
    if s.wide {
        close = close.px(8.0);
    }
    col()
        .child(close.child(el().size(8.0, 8.0)))
        .child(row().on_press(|s: &mut State| s.open = true))
        .child(row().role("link").child(col().child(el())))
        // a11y-ok(unnamed-control)
        .child(button("f"))
}
