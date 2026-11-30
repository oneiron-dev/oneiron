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
    /// One machine's copy.
    type Copy: Clone + PartialEq + Debug;
    /// A move a machine makes on its own copy without asking another.
    type Move: Clone + Debug;
    /// The copy both machines start from.
    fn start() -> Self::Copy;
    fn moves() -> BoxedStrategy<Self::Move>;
    fn make(copy: &mut Self::Copy, by: &Self::Move);
    /// What `mine` holds once it took in everything `theirs` holds.
    fn take_in(mine: &Self::Copy, theirs: &Self::Copy) -> Self::Copy;
    /// The marked rules: what must hold on each copy at every moment. `Err` names the rule that broke.
    fn rules(copy: &Self::Copy) -> Result<(), String>;
}

/// Two machines move apart from one start and then meet: both hold the same, a second meeting changes
/// nothing, and the marked rules held on each copy all along.
pub fn converge<M: Apart>() -> Held {
    hold(H2, (vec(M::moves(), 0..12), vec(M::moves(), 0..12)), |(first, second)| {
        let apart = |moves: &[M::Move]| -> Result<M::Copy, String> {
            let mut copy = M::start();
            for by in moves {
                M::make(&mut copy, by);
                M::rules(&copy)?;
            }
            Ok(copy)
        };
        let (a, b) = (apart(&first)?, apart(&second)?);
        let (met_a, met_b) = (M::take_in(&a, &b), M::take_in(&b, &a));
        claim(met_a == met_b, "the two copies differ after they met")?;
        claim(M::take_in(&met_a, &b) == met_a, "a second meeting changed a copy")?;
        M::rules(&met_a)
    })
}
