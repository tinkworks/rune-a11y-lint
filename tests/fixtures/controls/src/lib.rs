//! Named controls of many kinds, each written the way apps write them. `tests/cli.rs` takes the names out and looks
//! for each by its key.
use rune::{El, Tx, col, el, icon, row, text};

// Types whose methods have the names of builder calls: they say nothing about an element.
impl Tone {
    fn color(self, p: &Pal) -> Color {
        p.accent
    }
    fn child(&self) -> Tone {
        Tone::Quiet
    }
}
impl Slot {
    fn key(&self) -> u64 {
        self.key
    }
    fn role(self, r: Role) -> Self {
        self
    }
    fn fill(&mut self, x: f32) {}
}
trait Paint {
    fn font(&self) -> Font;
}

fn button(key: &str, label: &str, p: &Pal) -> El {
    row().key(key).role("button").focusable(true).fill(p.fill).child(text(label).font(BODY).color(p.ink))
}

fn view(s: &State, p: &Pal) -> El {
    let held = row().key("held").role("button").child(text("Held"));
    let mut branch = row().key("branch").on_press(go).label("Branch");
    if s.wide {
        branch = branch.px(8.0);
    } else {
        branch = branch.px(4.0);
    }
    let chip = |x: &str| row().key("closure").role("tab").child(text(x));
    let mut pushed = Vec::new();
    for x in &s.names {
        pushed.push(row().key("pushed").role("menuitem").child(text(x)));
    }
    if s.more {
        pushed.push(el().key("pushed-if").on_press(go).label("More"));
    }
    let collected: Vec<El> = s.names.iter().map(|x| row().key("collected").role("option").label(x)).collect();
    let listed = vec![el().key("listed").role("radio").label("One"), el().fill(p.fill)];
    col()
        .fill(p.back)
        .child(row().key("label").role("button").on_press(go).label("Save"))
        .child(row().key("pressed").on_press(|s: &mut State, tx: &mut Tx| s.open = true).help("Opens").label("Open"))
        .child(row().key("text").role("button").child(text("Save").color(p.ink)))
        .child(row().key("deep").role("link").child(row().child(col().child(text("Docs").font(BODY)))))
        .child(el().key("icon").role("button").child(icon(CLOSE, 16.0).color(p.ink)).label("Close"))
        .child(el().key("placeholder").role("textbox").placeholder("Search"))
        .child(el().key("format").role("checkbox").label(format!("Select {}", s.name)))
        .child(el().key("choice").role("switch").label(if s.on { "On" } else { "Off" }))
        .child(el().key("hidden-text").role("button").label("Run").child(text("Run").a11y_hidden()))
        .child(el().key("states").role("tab").a11y_selected(s.on).label("Runs"))
        .child(el().key("value").role("slider").a11y_value(format!("{}%", s.at)).label("Zoom"))
        .child(button("helper", "Save", p).on_press(go))
        .child(held)
        .child(branch)
        .child(chip("One"))
        .child(if s.on { el().key("then").role("button").label("Stop") } else { el().key("else").role("button").label("Go") })
        .child(match s.tab {
            Tab::One => el().key("arm").role("tab").label("One"),
            _ => el().gap(1.0),
        })
        .children(s.on.then(|| el().key("option").role("button").label("Undo")))
        .children(s.names.iter().filter(|x| x.on).map(|x| el().key("map").role("treeitem").child(text(x))))
        .children(vec![el().key("vec").role("slider").label("Volume"), el().key("vec-2").role("spinbutton").label("Size")])
        .children(pushed)
        .children(collected)
        .children(listed)
        .child((0..3).fold(row(), |r, i| r.child(el().key("fold").role("radio").label("One"))))
        .child(memo("m", |_| el().key("memo").role("button").label("Save")))
        .children(s.names.iter().map(by_name))
        .child(named(el().key("function").role("button"), "Save"))
        .child(boxed(el().key("boxed").role("button").label("Save")))
        .child(el().key("method").role("button").named("Save"))
        .child(sometimes(s))
        .child(el().key("given").role("button").child(s.icon()).label("Save"))
}

trait Named {
    fn named(self, name: &str) -> Self;
}
impl Named for El {
    fn named(self, name: &str) -> Self {
        self.label(name)
    }
}

fn by_name(x: &Name) -> El {
    el().key("by-name").role("button").label(x)
}

fn named(e: El, name: &str) -> El {
    e.label(name)
}

fn boxed(e: El) -> El {
    row().child(e)
}

fn sometimes(s: &State) -> El {
    let mut b = el().key("sometimes").label("Save");
    if s.on {
        b = b.on_press(go);
    }
    b
}

pub fn returned() -> El {
    el().key("returned").role("button").label("Save")
}
