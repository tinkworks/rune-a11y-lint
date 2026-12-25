//! `missing-glyph`: Rune's audit has no such rule. A private-use character has a glyph only in the icon font it was made
//! for, and Rune looks for it in no other: without that font it draws an empty box.
//!
//! Any other character may come from a font of the system, so nothing is said about it.

use super::{Finding, Rules, found};
use crate::tree::Start;

pub(super) const RULE: &str = "missing-glyph";

/// Builders of a text whose first argument is what they show.
const SHOWN: &[&str] = &["rich", "text", "text_static"];

/// What a source that brings or names a font of its own has in it. Then that may have the glyph.
const FONTS: &[&str] = &[".otf", ".ttc", ".ttf", ".woff", "Family::Named", "Family::intern", "families", "font_url", "fonts"];

/// Whether no font that Rune brings has `c`: Inter and IBM Plex Mono use the stretches left out here.
fn missing(c: char) -> bool {
    let private = matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..='\u{ffffd}' | '\u{100000}'..='\u{10fffd}');
    private && !matches!(c, '\u{e000}'..='\u{e2dc}' | '\u{ee01}'..='\u{eee1}' | '\u{f6c3}' | '\u{f6d7}'..='\u{f6d8}')
}

impl Rules<'_> {
    /// Every text written with a glyph that no font has.
    pub(super) fn glyphs(&self) -> Vec<Finding> {
        let texts = self.tree.chains.iter().filter(|c| !c.test).filter_map(|c| match &c.start {
            Start::Builder { name, args } if SHOWN.contains(&name.as_str()) => args.first(),
            _ => None,
        });
        let texts = texts.flat_map(|a| &a.strings).filter_map(|t| Some((t, t.value.chars().find(|&c| missing(c))?)));
        let mut texts = texts.peekable();
        if texts.peek().is_none() || self.mentions(FONTS) {
            return Vec::new();
        }
        let say = |c: char| {
            let code = u32::from(c);
            format!("no font here has the glyph U+{code:04X}, so this draws an empty box: add its icon font, or use `icon(..)`")
        };
        texts.filter_map(|(t, c)| found(self.tree, &t.place, RULE, "1.1.1", say(c))).collect()
    }
}
