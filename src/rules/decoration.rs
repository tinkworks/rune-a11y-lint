//! `decoration-not-hidden`: Rune's audit has no such rule. A box with a key is in the accessibility tree, as a group,
//! even when it only paints: a reader stops on it and hears nothing.

use crate::tree::Has;

use super::{Finding, Rules};

pub(super) const RULE: &str = "decoration-not-hidden";

const BOXES: &[&str] = &["col", "col_reverse", "el", "hairline", "row", "row_reverse", "rule"];

/// Calls that paint. Without one a box may be there for its place only.
const PAINT: &[&str] = &["border", "fill", "gradient", "shadow"];

/// A call with one of these in its name puts something in the box, or makes it more than paint.
const MORE: &[&str] = &[
    "a11y",
    "anchor",
    "checked",
    "child",
    "control",
    "drag",
    "drop",
    "edit",
    "expand",
    "focus",
    "group",
    "handler",
    "href",
    "image",
    "input",
    "key_",
    "lang",
    "level",
    "link",
    "live_region",
    "menu",
    "modal",
    "native",
    "on_",
    "owns",
    "pixels",
    "popover",
    "press",
    "region",
    "role",
    "row",
    "scroll",
    "select",
    "surface",
    "test_id",
    "tooltip",
    "value",
    "video",
    "virtual",
    "window",
];

impl Rules<'_> {
    pub(super) fn decoration(&self, id: usize) -> Option<Finding> {
        let whole = self.whole(id)?;
        let painted = whole.begins(&["hairline", "rule"]) || whole.has(PAINT);
        let only_paint = whole.begins(BOXES) && painted && !whole.has(MORE) && !whole.named();
        if !only_paint || self.tree.find(id, "key").has != Has::Always || self.swallowed(id) {
            return None;
        }
        self.finding(
            id,
            RULE,
            "1.1.1",
            "this only decorates, and its key puts it in the accessibility tree: give it `.a11y_hidden()`".into(),
        )
    }
}
