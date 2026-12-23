//! The accessibility rules, on the chains of a [`Tree`]. Each has the name of Rune's rule (`A11yAuditRule`), so a
//! finding reads the same before a merge and in the audit of the drawn app.
//!
//! A rule reports only what it can see whole. Where a part of an element is out of sight it says nothing.

use std::collections::HashSet;

use crate::tree::{Arg, ArgKind, Call, Chain, Has, Place, Start, Tree};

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
pub const CONTROLS: &[&str] = &[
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

/// Rune's calls that look like these, but only set a state or a value: neither is a name.
const NO_NAME: &[&str] = &[
    "a11y_actions",
    "a11y_clip",
    "a11y_focused",
    "a11y_modal",
    "a11y_omit_bounds",
    "a11y_scroll_y",
    "a11y_selected",
    "a11y_text_actions",
    "a11y_value",
];

/// Builders that say nothing by themselves. An icon has no name in Rune until `.label()` gives it one.
const SILENT: &[&str] = &["col", "col_reverse", "el", "hairline", "icon", "row", "row_reverse", "rule", "spacer"];

/// Builders of text, which name what holds them unless the text is blank.
const TEXTS: &[&str] = &["text", "text_static"];

/// Every finding in `tree`, by place. Code for tests isn't checked.
pub fn check(tree: &Tree) -> Vec<Finding> {
    let rules = Rules::new(tree);
    let mut found: Vec<(usize, Finding)> = tree.elements().filter_map(|id| Some((id, rules.unnamed_control(id)?))).collect();
    // One control that only some way through the code goes on with is one finding, where it begins.
    let ids: Vec<usize> = found.iter().map(|(id, _)| *id).collect();
    let later: HashSet<usize> = ids.iter().flat_map(|&id| rules.gone_on_with(id).into_iter().skip(1)).collect();
    found.retain(|(id, _)| !later.contains(id));
    found.sort_by_key(|(_, f)| (f.place.file, f.place.bytes.start));
    found.into_iter().map(|(_, f)| f).collect()
}

/// A tree, and what the rules ask of it again and again.
struct Rules<'t> {
    tree: &'t Tree,
    /// The tree's own methods that may be called on an element, and do anything to it.
    own: HashSet<&'t str>,
    /// For each chain, those that go on with its element from a variable.
    next: Vec<Vec<usize>>,
    /// For each chain, those that are given its element.
    around: Vec<Vec<usize>>,
}

