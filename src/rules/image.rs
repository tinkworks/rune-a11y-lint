//! `unnamed-image`, as Rune's audit has it: an image in the accessibility tree without a name.

use crate::tree::Has;

use super::{Finding, Role, Rules, SILENT};

pub(super) const RULE: &str = "unnamed-image";

/// Builders whose element is an image whatever else it is given. A Lottie animation may bring its own name.
const DRAWN: &[&str] = &["canvas", "canvas_live", "canvas_vector", "canvas_vector_fit", "canvas_with"];

impl Rules<'_> {
    /// Text inside an image doesn't name it, but a text that is the image itself does.
    pub(super) fn unnamed_image(&self, id: usize) -> Option<Finding> {
        let whole = self.whole(id)?;
        let image = match self.role(id) {
            Role::Is("image" | "img") => whole.builders.iter().all(|b| SILENT.contains(b) || DRAWN.contains(b)),
            // Rune leaves an icon out of the tree unless it has a key or a name.
            Role::Unset => whole.begins(DRAWN) || (whole.begins(&["icon"]) && self.tree.find(id, "key").has == Has::Always),
            _ => false,
        };
        // An icon that is pressed is reported as a control.
        let control = whole.has(&["on_press", "href"]);
        if !image || control || whole.named() || self.swallowed(id) {
            return None;
        }
        self.finding(
            id,
            RULE,
            "1.1.1",
            "this image has no name: give it `.label(\"...\")`, or `.a11y_hidden()` if it only decorates".into(),
        )
    }
}
