//! `heading-without-level`: Rune's audit has no such rule. Without `.level()` a reader can't tell a page's title from
//! a section's, and the web mirror takes 2.

use super::{Finding, Role, Rules};

pub(super) const RULE: &str = "heading-without-level";

/// Rune's roles that are a heading.
const HEADINGS: &[&str] = &["heading", "section-header"];

impl Rules<'_> {
    pub(super) fn heading(&self, id: usize) -> Option<Finding> {
        let heading = matches!(self.role(id), Role::Is(role) if HEADINGS.contains(&role));
        if !heading || self.whole(id)?.has(&["level"]) || self.in_hidden(id) {
            return None;
        }
        self.finding(id, RULE, "1.3.1", "this heading has no level: give it `.level(1)` to `.level(6)`".into())
    }
}
