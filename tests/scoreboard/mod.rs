//! Compares what the rules find in an app's source with what Rune's audit finds in the same app, drawn.
//!
//! The audit names an element by its key, if it has one, and never says where it is written. So [`mark`] makes a copy of
//! the app in which each element carries the index of its chain, and `scripts/scoreboard/audit.rs` draws that copy and
//! writes down the marks beside each finding. It draws the app without marks too: [`score`] refuses to answer when the
//! audit then says anything else.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;

use rune_a11y_lint::{Start, Tree, rules};

/// The rules that Rune's audit has too, under the same name.
const SHARED: &[&str] = &["focus-role-mismatch", "unnamed-control", "unnamed-image"];

/// Calls that put an element in the accessibility tree by themselves: only there may a mark be its key.
const EXPOSED: &[&str] = &["drag", "focusable", "href", "label", "on_", "press", "role"];

/// The files of `tree`, with `crate::a11y_site(index, exposed, ..)` around each element.
pub(crate) fn mark(tree: &Tree) -> Vec<(PathBuf, String)> {
    let mut marks = vec![Vec::new(); tree.files.len()];
    let mut seen = HashSet::new();
    for (id, c) in tree.chains.iter().enumerate() {
        let (start, end) = (c.place.bytes.start, c.place.bytes.end);
        // What starts out of sight may be no element. One that is only gone on with gets its mark later.
        let element = (c.used || c.returned) && !matches!(c.start, Start::Unknown { .. });
        if !c.test && element && seen.insert((c.place.file, start, end)) {
            marks[c.place.file].push((start, end, id, exposed(tree, id)));
        }
    }
    let files = tree.files.iter().zip(marks).filter(|(_, marks)| !marks.is_empty());
    files.map(|(file, marks)| (file.path.clone(), wrap(&file.text, marks))).collect()
}

fn exposed(tree: &Tree, id: usize) -> bool {
    let from = tree.history(id).chains;
    let mut calls = from.iter().flat_map(|&c| &tree.chains[c].calls);
    calls.any(|c| EXPOSED.iter().any(|e| c.name.contains(e)))
}

fn wrap(text: &str, marks: Vec<(usize, usize, usize, bool)>) -> String {
    // At one place, what ends there is closed first, the inner before the outer; then the outer opens before the inner.
    let mut cuts = Vec::new();
    for (start, end, id, exposed) in marks {
        cuts.push(((start, 1, Reverse(end)), format!("crate::a11y_site({id}, {exposed}, ")));
        cuts.push(((end, 0, Reverse(start)), ")".to_string()));
    }
    cuts.sort();
    let (mut out, mut from) = (String::new(), 0);
    for ((at, ..), new) in cuts {
        out.push_str(&text[from..at]);
        out.push_str(&new);
        from = at;
    }
    out + &text[from..]
}

/// One finding of the audit, in one scene.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Issue {
    rule: String,
    role: String,
    detail: String,
}

/// What [`score`] found out. A place is `file:line:column`.
#[derive(Debug, Default)]
pub(crate) struct Score {
    pub(crate) scenes: usize,
    /// For each rule both have: its row in the table.
    pub(crate) rules: BTreeMap<&'static str, Row>,
    /// Findings by rules that the audit doesn't have.
    pub(crate) source_only: BTreeMap<&'static str, usize>,
    /// The places the audit reports by rules that the source check doesn't have.
    pub(crate) audit_only: BTreeMap<String, BTreeSet<String>>,
}

#[derive(Debug, Default)]
pub(crate) struct Row {
    /// The source's findings that the audit has too.
    pub(crate) both: BTreeSet<String>,
    /// The source's findings that the audit doesn't have, and why.
    pub(crate) missing: BTreeSet<String>,
    /// The audit's findings that the source check doesn't have.
    pub(crate) unseen: BTreeSet<String>,
}