impl<'t> Rules<'t> {
    fn new(tree: &'t Tree) -> Rules<'t> {
        let own = tree.functions.iter().filter(|f| f.on_element).map(|f| f.name.as_str()).collect();
        let mut rules = Rules { tree, own, next: vec![Vec::new(); tree.chains.len()], around: vec![Vec::new(); tree.chains.len()] };
        for (id, chain) in tree.chains.iter().enumerate() {
            if let Start::Element { from, .. } = &chain.start {
                from.chains.iter().for_each(|&c| add(&mut rules.next, c, id));
            }
            let args = chain.calls.iter().flat_map(|c| &c.args);
            args.flat_map(|a| &a.elements).for_each(|&c| add(&mut rules.around, c, id));
            if let Some(parent) = chain.parent {
                add(&mut rules.around, id, parent.chain);
            }
        }
        rules
    }

    /// A control that nothing names: no `.label()`, and no text inside it.
    fn unnamed_control(&self, id: usize) -> Option<Finding> {
        let tree = self.tree;
        let chain = tree.chains.get(id)?;
        if chain.test {
            return None;
        }
        // A function with several ways out: each is judged on its own, and one that is a control without a name counts.
        let ways = match &chain.start {
            Start::Function { function: Some(f), .. } => {
                tree.functions.get(*f).map(|f| &f.origins).filter(|o| o.complete && o.chains.len() > 1)
            }
            _ => None,
        };
        let role = match ways {
            Some(ways) => ways.chains.iter().find_map(|&way| self.way_unnamed(id, Some(way)))?,
            None => self.way_unnamed(id, None)?,
        };
        if self.in_hidden(id) {
            return None;
        }
        let message = match pardon(tree, chain, UNNAMED_CONTROL) {
            Some(true) => return None,
            Some(false) => format!("`a11y-ok({UNNAMED_CONTROL})` needs a reason: `// a11y-ok({UNNAMED_CONTROL}): why`"),
            None => format!("this {role} has no name: give it `.label(\"...\")`, or text"),
        };
        Some(Finding { rule: UNNAMED_CONTROL, wcag: "4.1.2", place: chain.place.clone(), message })
    }

    /// The role of the control that `id` is when it goes on with `way` only, if it is one with no name.
    fn way_unnamed(&self, id: usize, way: Option<usize>) -> Option<&str> {
        let tree = self.tree;
        let via = way.map(|w| (id, w));
        let role = tree.find_via(id, "role", via);
        let role = match role.has {
            // Something pressed is a button unless it says otherwise.
            Has::Never => (tree.find_via(id, "on_press", via).has == Has::Always).then_some("button")?,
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
        self.silent(id, way).then_some(role)
    }

    /// Whether the element of `id` surely has no name and no text, in itself, in what is inside it, or in what goes on
    /// with it.
    fn silent(&self, id: usize, way: Option<usize>) -> bool {
        let first = id;
        let mut todo = self.gone_on_with(id);
        let whole: HashSet<usize> = todo.iter().copied().collect();
        let mut seen = HashSet::new();
        while let Some(id) = todo.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Some(chain) = self.tree.chains.get(id) else { return false };
            // What is hidden inside a control doesn't name it.
            if !whole.contains(&id) && chain.calls.iter().any(|c| c.name == "a11y_hidden") {
                continue;
            }
            let from = self.tree.origins(id);
            let quiet_start = match &chain.start {
                Start::Builder { name, args } => {
                    SILENT.contains(&name.as_str()) || (TEXTS.contains(&name.as_str()) && args.first().is_some_and(blank))
                }
                Start::Function { .. } | Start::Element { .. } => true,
                Start::Unknown { .. } => false,
            };
            if !quiet_start || !from.complete || chain.handed_on || !chain.calls.iter().all(|c| self.quiet_call(c, &mut todo)) {
                return false;
            }
            match way {
                Some(way) if id == first => todo.push(way),
                _ => todo.extend(from.chains),
            }
        }
        true
    }

    /// `id`, and the chains that go on with its element, on some way through the code or on all:
    /// `if on { b = b.label("On") }`.
    fn gone_on_with(&self, id: usize) -> Vec<usize> {
        let mut found = vec![id];
        let mut seen = HashSet::from([id]);
        let mut at = 0;
        while let Some(&id) = found.get(at) {
            at += 1;
            found.extend(self.next.get(id).into_iter().flatten().copied().filter(|&c| seen.insert(c)));
        }
        found
    }

    /// Whether an element around `id` is hidden: then nothing reads it.
    fn in_hidden(&self, id: usize) -> bool {
        let mut seen = HashSet::new();
        let mut todo = vec![id];
        while let Some(id) = todo.pop() {
            if !seen.insert(id) {
                continue;
            }
            if self.tree.chains.get(id).is_some_and(|c| c.calls.iter().any(|c| c.name.contains("hidden"))) {
                return true;
            }
            todo.extend([&self.next, &self.around].into_iter().filter_map(|m| m.get(id)).flatten());
            todo.extend(self.tree.origins(id).chains);
        }
        false
    }

    /// Whether `call` gives no name by itself. The elements it adds go on `todo`.
    fn quiet_call(&self, call: &Call, todo: &mut Vec<usize>) -> bool {
        // Rune trims a name, and a blank one is none: `.label("")`.
        let given_blank = !call.args.is_empty() && call.args.iter().all(blank);
        let names = NAMING.iter().any(|n| call.name.contains(n)) && !NO_NAME.contains(&call.name.as_str()) && !given_blank;
        if names || self.own.contains(call.name.as_str()) {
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
}

/// Whether an argument is a string literal with nothing in it but white space.
fn blank(arg: &Arg) -> bool {
    matches!(&arg.kind, ArgKind::Text(t) if t.trim().is_empty())
}

fn add(to: &mut [Vec<usize>], at: usize, id: usize) {
    if let Some(to) = to.get_mut(at) {
        to.push(id);
    }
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
