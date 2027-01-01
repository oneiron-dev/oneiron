//! H3 checks that successful calls have a single taker and outcome across retries.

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
        let mut wins = calls.iter().filter_map(|t| U::take(&mut held, t).map(|outcome| (t, outcome)));
        let Some((winner, first)) = wins.next() else { return Ok(()) };
        for (taker, told) in wins {
            claim(winner == taker, "a second taker took what was taken")?;
            claim(first == told, "the taker was told another outcome the second time")?;
        }
        Ok(())
    })
}
