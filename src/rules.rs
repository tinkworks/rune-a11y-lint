//! The accessibility rules, on the chains of a [`Tree`]. Where Rune's audit has the rule (`A11yAuditRule`) it has the
//! same name here, so a finding reads the same before a merge and in the audit of the drawn app. Three have none there:
//! `heading-without-level`, `decoration-not-hidden` and `missing-glyph`.
//!
//! A rule reports only what it can see whole. Where a part of an element is out of sight it says nothing.

use std::collections::HashSet;

use crate::tree::{Arg, ArgKind, Call, Found, Has, Place, Start, Tree};

mod decoration;
mod focus;
mod glyph;
mod heading;
mod image;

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

/// Every rule, with the WCAG criterion of most of its findings.
const RULES: &[(&str, &str)] = &[
    (decoration::RULE, "1.1.1"),
    (focus::RULE, "2.1.1"),
    (glyph::RULE, "1.1.1"),
    (heading::RULE, "1.3.1"),
    (image::RULE, "1.1.1"),
    (UNNAMED_CONTROL, "4.1.2"),
];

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

/// Rune's methods that an app may have its own names for ([`crate::Names::renamed`]): each is read by a rule.
pub const METHODS: &[&str] = &[
    "a11y_hidden",
    "border",
    "child",
    "children",
    "description",
    "disabled",
    "fill",
    "focusable",
    "gradient",
    "help",
    "href",
    "inert",
    "key",
    "label",
    "level",
    "on_press",
    "placeholder",
    "role",
    "shadow",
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
    let mut all = rules.glyphs();
    for rule in [Rules::unnamed_control, Rules::focus, Rules::unnamed_image, Rules::heading, Rules::decoration] {
        let ids = tree.elements().filter(|&id| tree.chains.get(id).is_some_and(|c| !c.test));
        let mut found: Vec<(usize, Finding)> = ids.filter_map(|id| Some((id, rule(&rules, id)?))).collect();
        // One element that only some way through the code goes on with is one finding, where it begins.
        let ids: Vec<usize> = found.iter().map(|(id, _)| *id).collect();
        let later: HashSet<usize> = ids.iter().flat_map(|&id| rules.gone_on_with(id).into_iter().skip(1)).collect();
        found.retain(|(id, _)| !later.contains(id));
        all.extend(found.into_iter().map(|(_, f)| f));
    }
    let unexplained = unexplained(tree, &all);
    all.extend(unexplained);
    all.sort_by_key(|f| (f.place.file, f.place.bytes.start, f.rule));
    all
}

/// Those of `findings` in `tree` with a line that `added` accepts, given its file (an index into [`Tree::files`]) and its
/// number: one where a part of the element begins, or a call on it, without what is inside it. The parts are all that a
/// rule judges as one element, so they may be in a variable, or in a helper in another file. For a mark without a
/// reason, the mark's line counts too.
pub fn on_lines(tree: &Tree, findings: Vec<Finding>, added: impl Fn(usize, usize) -> bool) -> Vec<Finding> {
    let rules = Rules::new(tree);
    let touched = |f: &Finding| rules.lines(f).into_iter().any(|(file, line)| added(file, line));
    findings.into_iter().filter(touched).collect()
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
    /// For each chain that a function returns, the chains that begin with a call to it.
    callers: Vec<Vec<usize>>,
}

