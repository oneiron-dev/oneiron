//! H5 Fold equals stored: every kept copy equals its function of the ground rows, also after a way back in
//! (VW-2; design chapter 6, "Five ways a view is kept").

use crate::{Held, claim, hold};
use proptest::collection::vec;
use proptest::sample::Index;
use proptest::strategy::BoxedStrategy;
use std::fmt::Debug;

const H5: &str = "H5 fold equals stored";

// TRIAL[seam-h5-kept-views]: a kept view joins by its row in the Register of kept views (sources, function, where kept), which no seam crate holds yet; until then by this trait.
/// A copy that is kept: an index, a count, a list of work owed.
pub trait KeptView {
    /// The ground rows the copy is a function of.
    type Ground: Clone + Debug;
    /// The copy as stored.
    type Kept: PartialEq + Debug;
    /// One act that changes ground rows.
    type Act: Clone + Debug;
    /// The state before any act: no ground rows, and the copy kept of none.
    fn start() -> (Self::Ground, Self::Kept);
    fn acts() -> BoxedStrategy<Self::Act>;
    /// The act as the engine applies it: the ground rows change and the copy is kept in step (in the commit, or
    /// once its markers are drained).
    fn apply(ground: &mut Self::Ground, kept: &mut Self::Kept, act: &Self::Act);
    /// The function: the copy worked out again from the ground rows alone.
    fn fold(ground: &Self::Ground) -> Self::Kept;
    /// A way back in (a restore, an image that lands): what the engine holds after it, from these ground rows.
    /// A copy that a way back in makes again by its fold keeps this body.
    fn back_in(ground: &Self::Ground) -> (Self::Ground, Self::Kept) {
        (ground.clone(), Self::fold(ground))
    }
}

/// After every act of any sequence, the kept copy is the fold of the ground rows; and so it is after a way
/// back in at any point of the sequence, and after every act that follows it.
pub fn equals<V: KeptView>() -> Held {
    hold(H5, (vec(V::acts(), 0..24), proptest::arbitrary::any::<Index>()), |(acts, back_in_at)| {
        let back_in_at = back_in_at.index(acts.len() + 1);
        let (mut ground, mut kept) = V::start();
        claim(kept == V::fold(&ground), "the kept copy differs from the fold before any act")?;
        for (done, act) in acts.iter().enumerate() {
            if done == back_in_at {
                (ground, kept) = V::back_in(&ground);
                claim(kept == V::fold(&ground), "the kept copy differs from the fold after a way back in")?;
            }
            V::apply(&mut ground, &mut kept, act);
            claim(kept == V::fold(&ground), "the kept copy differs from the fold of the ground rows")?;
        }
        Ok(())
    })
}
