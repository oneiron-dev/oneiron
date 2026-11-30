//! H3 Used once: one Store, several takers: at most one taker and one outcome. The eight users of the shape
//! (design chapter 5, "Shapes that are built once"): a try's claim, a one-time pass, a hold, the settlement of
//! an ask, an invitation, a pairing link, a call already made, a reply slot.
//!
//! This is the property test on the calls, in every order a run generates. The model check of takers at once
//! comes after gate G1 and joins by the same trait.

use crate::{Held, claim, hold};
use proptest::collection::vec;
use proptest::strategy::BoxedStrategy;
use std::fmt::Debug;

const H3: &str = "H3 used once";

/// A thing that is taken once.
pub trait UsedOnce {
    /// What holds the thing: one Store's state.
    type Held: Debug;
    type Taker: Clone + PartialEq + Debug;
    type Outcome: PartialEq + Debug;
    /// The state in which nobody took it yet.
    fn fresh() -> Self::Held;
    fn takers() -> BoxedStrategy<Self::Taker>;
    /// One taker's call. `Some` when the thing is this taker's after the call, with the outcome it is told.
    fn take(held: &mut Self::Held, taker: &Self::Taker) -> Option<Self::Outcome>;
}

/// Whatever the order of the calls and however often each is sent: one taker has it, and every call of that
/// taker is told the first outcome.
pub fn at_most_one<U: UsedOnce>() -> Held {
    hold(H3, vec(U::takers(), 1..12), |calls| {
        let mut held = U::fresh();
        let mut first: Option<(U::Taker, U::Outcome)> = None;
        for taker in &calls {
            let Some(outcome) = U::take(&mut held, taker) else { continue };
            match &first {
                None => first = Some((taker.clone(), outcome)),
                Some((winner, told)) => {
                    claim(winner == taker, "a second taker took what was taken")?;
                    claim(told == &outcome, "the taker was told another outcome the second time")?;
                }
            }
        }
        Ok(())
    })
}
