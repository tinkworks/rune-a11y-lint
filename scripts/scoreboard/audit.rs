//! Draws mek's app headless and writes down what Rune's audit says of each scene. `scripts/scoreboard.sh` of
//! rune-a11y-lint puts this file into a copy of the app, as a module of its tests, whose helpers it uses.

use super::*;
use std::fmt::Write as _;

/// The place in a mark: `a11y-site:12`, or `a11y-site:12#dup1` where Rune tells siblings apart.
fn site(mark: &str) -> Option<&str> {
    mark.strip_prefix("a11y-site:").and_then(|m| m.split('#').next())
}

struct Audit {
    pass: &'static str,
    out: String,
}

impl Audit {
    fn scene(&mut self, rt: &Runtime<State>, name: &str) {
        let (out, pass) = (&mut self.out, self.pass);
        let _ = writeln!(out, "scene\t{pass}\t{name}");
        let elements = rt.elements();
        for issue in rt.a11y_audit() {
            let key = issue.key.unwrap_or_default();
            let mut sites: Vec<&str> = match site(&key) {
                Some(site) => vec![site],
                None if key.is_empty() => Vec::new(),
                None => {
                    let same = elements.iter().filter(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()));
                    same.filter_map(|e| site(e.test_id.as_deref()?)).collect()
                }
            };
            sites.sort_unstable();
            sites.dedup();
            let shown = if site(&key).is_some() { "" } else { key.as_str() };
            let detail = issue.detail.replace(['\t', '\n', '\r'], " ");
            let _ = writeln!(out, "issue\t{pass}\t{name}\t{}\t{}\t{shown}\t{detail}\t{}", issue.rule, issue.role, sites.join(","));
        }
    }
}

/// Every surface at `size`, with what is behind its question and its "More"; then what opens over them.
fn draw(size: (f32, f32), pass: &'static str) {
    crate::A11Y_SITES.with_borrow_mut(|s| *s = (pass == "marked").then(Default::default));
    let mut audit = Audit { pass, out: String::new() };
    let w = size.0;
    let mut rt = runtime_at(size);
    for s in SURFACES {
        open(&mut rt, s.chunk);
        audit.scene(&rt, &format!("{} {w}", s.chunk));
        deeper(&mut rt);
        audit.scene(&rt, &format!("{} deeper {w}", s.chunk));
        if rt.find("actions-more").is_some() && !rt.state.is_open("actions-more") {
            // Not by a click: the button may lie outside the window.
            rt.update(|s, _| s.toggle_open("actions-more"));
            settle(&mut rt);
            audit.scene(&rt, &format!("{} actions {w}", s.chunk));
            rt.update(|s, _| s.toggle_open("actions-more"));
            settle(&mut rt);
        }
    }
    let over: &[(&str, fn(&mut State, &mut Tx))] = &[
        ("actions sheet", |s, _| s.sheet = Some(Sheet::Actions)),
        ("more sheet", |s, _| s.sheet = Some(Sheet::More)),
        ("choices sheet", |s, _| s.sheet = Some(Sheet::Choices)),
        ("repos sheet", |s, _| s.sheet = Some(Sheet::Repos)),
        ("create sheet", |s, _| s.sheet = Some(Sheet::Create)),
        ("nav sheet", |s, _| s.sheet = Some(Sheet::Nav)),
        ("palette", |s, tx| {
            open_palette(s, tx);
        }),
        ("every tab", |s, _| s.pins = mek_ux::nav::Pins::preset("all").expect("the every-tab preset")),
        ("every tab on top", |s, _| {
            s.pins = mek_ux::nav::Pins::preset("all").expect("the every-tab preset");
            s.tab_place = TabPlace::Top;
            s.yours_open = true;
        }),
        ("pins, more open", |s, _| {
            s.nav_more = true;
            s.tabs_more = true;
        }),
        ("two panes", |s, tx| s.split(panes::Dir::Right, tx)),
        ("welcome", |s, _| s.welcome = true),
    ];
    for (name, set) in over {
        let mut rt = runtime_at(size);
        rt.update(|s, tx| set(s, tx));
        settle(&mut rt);
        audit.scene(&rt, &format!("{name} {w}"));
    }
    for site in crate::A11Y_SITES.with_borrow(Clone::clone).unwrap_or_default() {
        let _ = writeln!(audit.out, "drawn\t{site}");
    }
    let dir = std::env::var("SCOREBOARD_OUT").expect("SCOREBOARD_OUT: the directory for the results");
    std::fs::write(std::path::Path::new(&dir).join(format!("{pass}-{w}.tsv")), audit.out).expect("write the results");
}

/// One test for each size and pass, so they run side by side.
macro_rules! draws {
    ($($name:ident: $size:literal $pass:literal,)*) => {
        $(#[test] fn $name() { draw(SIZES[$size], $pass); })*
        /// A size without a test would be left out in silence.
        #[test]
        fn sizes() { assert_eq!(SIZES.len(), [$($size),*].iter().max().map_or(0, |m: &usize| m + 1)); }
    };
}

draws! {
    plain_0: 0 "plain", plain_1: 1 "plain", plain_2: 2 "plain", plain_3: 3 "plain",
    marked_0: 0 "marked", marked_1: 1 "marked", marked_2: 2 "marked", marked_3: 3 "marked",
}
