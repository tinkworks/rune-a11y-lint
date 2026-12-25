//! `unnamed-control` finds nothing here.
use rune::{El, Tx, col, el, row, text};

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
        .child(row().role(s.role).on_press(go))
        .child(button("g").label_static("Save"))
        // Nothing reads what is hidden.
        .child(row().a11y_hidden().child(button("h")))
        // a11y-ok(unnamed-control): the toolbar's own tooltip names it
        .child(button("f"))
}

// Nothing reads what is hidden, whichever way it gets there.
fn unseen(s: &State) -> El {
    let mut all = Vec::new();
    all.push(button("i"));
    let list = col().children(all);
    let one = button("j");
    col().child(row().a11y_hidden().child(list)).child(row().child(one).a11y_hidden())
}

trait Shown: Sized {
    fn shown(self, name: &str) -> Self;
}
impl<T: Labeled> Shown for T {
    fn shown(self, name: &str) -> Self {
        self.with(name)
    }
}

fn by_a_trait() -> El {
    col().child(button("k").shown("Save"))
}

// A trait's method that takes the element itself may name it, whatever it gives back: here another name of `El`.
type Element = El;
trait Titled {
    fn called(self, name: &str) -> Element;
}
impl Titled for Element {
    fn called(self, name: &str) -> Element {
        self.label(name)
    }
}

fn by_an_alias() -> El {
    col().child(button("l").called("Save"))
}

// And here a struct that holds it, in an `impl` for any type.
struct Wrapped(El);
trait Wrap {
    fn wrapped(self, name: &str) -> Wrapped;
}
impl<T: Into<El>> Wrap for T {
    fn wrapped(self, name: &str) -> Wrapped {
        Wrapped(self.into().label(name))
    }
}

fn by_a_wrapper() -> El {
    col().child(button("m").wrapped("Save"))
}

fn label(e: El, name: &str) -> El {
    e.label(name)
}

fn maybe(on: bool) -> Option<El> {
    on.then(|| row().role("button").on_press(go))
}

// Each gets its name after a way out of a loop, or where the reader can't follow it.
fn later(s: &State) -> El {
    let mut first = row().role("button").on_press(go);
    for x in &s.names {
        if x.first {
            first = first.label("Save");
            break;
        }
    }
    let mut next = row().role("button").on_press(go);
    for x in &s.names {
        if x.next {
            next = next.label("Save");
            continue;
        }
    }
    let (a, b) = (row().role("button").on_press(go), 1);
    col()
        .child(first)
        .child(next)
        .child(a.label("Save"))
        .child(label(row().role("button").on_press(go), "Save"))
        .children(maybe(true).map(|b| b.label("Save")))
}

// A name that isn't blank, and ways out that all have one.
fn spaced() -> El {
    col().child(button("a").label(" Save ")).child(button("b").child(text(" ")).label("Save"))
}

fn way(n: u8) -> El {
    match n {
        0 => row().role("button").label("a"),
        _ => row().role("link").label("b"),
    }
}

fn early(on: bool) -> El {
    if on {
        return row().role("button").label("a");
    }
    row().role("button").label("b")
}

fn used() -> El {
    // The caller names every way out.
    col().child(way(1)).child(early(true)).child(early(false).label("Save"))
}

// The helper names it, on every way out or on one.
fn titled(e: El, title: &str) -> El {
    let e = e.focus_ring(2.0, 0.0, rune::Color::BLACK);
    e.label(title)
}

fn perhaps_titled(e: El, title: Option<&str>) -> El {
    let Some(title) = title else { return e };
    e.label(title)
}

// More than calls is done to it, so it is handed on.
fn boxed(e: El) -> El {
    row().label("Box").child(e)
}

fn wrapped() -> El {
    let icon = || icon(CHECK, 16.0).a11y_hidden();
    col()
        .child(titled(row().role("button").on_press(go).child(icon()), "Done"))
        .child(perhaps_titled(row().role("button").on_press(go).child(icon()), None))
        .child(boxed(row().role("button").on_press(go).child(icon())))
}