/// Compares the findings in `tree` with `audit`, the lines that `scripts/scoreboard/audit.rs` wrote.
pub(crate) fn score(tree: &Tree, audit: &str) -> Result<Score, String> {
    let mut scenes: [BTreeMap<&str, Vec<Issue>>; 2] = Default::default();
    let mut found: BTreeSet<(String, Vec<usize>, String)> = BTreeSet::new();
    let mut drawn = HashSet::new();
    for line in audit.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let bad = || format!("not a line of the audit: {line}");
        let number = |n: &str| n.parse::<usize>().ok().filter(|&n| n < tree.chains.len()).ok_or_else(bad);
        let pass = |p: &str| ["plain", "marked"].iter().position(|x| *x == p).ok_or_else(bad);
        match fields[..] {
            ["scene", p, scene] => {
                scenes[pass(p)?].entry(scene).or_default();
            }
            ["drawn", site] => {
                drawn.insert(number(site)?);
            }
            ["issue", p, scene, rule, kind, key, detail, sites] => {
                let pass = pass(p)?;
                let issue = Issue { rule: rule.into(), role: kind.into(), detail: detail.into() };
                scenes[pass].entry(scene).or_default().push(issue);
                if pass == 1 {
                    let sites = sites.split(',').filter(|s| !s.is_empty()).map(number).collect::<Result<_, _>>()?;
                    let shown = if key.is_empty() { format!("a {kind} without a key") } else { format!("the {kind} {key:?}") };
                    found.insert((rule.into(), sites, shown));
                }
            }
            _ => return Err(bad()),
        }
    }
    scenes.iter_mut().flat_map(BTreeMap::values_mut).for_each(|s| s.sort());
    let [plain, marked] = scenes;
    if plain.is_empty() {
        return Err("no scene was drawn".into());
    }
    if plain != marked {
        let other = plain.keys().chain(marked.keys()).find(|s| plain.get(*s) != marked.get(*s));
        return Err(format!("the marks change what the audit says in the scene {}", other.unwrap_or(&"?")));
    }

    let mut score = Score { scenes: plain.len(), ..Score::default() };
    score.rules.extend(SHARED.iter().map(|r| (*r, Row::default())));
    let mut source: BTreeMap<&str, HashSet<usize>> = BTreeMap::new();
    for f in rules::check(tree) {
        let Some(row) = score.rules.get_mut(f.rule) else {
            *score.source_only.entry(f.rule).or_default() += 1;
            continue;
        };
        let site = tree.chains.iter().position(|c| c.place == f.place);
        source.entry(f.rule).or_default().extend(site);
        let has = |(rule, sites, _): &(String, Vec<usize>, String)| rule == f.rule && site.is_some_and(|s| sites.contains(&s));
        if found.iter().any(has) {
            row.both.insert(tree.show(&f.place));
        } else {
            let why = if site.is_some_and(|s| drawn.contains(&s)) { "drawn, but not reported" } else { "in no scene" };
            row.missing.insert(format!("{}: {why}", tree.show(&f.place)));
        }
    }
    let alone: HashSet<(String, usize)> = found.iter().filter(|f| f.1.len() == 1).map(|f| (f.0.clone(), f.1[0])).collect();
    for (rule, sites, shown) in found {
        // Elements with one key in one scene can't be told apart: all their places are given, unless one is known by itself.
        if sites.len() > 1 && sites.iter().any(|&s| alone.contains(&(rule.clone(), s))) {
            continue;
        }
        let places: Vec<String> = sites.iter().map(|&s| tree.show(&tree.chains[s].place)).collect();
        let place = if places.is_empty() { format!("place unknown: {shown}") } else { places.join(" or ") };
        match score.rules.get_mut(rule.as_str()) {
            Some(row) => {
                if !sites.iter().any(|s| source.get(rule.as_str()).is_some_and(|f| f.contains(s))) {
                    row.unseen.insert(place);
                }
            }
            None => {
                score.audit_only.entry(rule).or_default().insert(place);
            }
        }
    }
    Ok(score)
}

impl Score {
    pub(crate) fn missing(&self) -> usize {
        self.rules.values().map(|r| r.missing.len()).sum()
    }

    /// A table, then each place that only one of the two has.
    pub(crate) fn show(&self) -> String {
        let mut out = String::from(
            "| Rule | Source findings | Also in the audit | Places in the audit | Found from source |\n| --- | --- | --- | --- | --- |\n",
        );
        let (mut both, mut all, mut findings) = (0, 0, 0);
        for (rule, r) in &self.rules {
            let (b, a, f) = (r.both.len(), r.both.len() + r.unseen.len(), r.both.len() + r.missing.len());
            out += &format!("| `{rule}` | {f} | {b} | {a} | {} |\n", share(b, a));
            (both, all, findings) = (both + b, all + a, findings + f);
        }
        out += &format!("| Together | {findings} | {both} | {all} | {} |\n", share(both, all));
        let others: usize = self.audit_only.values().map(BTreeSet::len).sum();
        out += &format!(
            "\n{} scenes. With the audit's other rules: {both} of {} places, {}.\n",
            self.scenes,
            all + others,
            share(both, all + others)
        );
        for (rule, r) in &self.rules {
            out.extend(r.missing.iter().map(|p| format!("not in the audit: {rule}: {p}\n")));
            out.extend(r.unseen.iter().map(|p| format!("not seen from source: {rule}: {p}\n")));
        }
        out.extend(self.audit_only.iter().flat_map(|(rule, at)| at.iter().map(move |p| format!("no such rule here: {rule}: {p}\n"))));
        out.extend(self.source_only.iter().map(|(rule, n)| format!("no such rule in the audit: {rule}: {n} findings\n")));
        out
    }
}

fn share(part: usize, of: usize) -> String {
    if of == 0 { "-".into() } else { format!("{}%", (part * 200 + of) / (of * 2)) }
}
