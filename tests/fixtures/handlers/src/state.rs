//! The functions that `lib.rs` names.

pub struct State;

impl State {
    pub fn drag(&mut self, cx: &mut Cx) {}
    pub fn reset(s: &mut State, cx: &mut Cx) {}
}

pub fn save(s: &mut State, cx: &mut Cx) {}

// Two types have one of this name, but the type before it says which.
pub struct Other;

impl Other {
    pub fn drag(&mut self, cx: &mut Cx) {}
}
