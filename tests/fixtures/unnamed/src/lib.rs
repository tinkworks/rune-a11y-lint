//! `unnamed-control` finds six mistakes here.
use rune::{El, col, el, row, text};

fn button(key: &str) -> El {
    row().key(key).role("button")
}

fn view(s: &State) -> El {
    let mut close = button("close").focusable(true);
    if s.wide {
        close = close.px(8.0);
    }
    let once = row().on_press(go);
    let once = if s.wide { once.px(8.0) } else { once };
    col()
        .child(once)
        .child(close.child(el().size(8.0, 8.0)))
        .child(row().on_press(|s: &mut State| s.open = true))
        .child(row().role("link").child(col().child(el())))
        .child(button("e").child(row().a11y_hidden().child(text("Only seen"))))
        // a11y-ok(unnamed-control)
        .child(button("f"))
}
