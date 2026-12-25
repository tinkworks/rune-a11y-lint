//! What the rules miss: takes every name out of a copy of an app, so that every control in it is a mistake, and asks
//! which of them are found.

use std::collections::HashSet;
use std::path::PathBuf;

use rune_a11y_lint::{Arg, ArgKind, Call, Has, Names, Start, Tree, read_files, rules};

/// Builders that show nothing by themselves, or only what is given to them. Any other becomes `el()`.
const EMPTY: &[&str] =
    &["col", "col_reverse", "el", "hairline", "memo", "memo_unverified", "memo_with_hash", "row", "row_reverse", "rule", "spacer"];

/// Calls that name an element have one of these in their name.
const NAMING: &[&str] = &["alt", "description", "help", "label", "placeholder", "text", "title"];

/// The source of `tree` without a name or a text in it.
fn strip(tree: &Tree) -> Vec<(PathBuf, String)> {
    let mut cuts = vec![Vec::new(); tree.files.len()];
    for c in &tree.chains {
        let text = tree.files[c.place.file].text.as_str();
        // The dot before a call: only white space and comments stand between.
        let dot = |c: &Call| text[..c.place.bytes.start].rfind('.').expect("a dot before a method");
        if matches!(&c.start, Start::Builder { name, .. } if !EMPTY.contains(&name.as_str())) {
            cuts[c.place.file].push((c.place.bytes.start..c.calls.first().map_or(c.place.bytes.end, dot), "el()"));
        }
        let names = c.calls.iter().filter(|c| !c.name.starts_with("on_") && NAMING.iter().any(|n| c.name.contains(n)));
        cuts[c.place.file].extend(names.map(|c| (dot(c)..c.place.bytes.end, "")));
    }
    let files = tree.files.iter().zip(cuts).map(|(file, mut cuts)| {
        cuts.sort_by_key(|(at, _)| (at.start, std::cmp::Reverse(at.end)));
        let (mut out, mut from) = (String::new(), 0);
        for (at, instead) in cuts {
            // One inside another is gone already.
            if at.start >= from {
                out.push_str(&file.text[from..at.start]);
                out.push_str(instead);
                from = at.end;
            }
        }
        out.push_str(&file.text[from..]);
        (file.path.clone(), out.replace("a11y-ok(", "a11y-was("))
    });
    files.collect()
}

pub(crate) struct Answer {
    /// Findings in the copy.
    pub(crate) findings: usize,
    /// Every place that makes an element a control: a literal role, or `.on_press()`.
    pub(crate) controls: usize,
    /// Those that no finding is about.
    pub(crate) missed: Vec<Missed>,
}

pub(crate) struct Missed {
    /// The control's key, if that is a literal.
    pub(crate) key: Option<String>,
    /// Its place in the copy, what the reader knows of it, and its source there.
    pub(crate) shown: String,
}

/// Takes the names out of the app in `tree` and checks what is left.
pub(crate) fn check(tree: &Tree) -> Answer {
    let tree = read_files(strip(tree), &Names::default()).expect("the source still parses");
    // Other rules find other mistakes in the copy.
    let findings: Vec<_> = rules::check(&tree).into_iter().filter(|f| f.rule == "unnamed-control").collect();
    let places: HashSet<_> = findings.iter().map(|f| (f.place.file, f.place.bytes.start, f.place.bytes.end)).collect();
    let found = tree.elements().filter(|&id| {
        let p = &tree.chains[id].place;
        places.contains(&(p.file, p.bytes.start, p.bytes.end))
    });
    // A finding is about its chain and all that this goes on with, in helpers too.
    let mut about: HashSet<usize> = found.flat_map(|id| tree.history(id).chains).collect();
    // What goes on with a control that was found is the same control.
    for (id, c) in tree.chains.iter().enumerate() {
        if matches!(&c.start, Start::Element { from, .. } if from.chains.iter().any(|c| about.contains(c))) {
            about.insert(id);
        }
    }
    let literal = |a: Option<&Arg>| if let Some(ArgKind::Text(t)) = a.map(|a| &a.kind) { Some(t.clone()) } else { None };
    let control = |id: usize| {
        let c = &tree.chains[id];
        let role = tree.find(id, "role");
        let is = |c: &&Call| literal(c.args.first()).is_some_and(|r| rules::CONTROLS.contains(&r.as_str()));
        let own = c.calls.iter().any(|c| c.name == "role" && is(&c));
        let pressed = c.calls.iter().any(|c| c.name == "on_press") && (role.has == Has::Never || role.calls.iter().any(is));
        !c.test && !matches!(c.start, Start::Unknown { .. }) && (own || pressed)
    };
    let controls: Vec<usize> = (0..tree.chains.len()).filter(|&id| control(id)).collect();
    let missed = controls.iter().filter(|id| !about.contains(id)).map(|&id| {
        let key = tree.find(id, "key").calls.first().and_then(|c| literal(c.args.first()));
        let later =
            |id: usize| tree.chains.iter().filter(move |c| matches!(&c.start, Start::Element { from, .. } if from.chains.contains(&id)));
        let c = &tree.chains[id];
        let passed = c.function.and_then(|f| tree.functions.get(f)).is_some_and(|f| f.passed);
        let why = if c.handed_on || later(id).any(|c| c.handed_on) {
            "handed on"
        } else if c.returned && passed {
            "returned by a function given by name"
        } else if c.returned {
            "returned, and named or not seen whole where it goes"
        } else {
            "not seen whole"
        };
        let source: Vec<&str> = tree.text(&c.place).split_whitespace().collect();
        Missed { key, shown: format!("{}: {why}: {}", tree.show(&c.place), source.join(" ")) }
    });
    Answer { findings: findings.len(), controls: controls.len(), missed: missed.collect() }
}
