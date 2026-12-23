// PORTED FROM crates/oneiron/src/store/scope_stamps.rs @ fc850abbb26
//! The placement stamp written with a stored row (SC22), as a rule over values.
//!
//! The old engine ran eight hooks over a store handle to stamp, restamp and backfill a row's
//! place. Here a row is stamped once, at the write, and Scope says only where a new row is born.
//! The Store keeps the stamp; the Gate hands the values in. A [`Placement`] is where a row was WRITTEN; what a read is
//! bounded by is a [`crate::ScopeValue`], another type, so the two are never mistaken (SC15).

use crate::{Place, words};
use core_base::register::Refusal;
use serde::{Deserialize, Serialize};

/// Where a row sits and its band, as stamped at the write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    pub place: Place,
    /// One of [`crate::level`].
    pub band: u8,
}

/// Where a new row is born: at the placement of the act that produces it, or else at the default
/// its kind declares. Nothing else is asked: no list from a caller and no place of another row can
/// be handed in. When neither says, the row has no proved place and is not written.
pub fn birth(producing_act: Option<Placement>, declared_default: Option<Placement>) -> Result<Placement, Refusal> {
    producing_act
        .or(declared_default)
        .ok_or_else(|| Refusal::new(words::PLACEMENT_UNPROVED, "neither the producing act nor the kind's declaration says where the row sits"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_values::{band, place};
    use proptest::prelude::*;

    proptest! {
        /// SC22: a row is born where its producing act sits, else at its kind's declared default,
        /// else not at all.
        #[test]
        fn sc_22_a_row_is_born_where_its_act_sits_or_at_its_kinds_default_and_else_not_at_all(
            act in proptest::option::of((place(), band())), default in proptest::option::of((place(), band())),
        ) {
            let stamp = |(place, band): (Place, u8)| Placement { place, band };
            let (act, default) = (act.map(stamp), default.map(stamp));
            let born = birth(act, default);
            prop_assert_eq!(born.clone().ok(), act.or(default));
            let nowhere = act.is_none() && default.is_none();
            let refused = nowhere.then_some(words::PLACEMENT_UNPROVED);
            prop_assert_eq!(born.err().map(|r| r.word), refused);
        }
    }
}
