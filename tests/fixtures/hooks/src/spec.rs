use rune::{State, Tx};

pub fn make_poll() -> fn(&mut State, f64, &mut Tx) -> bool {
    |s, _, _| s.step()
}
