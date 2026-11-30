//! H5 Fold equals stored: every kept copy equals its function of the ground rows, also after a way back in
//! (VW-2; design chapter 6, "Five ways a view is kept").

use crate::{Held, claim, hold};
use proptest::arbitrary::any;
use proptest::collection::vec;
use proptest::sample::Index;
use proptest::strategy::BoxedStrategy;
use std::fmt::Debug;

const H5: &str = "H5 fold equals stored";

// TRIAL[seam-h5-kept-views]: a kept view joins by its row in the Register of kept views (sources, function, where kept), which no seam crate holds yet; until then by this trait.
/// A copy that is kept: an index, a count, a list of work owed.
pub trait KeptView {
    /// Everything the engine holds: the ground rows and the copy kept of them. Plain values, or a vault in a
    /// folder of its own.
    type State;
    /// The copy, as a value that can be compared.
    type Kept: PartialEq + Debug;
    /// One act that changes ground rows.
    type Act: Clone + Debug;
    /// The state before any act.
    fn start() -> Self::State;
    fn acts() -> BoxedStrategy<Self::Act>;
    /// The act as the engine applies it: the ground rows change and the copy is kept in step (in the commit, or
    /// once its markers are drained).
    fn apply(state: &mut Self::State, act: &Self::Act);
    /// The copy as it is stored.
    fn stored(state: &Self::State) -> Self::Kept;
    /// The function: the copy worked out again from the ground rows alone.
    fn fold(state: &Self::State) -> Self::Kept;
    /// A way back in (a restore, an image that lands, an open after a stop): what the engine holds after it.
    fn back_in(state: Self::State) -> Self::State;
}

/// After every act of any sequence the stored copy is the fold of the ground rows; and so it is after a way
/// back in, taken once at any point of the sequence, and after every act that follows it.
pub fn equals<V: KeptView>() -> Held {
    hold(H5, (vec(V::acts(), 0..24), any::<Index>()), |(acts, back_in_at)| {
        let back_in_at = back_in_at.index(acts.len() + 1);
        let same = |state: &V::State, or: &str| claim(V::stored(state) == V::fold(state), or);
        let mut state = V::start();
        same(&state, "the kept copy differs from the fold before any act")?;
        for done in 0..=acts.len() {
            if done == back_in_at {
                state = V::back_in(state);
                same(&state, "the kept copy differs from the fold after a way back in")?;
            }
            if let Some(act) = acts.get(done) {
                V::apply(&mut state, act);
                same(&state, "the kept copy differs from the fold of the ground rows")?;
            }
        }
        Ok(())
    })
}
