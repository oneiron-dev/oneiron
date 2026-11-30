//! H8 It ends: a loop with a measure ends within it; a loop with none is declared and shown on the wait list
//! (design chapter 7, "Everything ends"). Nothing here adds a cap, an expiry or a count.

use crate::{Held, claim, hold};
use core_pack_api::base::register::Name;
use proptest::strategy::BoxedStrategy;
use std::fmt::Debug;

const H8: &str = "H8 it ends";

/// A loop, a chain or a wait that ends by a measure: rungs left, turns left, hops left.
pub trait Measured {
    type State: Clone + Debug;
    /// Any state the loop can start from.
    fn states() -> BoxedStrategy<Self::State>;
    fn measure(state: &Self::State) -> u64;
    /// One turn. `None`: the loop ended.
    fn turn(state: &Self::State) -> Option<Self::State>;
}

/// Every turn lowers the measure, so the loop ends within the measure it started with.
pub fn within_its_measure<L: Measured>() -> Held {
    hold(H8, L::states(), |start| {
        let mut state = start;
        while let Some(next) = L::turn(&state) {
            claim(L::measure(&next) < L::measure(&state), "a turn of the loop did not lower its measure")?;
            state = next;
        }
        Ok(())
    })
}

// TRIAL[seam-h8-wait-row]: the row of the Register of waiting states (END-9), which no seam crate holds yet; when it is a seam, this struct is that row.
/// What the wait list shows of a loop that may go on for ever: what it waits for, what it holds while it
/// waits, and the move that ends it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitRow {
    pub waits_for: Name,
    pub holds: Vec<Name>,
    pub ended_by: Name,
}

/// A loop that may go on for ever by design: a try that renews, a chain of hooks, an ask nobody answers.
pub trait Declared {
    type State: Clone + PartialEq + Debug;
    fn states() -> BoxedStrategy<Self::State>;
    /// True while the loop goes on in this state.
    fn goes_on(state: &Self::State) -> bool;
    /// The row the wait list shows for this state.
    fn on_wait_list(state: &Self::State) -> Option<WaitRow>;
    /// Its one stop, which needs no party who may be gone: a cancel, a write-off.
    fn stop(state: &Self::State) -> Self::State;
}

/// While the loop goes on it is on the wait list; its stop ends it, and the stop itself ends: a second stop
/// changes nothing.
pub fn declared_and_stopped<L: Declared>() -> Held {
    hold(H8, L::states(), |state| {
        claim(!L::goes_on(&state) || L::on_wait_list(&state).is_some(), "a loop with no measure goes on and is not on the wait list")?;
        let stopped = L::stop(&state);
        claim(!L::goes_on(&stopped), "the stop did not end the loop")?;
        claim(L::stop(&stopped) == stopped, "the stop changed something the second time")
    })
}
