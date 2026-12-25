//! Reads the view builder chains of a [Rune](https://github.com/anomalyco/rune) app from its source, without
//! building it.
//!
//! A chain is an element's builder and the calls on it: `row().key("save").role("button")`. [`read`] parses every
//! `.rs` file of a tree and gives a [`Tree`]: each [`Chain`] with its place, calls and arguments, the function
//! around it, the `if`, `match`, loops and closures it stands in, and where its element came from (a variable, a
//! helper function) or that this can't be seen.
//!
//! It knows names, not types. What it can't tell it says: [`Start::Unknown`], [`Origins::complete`],
//! [`Tree::unread`], [`Tree::unseen_calls`] and [`Tree::based`]. A rule that needs certainty stays silent there.
//!
//! No type of the parser is in this interface: a place holds the byte range of its source, so a caller that needs
//! more (a handler's body, say) parses [`Tree::text`] itself.

mod helper;
mod names;
pub mod rules;
mod source;
mod tree;
mod types;
mod walk;

pub use names::Names;
pub use source::{Failure, read, read_files, read_some};
pub use tree::{
    Arg, ArgKind, Based, Call, Chain, File, Found, Function, Given, Has, Hook, Kind, Origins, Param, Parent, Place, Returns, Start, Text,
    Tree, Unread, UnseenCall, Within,
};
