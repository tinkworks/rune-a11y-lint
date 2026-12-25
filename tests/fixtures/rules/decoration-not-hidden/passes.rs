use rune::{El, col, el, hairline, row, text};

fn dot(key: &str, c: Color) -> El {
    el().key(key).size(8.0, 8.0).radius(4.0).fill(c)
}

fn unheard(p: &Pal) -> El {
    row().child(dot("twice", p.good))
}

fn view(p: &Pal) -> El {
    col()
        .child(unheard(p).a11y_hidden())
        .child(dot("state", p.good).a11y_hidden())
        // It says something.
        .child(dot("named", p.good).label("Passed"))
        .child(row().key("row").fill(p.back).child(text("Passed")))
        // Without a key it isn't in the tree.
        .child(hairline(p.line))
        // This paints nothing: its place is what it is for.
        .child(el().key("space").h(8.0))
        // It takes a drag.
        .child(dot("grip", p.line).on_drag(resize))
        // A control is read as one thing.
        .child(row().on_press(go).label("Passed").child(dot("inside", p.good)))
        // a11y-ok(decoration-not-hidden): a test finds it by its key
        .child(dot("probe", p.good))
}
