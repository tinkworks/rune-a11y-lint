use rune::{El, col, el, hairline, row, text};

fn dot(key: &str, c: Color) -> El {
    el().key(key).size(8.0, 8.0).radius(4.0).fill(c)
}

fn view(p: &Pal) -> El {
    col()
        .child(row().child(dot("state", p.good)).child(text("Passed")))
        .child(hairline(p.line).key("line"))
        .child(el().key("edge").w(1.0).border(1.0, p.line))
}
