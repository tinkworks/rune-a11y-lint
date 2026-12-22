//! The accessibility rules, on the chains of a [`Tree`]. Each has the name of Rune's rule (`A11yAuditRule`), so a
//! finding reads the same before a merge and in the audit of the drawn app.
//!
//! A rule reports only what it can see whole. Where a part of an element is out of sight it says nothing.

use std::collections::HashSet;

use crate::tree::{ArgKind, Call, Chain, Has, Kind, Place, Start, Tree};

/// One mistake.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Finding {
    pub rule: &'static str,
    /// The WCAG success criterion.
    pub wcag: &'static str,
    pub place: Place,
    pub message: String,
}

const UNNAMED_CONTROL: &str = "unnamed-control";

/// The roles of controls, as Rune's audit has them, under the names `.role()` takes.
const CONTROLS: &[&str] = &[
    "button",
    "checkbox",
    "combobox",
    "link",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "option",
    "radio",
    "searchbox",
    "slider",
    "spinbutton",
    "switch",
    "tab",
    "textbox",
    "treeitem",
];

/// A call with one of these in its name may name an element, or take it out of what assistive technology reads.
const NAMING: &[&str] = &["a11y", "alt", "description", "help", "hidden", "label", "placeholder", "text", "title"];

/// Builders that say nothing by themselves.
const SILENT: &[&str] = &["col", "col_reverse", "el", "hairline", "row", "row_reverse", "rule", "spacer"];

/// Every finding in `tree`, by place. Code for tests isn't checked.
pub fn check(tree: &Tree) -> Vec<Finding> {
    let mut found: Vec<Finding> = tree.elements().filter_map(|id| unnamed_control(tree, id)).collect();
    found.sort_by_key(|f| (f.place.file, f.place.bytes.start));
    found
}

/// A control that nothing names: no `.label()`, and no text inside it.
fn unnamed_control(tree: &Tree, id: usize) -> Option<Finding> {
    let chain = tree.chains.get(id)?;
    if chain.test {
        return None;
    }
    let role = tree.find(id, "role");
    let role = match role.has {
        // Something pressed is a button unless it says otherwise.
        Has::Never => (tree.find(id, "on_press").has == Has::Always).then_some("button")?,
        Has::Always => {
            let mut roles = role.calls.iter().map(|c| c.args.first().map(|a| &a.kind));
            let first = roles.next()??;
            let ArgKind::Text(role) = first else { return None };
            if !CONTROLS.contains(&role.as_str()) || !roles.all(|r| r == Some(first)) {
                return None;
            }
            role
        }
        _ => return None,
    };
    if !silent(tree, id) || !gone_on_with(tree, id).iter().all(|&id| silent(tree, id)) || in_hidden(tree, chain) {
        return None;
    }
    let message = match pardon(tree, chain, UNNAMED_CONTROL) {
        Some(true) => return None,
        Some(false) => format!("`a11y-ok({UNNAMED_CONTROL})` needs a reason: `// a11y-ok({UNNAMED_CONTROL}): why`"),
        None => format!("this {role} has no name: give it `.label(\"...\")`, or text"),
    };
    Some(Finding { rule: UNNAMED_CONTROL, wcag: "4.1.2", place: chain.place.clone(), message })
}

/// Whether the element of `id` surely has no name and no text, in itself or in what is inside it.
fn silent(tree: &Tree, id: usize) -> bool {
    let mut seen = HashSet::new();
    let mut todo = vec![id];
    while let Some(id) = todo.pop() {
        let history = tree.history(id);
        if !history.complete {
            return false;
        }
        for id in history.chains {
            if !seen.insert(id) {
                continue;
            }
            let Some(chain) = tree.chains.get(id) else { return false };
            let quiet_start = match &chain.start {
                Start::Builder { name, .. } => SILENT.contains(&name.as_str()),
                Start::Function { .. } | Start::Element { .. } => true,
                Start::Unknown { .. } => false,
            };
            if !quiet_start || !chain.calls.iter().all(|c| quiet_call(tree, c, &mut todo)) {
                return false;
            }
        }
    }
    true
}

/// The chains that go on with the element of `id`, on some way through the code or on all: `if on { b = b.label("On") }`.
fn gone_on_with(tree: &Tree, id: usize) -> Vec<usize> {
    let mut found = vec![id];
    let mut next = 0;
    while let Some(&at) = found.get(next) {
        next += 1;
        let on = |c: &Chain| matches!(&c.start, Start::Element { from, .. } if from.chains.contains(&at));
        let these: Vec<usize> = tree.chains.iter().enumerate().filter(|(i, c)| on(c) && !found.contains(i)).map(|(i, _)| i).collect();
        found.extend(these);
    }
    found
}

/// Whether an element `chain` is written inside is hidden: then nothing reads it.
fn in_hidden(tree: &Tree, chain: &Chain) -> bool {
    let above = |c: &Chain| c.parent.and_then(|p| tree.chains.get(p.chain));
    std::iter::successors(above(chain), |c| above(c)).any(|c| c.calls.iter().any(|c| c.name.contains("hidden")))
}

/// Whether `call` gives no name by itself. The elements it adds go on `todo`.
fn quiet_call(tree: &Tree, call: &Call, todo: &mut Vec<usize>) -> bool {
    if NAMING.iter().any(|n| call.name.contains(n)) || tree.functions.iter().any(|f| f.kind == Kind::Method && f.name == call.name) {
        return false;
    }
    if call.name.starts_with("on_") {
        return true;
    }
    let adds = matches!(call.name.as_str(), "child" | "children");
    call.args.iter().all(|a| {
        todo.extend(&a.elements);
        // What a closure or a list gives can be more than what is seen of it.
        !a.elements.is_empty() || (!adds && a.kind != ArgKind::Closure)
    })
}

/// Whether a comment on the chain's first line, or on the lines right above it, pardons `rule`: `// a11y-ok(rule): why`.
/// `Some(false)` when it gives no reason.
fn pardon(tree: &Tree, chain: &Chain, rule: &str) -> Option<bool> {
    let text = tree.files.get(chain.place.file)?.text.as_str();
    let lines: Vec<&str> = text.lines().take(chain.place.line).collect();
    let (own, above) = lines.split_last()?;
    let above = above.iter().rev().take_while(|l| l.trim_start().starts_with("//"));
    let mark = format!("a11y-ok({rule})");
    std::iter::once(own).chain(above).find_map(|line| {
        let (_, comment) = line.split_once("//")?;
        let (_, after) = comment.split_once(&mark)?;
        Some(after.strip_prefix(':').is_some_and(|why| !why.trim().is_empty()))
    })
}
