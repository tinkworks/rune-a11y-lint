//! Handlers given to calls on receivers out of sight, by each way of naming a function.

use state::{State, save};

mod state;

struct Panel;

impl Panel {
    fn close(&mut self, cx: &mut Cx) {}

    fn listen(app: &mut App, tx: &mut Tx, hidden: Handler) {
        app.on_visibility(save);
        app.on_visibility(Self::close);
        app.on_visibility(State::drag);
        app.on_visibility(&state::State::reset);
        let done = |s: &mut State, cx: &mut Cx| s.finish(cx);
        tx.on_anim_complete(0.2, done);
        // Written there, out of the tree, a parameter, and a type that has no such function.
        tx.on_anim_complete(0.2, |s, cx| s.finish(cx));
        app.on_visibility(other_crate::save);
        app.on_visibility(hidden);
        app.on_visibility(State::save);
        // Neither has the prefix and an argument.
        app.on_visibility();
        app.once(save);
    }
}
