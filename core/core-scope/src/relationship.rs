// PORTED FROM crates/oneiron-store/src/write_envelope/claim_body/relationship_scope.rs @ fc850abbb26
//! The relationship key of a row as a set, and its meet (ARCH-0022; design, "The retrieval filter
//! by identity": a row is read when "its relationship key is all or holds the active relationship").
//!
//! Three values stay apart, because each is an act its writer made: every relationship, these
//! relationships and no other, and nobody (the empty set). The meet of two keys never reaches a
//! relationship either side lacks. The old bytes of the key and its transcript are read by the
//! importer of old vaults, not here.
// TRIAL[seam-relationship-set]: `core_rows::scope::Axis` is the whole or one id and is `Copy` inside every `Place`, so a set cannot sit on the axis without changing every place; the set is kept here, beside the axis, until the seam carries it. `of_axis` and `axis` are the join: an axis is the set of none or one.

use crate::Axis;
use core_base::fingerprint::Id;
use serde::{Deserialize, Serialize};

/// A finite set of relationships: sorted, each once, however it was made or read.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(from = "Vec<Id>", into = "Vec<Id>")]
pub struct RelationshipSet(Vec<Id>);

impl From<Vec<Id>> for RelationshipSet {
    fn from(mut ids: Vec<Id>) -> RelationshipSet {
        ids.sort_unstable();
        ids.dedup();
        RelationshipSet(ids)
    }
}

impl From<RelationshipSet> for Vec<Id> {
    fn from(set: RelationshipSet) -> Vec<Id> {
        set.0
    }
}

impl RelationshipSet {
    pub fn ids(&self) -> &[Id] {
        &self.0
    }
    pub fn contains(&self, id: &Id) -> bool {
        self.0.binary_search(id).is_ok()
    }
}

/// The relationship key of a row, or of a filter a reader asks under.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RelationshipKey {
    /// Every relationship. A filter that names none is this (SC24: an unspecified filter is unrestricted).
    All,
    /// These and no other. The empty set is nobody.
    Set(RelationshipSet),
}

impl RelationshipKey {
    pub fn of(ids: impl IntoIterator<Item = Id>) -> RelationshipKey {
        RelationshipKey::Set(RelationshipSet::from(ids.into_iter().collect::<Vec<Id>>()))
    }

    /// The key an axis of a place says: the whole, or the set of its one id.
    pub fn of_axis(axis: &Axis) -> RelationshipKey {
        match axis {
            Axis::Whole => RelationshipKey::All,
            Axis::One(id) => RelationshipKey::of([*id]),
        }
    }

    /// The axis that says this key, when one can: a set of two or more, and the empty set, have none.
    pub fn axis(&self) -> Option<Axis> {
        match self {
            RelationshipKey::All => Some(Axis::Whole),
            RelationshipKey::Set(set) => match set.ids() {
                [one] => Some(Axis::One(*one)),
                _ => None,
            },
        }
    }

    /// True when the key holds nobody: a read under it gives nothing, and looks nothing up (SC20).
    pub fn is_nobody(&self) -> bool {
        matches!(self, RelationshipKey::Set(set) if set.ids().is_empty())
    }

    /// True when a row keyed so is in scope for the relationship `active`. Every member is looked
    /// at: there is no count or depth past which a set stops being read (SC24).
    pub fn includes(&self, active: &Id) -> bool {
        match self {
            RelationshipKey::All => true,
            RelationshipKey::Set(set) => set.contains(active),
        }
    }

    /// True when every relationship this key holds, `outer` holds too.
    pub fn is_inside(&self, outer: &RelationshipKey) -> bool {
        match (self, outer) {
            (_, RelationshipKey::All) => true,
            (RelationshipKey::All, RelationshipKey::Set(_)) => false,
            (RelationshipKey::Set(a), RelationshipKey::Set(b)) => a.ids().iter().all(|id| b.contains(id)),
        }
    }

    /// The stricter of two keys: `All` changes nothing, two sets give what both hold. It is always
    /// a value: when they share nothing it is nobody, which is a key like any other.
    pub fn meet(&self, other: &RelationshipKey) -> RelationshipKey {
        match (self, other) {
            (RelationshipKey::All, key) | (key, RelationshipKey::All) => key.clone(),
            (RelationshipKey::Set(a), RelationshipKey::Set(b)) => RelationshipKey::of(a.ids().iter().filter(|id| b.contains(id)).copied()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_values::id;
    use proptest::collection::vec;
    use proptest::prelude::*;

    fn key() -> impl Strategy<Value = RelationshipKey> {
        prop_oneof![Just(RelationshipKey::All), vec(0..5u8, 0..5).prop_map(|ns| RelationshipKey::of(ns.into_iter().map(|n| id(&format!("r{n}")))))]
    }

    proptest! {
        /// The laws of the old set arithmetic (SC24, SC20, a14): the meet holds a relationship exactly
        /// when both keys hold it, so it reaches nothing either side lacks; it is the same both ways
        /// round and in any grouping; and a key reads the same however its ids were listed.
        #[test]
        fn the_meet_of_two_relationship_keys_holds_exactly_what_both_hold(a in key(), b in key(), c in key(), n in 0..6u8) {
            let active = id(&format!("r{n}"));
            let ab = a.meet(&b);
            prop_assert_eq!(ab.includes(&active), a.includes(&active) && b.includes(&active));
            prop_assert!(ab.is_inside(&a) && ab.is_inside(&b));
            prop_assert_eq!(&ab, &b.meet(&a));
            prop_assert_eq!(ab.meet(&c), a.meet(&b.meet(&c)));
            prop_assert_eq!(a.meet(&a), a.clone());
            prop_assert_eq!(a.meet(&RelationshipKey::All), a.clone());
            if c.is_inside(&a) && c.is_inside(&b) {
                prop_assert!(c.is_inside(&ab), "a key inside both is outside their meet");
            }
            prop_assert_eq!(a.is_nobody(), (0..6u8).all(|m| !a.includes(&id(&format!("r{m}")))) && a != RelationshipKey::All);
            if let Some(axis) = a.axis() {
                prop_assert_eq!(RelationshipKey::of_axis(&axis), a.clone(), "an axis is the key of none or one");
            }
            let read_back: RelationshipKey = postcard::from_bytes(&postcard::to_allocvec(&a).unwrap()).unwrap();
            prop_assert_eq!(read_back, a);
        }
    }

    #[test]
    fn all_a_set_and_nobody_are_three_keys_and_a_set_is_sorted_once() {
        let (r1, r2) = (id("r1"), id("r2"));
        let nobody = RelationshipKey::of([]);
        assert!(nobody.is_nobody() && !RelationshipKey::All.is_nobody() && nobody != RelationshipKey::All);
        assert_eq!(RelationshipKey::of([r2, r1, r2]), RelationshipKey::of([r1, r2]));
        assert_eq!(RelationshipKey::of([r1]).meet(&RelationshipKey::of([r2])), nobody, "two keys that share nothing meet in nobody");
        assert_eq!(RelationshipKey::of([r1, r2]).axis(), None, "an axis cannot say a set of two");
        // A set read from bytes that list an id twice, out of order, is the same set.
        let listed: RelationshipSet = postcard::from_bytes(&postcard::to_allocvec(&vec![r2, r1, r2]).unwrap()).unwrap();
        assert_eq!(RelationshipKey::Set(listed), RelationshipKey::of([r1, r2]));
    }
}
