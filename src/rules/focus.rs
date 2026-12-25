//! `focus-role-mismatch`, as Rune's audit has it: a control that can't take focus, and something that takes focus but
//! isn't a control.

use crate::tree::{ArgKind, Has};

use super::{Finding, Role, Rules, SILENT, TEXTS};

pub(super) const RULE: &str = "focus-role-mismatch";

/// The controls that must take focus themselves. An `option`, `tab`, `menuitem` or `treeitem` needn't where its list
/// does, and a `textbox`, `searchbox` or `combobox` is often a box around the field that does.
const FOCUSED: &[&str] = &["button", "checkbox", "link", "radio", "slider", "spinbutton", "switch"];

/// The roles that Rune's audit doesn't let take focus.
const NOT_FOCUSED: &[&str] = &[
    "alert",
    "article",
    "banner",
    "blockquote",
    "canvas",
    "code",
    "complementary",
    "contentinfo",
    "definition",
    "description-list",
    "feed",
    "figure",
    "form",
    "heading",
    "image",
    "img",
    "label",
    "list",
    "list-marker",
    "log",
    "main",
    "mark",
    "meter",
    "navigation",
    "note",
    "pane",
    "paragraph",
    "progressbar",
    "region",
    "rowgroup",
    "search",
    "section-header",
    "sidebar-list",
    "status",
    "tabpanel",
    "term",
    "text",
    "timer",
    "tooltip",
];

impl Rules<'_> {
    pub(super) fn focus(&self, id: usize) -> Option<Finding> {
        let whole = self.whole(id)?;
        let role = self.role(id);
        let plain = whole.builders.iter().all(|b| SILENT.contains(b) || TEXTS.contains(b));
        // Something disabled takes no focus; a caret, a link in a text and delegated actions bring their own.
        if !plain || whole.has(&["a11y_action", "a11y_focused", "caret", "disabled", "inert", "link"]) || self.hidden(id) {
            return None;
        }
        let focusable = self.settled(id, "focusable");
        let given = |on: bool| focusable.calls.iter().all(|c| c.args.first().is_some_and(|a| a.kind == ArgKind::Bool(on)));
        let message = match (focusable.has, role) {
            (Has::Always, Role::Is(role)) if given(true) && NOT_FOCUSED.contains(&role) => {
                format!("this takes focus, but a {role} isn't a control: give it a control's role, or take `.focusable(true)` away")
            }
            // With a handler Rune makes it a button, and one that scrolls a scroll view.
            (Has::Always, Role::Unset | Role::Is("group"))
                if given(true) && !whole.has(&["drag", "href", "modal", "on_", "press", "scroll", "virtual"]) =>
            {
                "this takes focus, but has no role: give it a control's role, or take `.focusable(true)` away".into()
            }
            (Has::Never | Has::Always, Role::Is(role)) if given(false) && FOCUSED.contains(&role) => {
                // Rune lets a button or a link be reached by a press alone, unless `Cx::web_focus` is on, and then what
                // is pressed takes focus by itself.
                let pressed = whole.has(&["href", "press"]);
                let reached = pressed && (matches!(role, "button" | "link") || self.mentions(&["web_focus"]));
                // Other calls about focus and `.on_step()` may make it take focus, and its list may take it instead.
                let other = whole.calls.iter().any(|c| c.name != "focusable" && (c.name.contains("focus") || c.name.contains("step")));
                if reached || other || self.mentions(&["active_descendant"]) {
                    return None;
                }
                return self.finding(id, RULE, "2.1.1", format!("this {role} can't take focus: give it `.focusable(true)`"));
            }
            _ => return None,
        };
        self.finding(id, RULE, "4.1.2", message)
    }

    /// Whether any file has one of `words`, or may: not every file was read.
    pub(super) fn mentions(&self, words: &[&str]) -> bool {
        self.tree.partial || self.tree.files.iter().any(|f| words.iter().any(|w| f.text.contains(w)))
    }
}
