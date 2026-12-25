use rune::{El, col, el, row, text, text_input};

trait Reached {
    fn reached(self) -> Self;
}
impl Reached for El {
    fn reached(self) -> Self {
        self.focusable(true)
    }
}

// Its caller hides it.
fn unheard() -> El {
    row().child(el().role("status").focusable(true))
}

fn view(s: &State, given: El) -> El {
    let mut reached = el().role("switch").label("On");
    if s.on {
        reached = reached.focusable(true);
    }
    let mut made = row().focusable(true).child(text("Go"));
    if s.on {
        made = made.role("button");
    }
    col()
        .child(reached)
        .child(made)
        .child(unheard().a11y_hidden())
        .child(el().role("checkbox").label("Agree").focusable(true))
        // Rune's audit lets a press reach a button and a link.
        .child(el().role("button").label("Save").on_press(go))
        .child(el().role("link").label("Docs").on_press(go))
        // `.on_step()` makes it take focus.
        .child(el().role("slider").label("Zoom").on_step(zoom))
        // Its list may take focus for it.
        .child(el().role("option").label("One"))
        // A disabled control takes none.
        .child(el().role("switch").label("On").disabled(true))
        .child(el().role("switch").label("On").focusable(s.on))
        .child(el().role(s.role).label("On").focusable(true))
        .child(el().role("checkbox").label("On").reached())
        // With a handler it is a button; a splitter and a dialog may take focus.
        .child(row().focusable(true).on_press(go).child(text("Go")))
        .child(el().role("separator").focusable(true))
        .child(el().role("dialog").label("Create").focusable(true))
        .child(text_input("name").role("status").focusable(true))
        .child(col().a11y_hidden().child(el().role("status").focusable(true)))
        .child(given.focusable(true))
        // a11y-ok(focus-role-mismatch): the keyboard scrolls to it
        .child(el().role("region").label("Log").focusable(true))
}
