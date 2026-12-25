use rune::{El, canvas, col, el, icon, lottie, row, text};

fn chart() -> El {
    canvas(shape()).size(64.0, 64.0)
}

fn inside() -> El {
    row().child(chart())
}

fn view(s: &State) -> El {
    let mut drawn = chart();
    if s.plain {
        drawn = drawn.role("none");
    }
    col()
        .child(drawn)
        .child(el().role("img").label("A mountain"))
        .child(chart().label("Builds a day"))
        .child(chart().a11y_hidden())
        .child(chart().role("none"))
        .child(chart().label(s.name))
        // Rune leaves an icon without a key or a name out.
        .child(icon(SAVE, 16.0))
        // An animation may bring its own name.
        .child(lottie(&s.control))
        // A control is read as one thing.
        .child(row().on_press(go).label("Builds").child(chart()))
        .child(row().on_press(go).label("Builds").child(inside()))
        .child(text("!").role("img"))
        // a11y-ok(unnamed-image): the caption right under it says all
        .child(chart())
}
