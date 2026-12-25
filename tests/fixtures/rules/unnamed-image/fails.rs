use rune::{El, canvas, col, el, icon, text};

fn chart() -> El {
    canvas(shape()).size(64.0, 64.0)
}

fn view() -> El {
    col()
        .child(el().role("img").size(64.0, 64.0))
        // Text inside an image doesn't name it.
        .child(el().role("image").child(text("x")))
        .child(chart())
        // With a key an icon is in the tree.
        .child(icon(SAVE, 16.0).key("saved"))
        .child(el().role("img").label(" "))
}
