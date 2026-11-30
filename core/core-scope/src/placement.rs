// PORTED FROM crates/oneiron/src/store/scope_stamps.rs @ fc850abbb26
//! The placement stamp written with a stored row (SC22), as two rules over values.
//!
//! The old engine ran eight hooks over a store handle to stamp, restamp and backfill a row's
//! place. Here a row is stamped once, at the write, and Scope says only two things: where a new
//! row is born, and what a later write of the same row may not do in passing. The Store keeps the
//! stamp; the Gate hands the values in. A [`Placement`] is where a row was WRITTEN; what a read is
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

/// A later write of the same row keeps its place and does not lower its band. Moving a row or
/// opening its band is an act of its own, which the Gate judges and records as a new stamp; a
/// write that is not that act does not do it in passing, and no stamp is replaced where it lies.
pub fn restamp(stored: &Placement, next: &Placement) -> Result<Placement, Refusal> {
    if next.place != stored.place || next.band < stored.band {
        return Err(Refusal::new(words::PLACEMENT_CHANGED_IN_PASSING, "a later write of a row would move it or lower its band without the act that does so"));
    }
    Ok(*next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_values::{band, place};
    use proptest::prelude::*;

    proptest! {
        /// SC22: a row is born where its producing act sits, else at its kind's declared default,
        /// else not at all; and a later write keeps the place and never lowers the band.
        #[test]
        fn sc_22_a_row_is_born_where_its_act_sits_and_a_later_write_does_not_move_it_or_lower_its_band(
            act in proptest::option::of((place(), band())), default in proptest::option::of((place(), band())), next in (place(), band()),
        ) {
            let stamp = |(place, band): (Place, u8)| Placement { place, band };
            let (act, default, next) = (act.map(stamp), default.map(stamp), stamp(next));
            let born = birth(act, default);
            prop_assert_eq!(born.clone().ok(), act.or(default));
            prop_assert_eq!(born.clone().err().map(|r| r.word), (act.is_none() && default.is_none()).then_some(words::PLACEMENT_UNPROVED));
            if let Ok(stored) = born {
                let later = restamp(&stored, &next);
                prop_assert_eq!(later.is_ok(), next.place == stored.place && next.band >= stored.band);
                let as_ruled = match later {
                    Ok(stamped) => stamped == next,
                    Err(refused) => refused.word == words::PLACEMENT_CHANGED_IN_PASSING,
                };
                prop_assert!(as_ruled);
                prop_assert_eq!(restamp(&stored, &stored), Ok(stored), "the same stamp again changes nothing");
            }
        }
    }
}
