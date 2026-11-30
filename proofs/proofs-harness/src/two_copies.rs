//! H2 Two copies: two machines act apart, then meet; the copies converge and the marked rules hold on each.
//!
//! This is the property twin. The model check that explores every order of events comes after gate G1 and
//! joins by the same trait.

use crate::{Held, claim, hold};
use proptest::collection::vec;
use proptest::strategy::BoxedStrategy;
use std::fmt::Debug;

const H2: &str = "H2 two copies";

// TRIAL[seam-h2-moves]: a move joins by its row in the Register of moves (name, class, decider), which no seam crate holds yet; until then by this trait.
/// Moves that any machine may make at any time, and how two copies take each other in.
pub trait Apart {
    /// One machine's copy: plain values, or a vault in a folder of its own.
    type Copy;
    /// A move a machine makes on its own copy without asking another.
    type Move: Clone + Debug;
    /// What one copy sends another: everything it holds.
    type Sent;
    /// What a reader can tell of a copy. Two copies that show the same are in one state.
    type Shown: PartialEq + Debug;
    /// Two copies of one vault, as two machines hold them before they act apart.
    fn start() -> (Self::Copy, Self::Copy);
    fn moves() -> BoxedStrategy<Self::Move>;
    fn make(copy: &mut Self::Copy, by: &Self::Move);
    fn send(copy: &Self::Copy) -> Self::Sent;
    fn receive(copy: &mut Self::Copy, sent: &Self::Sent);
    fn shown(copy: &Self::Copy) -> Self::Shown;
    /// The marked rules: what must hold on each copy at every moment. `Err` names the rule that broke.
    fn rules(copy: &Self::Copy) -> Result<(), String>;
}

/// Two machines move apart and then meet, each sending what it held before it heard the other: both show the
/// same; the same message again and a second meeting change nothing; the marked rules held on each copy all along.
pub fn converge<M: Apart>() -> Held {
    hold(H2, (vec(M::moves(), 0..12), vec(M::moves(), 0..12)), |(first, second)| {
        let (mut a, mut b) = M::start();
        for (copy, moves) in [(&mut a, &first), (&mut b, &second)] {
            for by in moves {
                M::make(copy, by);
                M::rules(copy)?;
            }
        }
        let (from_a, from_b) = (M::send(&a), M::send(&b));
        M::receive(&mut a, &from_b);
        M::receive(&mut b, &from_a);
        let met = M::shown(&a);
        claim(met == M::shown(&b), "the two copies differ after they met")?;
        M::receive(&mut a, &from_b);
        M::receive(&mut a, &M::send(&b));
        claim(M::shown(&a) == met, "a message that came again, or a second meeting, changed a copy")?;
        M::rules(&a)?;
        M::rules(&b)
    })
}