impl<'t> Rules<'t> {
    fn new(tree: &'t Tree) -> Rules<'t> {
        let own = tree.functions.iter().filter(|f| f.on_element).map(|f| f.name.as_str()).collect();
        let none = || vec![Vec::new(); tree.chains.len()];
        let mut rules = Rules { tree, own, next: none(), around: none(), callers: none() };
        for (id, chain) in tree.chains.iter().enumerate() {
            if let Start::Element { from, .. } = &chain.start {
                from.chains.iter().for_each(|&c| add(&mut rules.next, c, id));
            }
            chain.given.iter().flat_map(|g| &g.chains).for_each(|&c| add(&mut rules.next, c, id));
            if let Start::Function { function: Some(f), .. } = &chain.start {
                let returned = tree.functions.get(*f).into_iter().flat_map(|f| &f.origins.chains);
                returned.for_each(|&c| add(&mut rules.callers, c, id));
            }
            let args = chain.calls.iter().flat_map(|c| &c.args);
            args.flat_map(|a| &a.elements).for_each(|&c| add(&mut rules.around, c, id));
            if let Some(parent) = chain.parent {
                add(&mut rules.around, id, parent.chain);
            }
        }
        rules
    }

    /// The lines of [`on_lines`], each with its file.
    fn lines(&self, finding: &Finding) -> Vec<(usize, usize)> {
        let tree = self.tree;
        let mut places = vec![&finding.place];
        let id = tree.chains.iter().position(|c| c.place == finding.place);
        let mut seen = HashSet::new();
        let mut todo = id.map_or_default(|id| self.gone_on_with(id));
        while let Some(id) = todo.pop() {
            let Some(chain) = tree.chains.get(id).filter(|_| seen.insert(id)) else { continue };
            let start = match &chain.start {
                Start::Builder { args, .. } | Start::Function { args, .. } | Start::Unknown { args, .. } => args.as_slice(),
                Start::Element { .. } => &[],
            };
            let args = start.iter().chain(chain.calls.iter().flat_map(|c| &c.args));
            places.push(&chain.place);
            places.extend(chain.calls.iter().map(|c| &c.place));
            places.extend(args.filter(|a| a.elements.is_empty()).map(|a| &a.place));
            todo.extend(tree.origins(id).chains);
            todo.extend(tree.added(id));
        }
        let mut lines: Vec<(usize, usize)> = places.into_iter().map(|p| (p.file, p.line)).collect();
        if finding.message == needs_a_reason(finding.rule) {
            let text = tree.files.get(finding.place.file).map_or("", |f| f.text.as_str());
            let above: Vec<&str> = text.lines().take(finding.place.line).collect();
            lines.extend(marks(&above).map(|(at, _)| (finding.place.file, at + 1)));
        }
        lines
    }

    /// A control that nothing names: no `.label()`, and no text inside it.
    fn unnamed_control(&self, id: usize) -> Option<Finding> {
        let tree = self.tree;
        let chain = tree.chains.get(id)?;
        // A function with several ways out: each is judged on its own, and one that is a control without a name counts.
        let ways = match &chain.start {
            Start::Function { function: Some(f), .. } if chain.given.is_none() => {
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
        self.finding(id, UNNAMED_CONTROL, "4.1.2", format!("this {role} has no name: give it `.label(\"...\")`, or text"))
    }

    /// What is wrong with the element of `id`, unless a comment there pardons it.
    fn finding(&self, id: usize, rule: &'static str, wcag: &'static str, message: String) -> Option<Finding> {
        found(self.tree, &self.tree.chains.get(id)?.place, rule, wcag, message)
    }

    /// Everything that is called on the element of `id`, on any way through the code, and the builders it may begin with.
    /// `None` when a part of that is out of sight.
    fn whole(&self, id: usize) -> Option<Whole<'t>> {
        let mut whole = Whole { calls: Vec::new(), builders: Vec::new() };
        let mut seen = HashSet::new();
        let mut todo = self.gone_on_with(id);
        while let Some(id) = todo.pop() {
            if !seen.insert(id) {
                continue;
            }
            let chain = self.tree.chains.get(id)?;
            let from = self.tree.origins(id);
            if !from.complete || chain.handed_on || self.tree.calls(id).any(|c| self.own.contains(c.name.as_str())) {
                return None;
            }
            if let Start::Builder { name, .. } = &chain.start {
                whole.builders.push(name);
            }
            whole.calls.extend(self.tree.calls(id));
            todo.extend(from.chains);
        }
        Some(whole)
    }

    /// [`Tree::find`], but `Unknown` when only some way through the code goes on to call `method`:
    /// `if on { b = b.focusable(true) }`. The chain that does so is judged by itself.
    fn settled(&self, id: usize, method: &str) -> Found<'t> {
        let mut found = self.tree.find(id, method);
        if self.gone_on_with(id).into_iter().skip(1).flat_map(|c| self.tree.calls(c)).any(|c| c.name == method) {
            found.has = Has::Unknown;
        }
        found
    }

    /// The role that the element of `id` is given.
    fn role(&self, id: usize) -> Role<'t> {
        let role = self.settled(id, "role");
        let given = |c: &&'t Call| match c.args.first().map(|a| &a.kind) {
            Some(ArgKind::Text(role)) => Some(role.as_str()),
            _ => None,
        };
        match (role.has, role.calls.first().and_then(given)) {
            (Has::Never, _) => Role::Unset,
            (Has::Always, Some(first)) if role.calls.iter().all(|c| given(c) == Some(first)) => Role::Is(first),
            _ => Role::Unknown,
        }
    }

    /// Whether nobody hears of the element of `id` by itself: it is hidden, or something around it is hidden or is a
    /// control, whose content Rune reads as one thing.
    fn swallowed(&self, id: usize) -> bool {
        self.within(id, |c| c.name.contains("hidden") || makes_control(c)) || self.hidden(id)
    }

    /// Whether the element of `id` or something around it is hidden. Unlike [`Rules::in_hidden`] it looks at the callers
    /// of the functions around it too.
    fn hidden(&self, id: usize) -> bool {
        let hides = |c: &Call| c.name.contains("hidden");
        self.whole(id).is_some_and(|w| w.calls.iter().any(|c| hides(c))) || self.within(id, hides)
    }

    /// Whether something around the element of `id` has a call that `is` accepts. What is around a call to the function
    /// that returns it counts too.
    fn within(&self, id: usize, is: impl Fn(&Call) -> bool) -> bool {
        let own: HashSet<usize> = self.gone_on_with(id).into_iter().collect();
        let mut todo: Vec<usize> = own.iter().copied().collect();
        let mut seen = own.clone();
        while let Some(id) = todo.pop() {
            let history = self.tree.history(id).chains;
            let mut calls = history.iter().filter_map(|&c| self.tree.chains.get(c)).flat_map(|c| &c.calls);
            if !own.contains(&id) && calls.any(&is) {
                return true;
            }
            let up = [&self.next, &self.around, &self.callers].into_iter().filter_map(|m| m.get(id)).flatten();
            todo.extend(up.copied().filter(|&c| seen.insert(c)));
        }
        false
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
            if !whole.contains(&id) && self.tree.calls(id).any(|c| c.name == "a11y_hidden") {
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
            if !quiet_start || !from.complete || chain.handed_on || !self.tree.calls(id).all(|c| self.quiet_call(c, &mut todo)) {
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
            if self.tree.calls(id).any(|c| c.name.contains("hidden")) {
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
        if (may_name(call) && !given_blank) || self.own.contains(call.name.as_str()) {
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

/// See [`Rules::role`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role<'t> {
    /// The same literal on every way through the code.
    Is(&'t str),
    /// Surely none.
    Unset,
    /// It depends, or is out of sight.
    Unknown,
}

/// All that is seen of one element: see [`Rules::whole`].
struct Whole<'t> {
    calls: Vec<&'t Call>,
    builders: Vec<&'t str>,
}

impl Whole<'_> {
    /// Whether a call has one of `words` in its name.
    fn has(&self, words: &[&str]) -> bool {
        self.calls.iter().any(|c| words.iter().any(|w| c.name.contains(w)))
    }

    /// Whether it surely begins with one of `builders`.
    fn begins(&self, builders: &[&str]) -> bool {
        !self.builders.is_empty() && self.builders.iter().all(|b| builders.contains(b))
    }

    /// Whether a call may give it a name.
    fn named(&self) -> bool {
        self.calls.iter().any(|c| may_name(c) && (c.args.is_empty() || !c.args.iter().all(blank)))
    }
}

/// Whether `call` is one that names an element, going by its own name.
fn may_name(call: &Call) -> bool {
    NAMING.iter().any(|n| call.name.contains(n)) && !NO_NAME.contains(&call.name.as_str())
}

/// Whether `call` makes what it is called on a control.
fn makes_control(call: &Call) -> bool {
    let role = matches!(call.args.first().map(|a| &a.kind), Some(ArgKind::Text(r)) if CONTROLS.contains(&r.as_str()));
    matches!(call.name.as_str(), "href" | "on_press") || (call.name == "role" && role)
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

/// A finding at `place`, unless a comment there pardons it.
fn found(tree: &Tree, place: &Place, rule: &'static str, wcag: &'static str, message: String) -> Option<Finding> {
    let message = match pardon(tree, place, rule) {
        Some(true) => return None,
        Some(false) => needs_a_reason(rule),
        None => message,
    };
    Some(Finding { rule, wcag, place: place.clone(), message })
}

fn needs_a_reason(rule: &str) -> String {
    format!("`a11y-ok({rule})` needs a reason: `// a11y-ok({rule}): why`")
}

/// Whether a comment on the first line of `place`, or on the lines right above it, pardons `rule`:
/// `// a11y-ok(rule): why`. `Some(false)` when it gives no reason.
fn pardon(tree: &Tree, place: &Place, rule: &str) -> Option<bool> {
    let text = tree.files.get(place.file)?.text.as_str();
    let lines: Vec<&str> = text.lines().take(place.line).collect();
    marks(&lines).find_map(|(_, line)| reason(line, rule))
}

/// The last of `lines` and the comments right above it, each with its index: where a mark for that line may stand.
fn marks<'a>(lines: &'a [&'a str]) -> impl Iterator<Item = (usize, &'a str)> {
    let mut up = lines.iter().copied().enumerate().rev();
    up.next().into_iter().chain(up.take_while(|(_, l)| l.trim_start().starts_with("//")))
}

/// Whether the mark for `rule` in a comment on `line` gives a reason. `None` when there is no such mark.
fn reason(line: &str, rule: &str) -> Option<bool> {
    let (_, comment) = line.split_once("//")?;
    let (_, after) = comment.split_once(&format!("a11y-ok({rule})"))?;
    Some(after.strip_prefix(':').is_some_and(|why| !why.trim().is_empty()))
}

/// The marks without a reason that none of `found` is about: they pardon nothing, and still are a mistake. Only a comment
/// that begins with the mark is one, so that text about it isn't.
fn unexplained(tree: &Tree, found: &[Finding]) -> Vec<Finding> {
    let mut out = Vec::new();
    for (file, source) in tree.files.iter().enumerate() {
        let lines: Vec<&str> = source.text.lines().collect();
        // The lines whose mark is reported already, where it was meant to work.
        let said: HashSet<usize> = found
            .iter()
            .filter(|f| f.place.file == file && f.message == needs_a_reason(f.rule))
            .flat_map(|f| marks(lines.get(..f.place.line).unwrap_or_default()).map(|(at, _)| at).collect::<Vec<_>>())
            .collect();
        let tests = tree.functions.iter().filter(|f| f.place.file == file && f.test).map(|f| &f.place.bytes);
        let tests: Vec<_> = tests.collect();
        let views = || tree.chains.iter().filter(|c| c.place.file == file);
        if views().next().is_some() && views().all(|c| c.test) {
            continue;
        }
        for (at, line) in lines.iter().enumerate().filter(|(at, _)| !said.contains(at)) {
            let Some(start) = line.find("// a11y-ok(") else { continue };
            // `lines` leaves out what ends a line, so the place comes from the line itself.
            let from = line.as_ptr() as usize - source.text.as_ptr() as usize + start;
            let comment = line.get(start..).unwrap_or_default();
            if tests.iter().any(|t| t.contains(&from)) {
                continue;
            }
            for &(rule, wcag) in RULES {
                if comment.starts_with(&format!("// a11y-ok({rule})")) && reason(comment, rule) == Some(false) {
                    let column = line.get(..start).map_or(1, |before| before.chars().count() + 1);
                    let place = Place { file, line: at + 1, column, bytes: from..from + comment.len() };
                    out.push(Finding { rule, wcag, place, message: needs_a_reason(rule) });
                }
            }
        }
    }
    out
}
