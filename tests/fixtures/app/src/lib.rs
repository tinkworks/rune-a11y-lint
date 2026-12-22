use rune::{El, Tx, col, el, row, text};

mod surfaces;

/// `row().key("in a comment")` is none.
pub fn view(s: &State) -> El {
    let mut page = col()
        .key("page")
        .child(
            text("Runs"),
        );
    for run in &s.runs {
        page = page.child(surfaces::line(run));
    }
    page.children(vec![el(), row().gap(4.0)])
        .children(s.open.then(|| {
            row()
                .role("status")
                .child(text(format!("{} open", s.count)))
        }))
}
