//! `unnamed-control` finds twelve mistakes here.
use rune::{El, col, el, icon, row, text};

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
        // An icon has no name of its own.
        .child(button("g").child(icon(SAVE, 16.0)))
        // a11y-ok(unnamed-control)
        .child(button("f"))
}

// A blank name is none: Rune trims it.
fn blank() -> El {
    col()
        .child(button("a").label(""))
        .child(button("b").label("  "))
        .child(button("c").child(text("")))
}

// One way out that is a control without a name is enough, where the function is used.
fn way(n: u8) -> El {
    match n {
        0 => row().role("button"),
        _ => row().role("link"),
    }
}

fn early(on: bool) -> El {
    if on {
        return row().role("button");
    }
    row().role("button").label("a")
}

fn used() -> El {
    col().child(way(1)).child(early(true))
}

// A helper that only adds calls to what it is given doesn't hide it.
fn ring(e: El) -> El {
    e.focus_ring(2.0, 0.0, rune::Color::BLACK)
}

fn toggle_direct() -> El {
    row().role("button").focusable(true).on_press(go).child(icon(CHECK, 16.0).a11y_hidden())
}

fn toggle_wrapped() -> El {
    ring(row().role("button").focusable(true).on_press(go).child(icon(CHECK, 16.0).a11y_hidden()))
}

fn toggles() -> El {
    row().child(toggle_direct()).child(toggle_wrapped()).child(ring(ring(row()).role("tab")))
}
