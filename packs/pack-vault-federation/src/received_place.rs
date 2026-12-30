// PORTED FROM crates/oneiron/src/federation/stale.rs @ fc850abbb26
// with crates/oneiron/src/federation/foreign_world.rs and crates/oneiron/src/federation/holdings.rs @ fc850abbb26.
//! The place of what arrived, and its stale mark (FED-04). A guest's content lands in a received
//! place of its own, never in the base one, keyed by the vault it came from (one place arriving
//! through two pacts keeps one placement). A pact that ends stops REFRESH, not READ: it writes one
//! additive mark for each received place (reason, epoch), the first mark wins for good, and every
//! delivered row still reads back. A place reads stale only while no live pact delivers it (FIX
//! 4312). What this vault holds from another is known from the delivery history. The place's id,
//! the rows and the leaving-out of a read (G96) are the core's.

pub use crate::delivery_ledger::DeliveryOrigin as DeliveredOrigin;
use crate::delivery_ledger::{Delivery, GuestActorProjection, project_delivery_origin};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::PactState;
use core_pack_api::rows::scope::Place;
use std::collections::{BTreeMap, BTreeSet};

/// Why a received place stopped refreshing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum StaleReason {
    Disconnected,
    Dissolved,
    /// A graduation, not a break, but it stops refresh through this pact as hard.
    Promoted,
}

impl StaleReason {
    /// The ONE mapping from a pact's state to a stale reason: `None` for a pact that has not ended,
    /// so a place is never marked with a reason its pact's state does not carry.
    #[must_use]
    pub const fn of_state(state: PactState) -> Option<Self> {
        match state {
            PactState::Disconnected => Some(Self::Disconnected),
            PactState::Dissolved => Some(Self::Dissolved),
            PactState::Offered | PactState::Live | PactState::Suspended => None,
        }
    }
}

/// The mark on a received place, written once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StaleMark {
    pub reason: StaleReason,
    /// The pact's epoch when it ended.
    pub epoch: u64,
}

/// One pact as the marking reads it: its state, its epoch at the end, and the places it registered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PactPlaces<P> {
    pub state: PactState,
    pub last_epoch: u64,
    pub places: Vec<P>,
}

/// The marks to write now: one for each place an ended pact registered that holds no mark yet. A
/// place already marked is never marked again, not even by a later end. When multiple ended pacts
/// register the same unmarked place, the winner is chosen canonically by minimum `(epoch, reason)`
/// so any permutation of `pacts` (or of each pact's `places`) produces the exact same marks.
#[must_use]
pub fn marks_due<P: Ord + Clone>(pacts: &[PactPlaces<P>], marked: &BTreeSet<P>) -> Vec<(P, StaleMark)> {
    let mut due = BTreeMap::<P, StaleMark>::new();
    for pact in pacts {
        let Some(reason) = StaleReason::of_state(pact.state) else { continue };
        let candidate = StaleMark { reason, epoch: pact.last_epoch };
        for place in pact.places.iter().filter(|p| !marked.contains(*p)) {
            due.entry(place.clone())
                .and_modify(|existing| {
                    if (candidate.epoch, candidate.reason) < (existing.epoch, existing.reason) {
                        *existing = candidate;
                    }
                })
                .or_insert(candidate);
        }
    }
    due.into_iter().collect()
}

/// Whether a received place reads stale: it holds a mark and no live pact delivers it now (FIX
/// 4312). The mark stays as history; a live pact's content refreshes.
#[must_use]
pub const fn reads_stale(mark: Option<&StaleMark>, delivered_by_a_live_pact: bool) -> bool {
    mark.is_some() && !delivered_by_a_live_pact
}

/// Whether `place` reads stale in a snapshot: it carries a [`StaleMark`] and is not present in
/// `live_inbound_places` (FIX 4312). Derives liveness strictly from the snapshot's live inbound
/// set rather than an unproved caller boolean.
#[must_use]
pub fn reads_stale_in_snapshot<P: Ord>(
    place: &P,
    mark: Option<&StaleMark>,
    live_inbound_places: &BTreeSet<P>,
) -> bool {
    mark.is_some() && !live_inbound_places.contains(place)
}

/// Admission verdict for a foreign guest claim arriving across a pact (FIX 4383).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForeignClaimAdmission {
    /// Withhold the claim so remapping does not invalidate its machine-signature binding.
    Withhold,
    /// Admit and land the claim in the received place.
    Land,
}

/// Decides whether a foreign guest claim may land in a received place (FIX 4383).
///
/// Claims bound to a machine signature are withheld; unbound claims land.
#[must_use]
pub const fn admit_foreign_claim(claim_bound_to_machine_sig: bool) -> ForeignClaimAdmission {
    if claim_bound_to_machine_sig {
        ForeignClaimAdmission::Withhold
    } else {
        ForeignClaimAdmission::Land
    }
}

/// The places here that an ask to delete names by the asker's own places: each one's received
/// place, and the base place as well when the ask names the asker's base. `None` (every place the
/// pact delivered) when the ask names none. A place that maps to nothing here matches nothing; it
/// never widens the ask.
#[must_use]
pub fn places_named_by_ask<P: Ord, Q: PartialEq>(
    requested: &[Q],
    received_place_of: impl Fn(&Q) -> Option<P>,
    asker_base: &Q,
    base_here: impl Fn() -> P,
) -> Option<BTreeSet<P>> {
    if requested.is_empty() {
        return None;
    }
    let mut here = BTreeSet::new();
    for place in requested {
        here.extend(received_place_of(place));
        if place == asker_base {
            here.insert(base_here());
        }
    }
    Some(here)
}

/// One delivery from the other vault, as the history keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivered<P, R> {
    pub place: P,
    pub record: R,
    pub pact: [u8; 32],
}

/// In delivery order, only actors whose records landed inside the requested place here.
#[must_use]
pub fn project_received_guests(
    deliveries: &[(Delivery<Place, Id, Id>, String)],
    scope: &Place,
) -> Vec<GuestActorProjection<Place, Id, Id>> {
    deliveries
        .iter()
        .filter(|(delivery, _)| delivery.place.is_inside(scope))
        .map(|(delivery, name)| project_delivery_origin(delivery, name))
        .collect()
}

pub use project_received_guests as project_received_guest_actors;

/// One place here that holds what the other vault delivered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldPlace<P, R> {
    pub place: P,
    /// The delivered records this vault still holds there.
    pub records: Vec<R>,
    /// The pacts with the other vault that delivered into it or registered it.
    pub pacts: Vec<[u8; 32]>,
    /// Whether a pact registered the place (a copied inquiry answer's place is not).
    pub registered: bool,
}

/// What this vault holds from one other vault, place by place: each place with the records a
/// delivery landed and `still_held(record, place)` says are still here (a record that landed again
/// in another place is held only where it now is), and each place a pact with that vault
/// registered, with or without a record left. A place with neither is left out. It reads delivery
/// facts, not today's Grants, and deletes nothing.
#[must_use]
pub fn holdings<P: Ord + Clone, R: Ord + Clone>(
    deliveries: &[Delivered<P, R>],
    registered: &[([u8; 32], P)],
    still_held: impl Fn(&R, &P) -> bool,
) -> Vec<HeldPlace<P, R>> {
    struct Held<R> {
        records: BTreeSet<R>,
        pacts: BTreeSet<[u8; 32]>,
        registered: bool,
    }
    let empty = || Held { records: BTreeSet::new(), pacts: BTreeSet::new(), registered: false };
    let mut places = BTreeMap::<P, Held<R>>::new();
    for d in deliveries {
        let held = places.entry(d.place.clone()).or_insert_with(empty);
        held.pacts.insert(d.pact);
        if still_held(&d.record, &d.place) {
            held.records.insert(d.record.clone());
        }
    }
    for (pact, place) in registered {
        let held = places.entry(place.clone()).or_insert_with(empty);
        held.pacts.insert(*pact);
        held.registered = true;
    }
    places
        .into_iter()
        .filter(|(_, h)| h.registered || !h.records.is_empty())
        .map(|(place, h)| HeldPlace { place, records: h.records.into_iter().collect(), pacts: h.pacts.into_iter().collect(), registered: h.registered })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_mark_wins_and_a_live_pact_marks_nothing() {
        let pacts = [
            PactPlaces { state: PactState::Live, last_epoch: 1, places: vec![1, 2] },
            PactPlaces { state: PactState::Disconnected, last_epoch: 3, places: vec![2, 3] },
            PactPlaces { state: PactState::Dissolved, last_epoch: 7, places: vec![3, 4] },
        ];
        let marked: BTreeSet<u8> = [4].into();
        let due = marks_due(&pacts, &marked);
        assert_eq!(due, vec![
            (2, StaleMark { reason: StaleReason::Disconnected, epoch: 3 }),
            (3, StaleMark { reason: StaleReason::Disconnected, epoch: 3 }),
        ]);
        let all: BTreeSet<u8> = [2, 3, 4].into();
        assert!(marks_due(&pacts, &all).is_empty(), "marking again writes nothing");
    }

    #[test]
    fn fix_4312_a_place_a_live_pact_delivers_does_not_read_stale() {
        let mark = StaleMark { reason: StaleReason::Promoted, epoch: 2 };
        assert!(reads_stale(Some(&mark), false));
        assert!(!reads_stale(Some(&mark), true));
        assert!(!reads_stale(None, false));
        assert_eq!(StaleReason::of_state(PactState::Suspended), None);
    }

    #[test]
    fn an_ask_names_its_received_places_and_never_widens() {
        let map = |q: &u8| (*q < 10).then_some(u32::from(*q) + 100);
        assert_eq!(places_named_by_ask(&[], map, &0, || 0), None);
        assert_eq!(places_named_by_ask(&[1, 50], map, &0, || 0), Some([101].into()));
        assert_eq!(places_named_by_ask(&[0], map, &0, || 0), Some([0, 100].into()));
    }

    #[test]
    fn holdings_read_the_delivery_history_and_the_registered_places() {
        let d = |place, record, pact| Delivered { place, record, pact: [pact; 32] };
        let deliveries = [d(1, 10, 1), d(1, 11, 1), d(2, 12, 2), d(3, 13, 1)];
        let held = holdings(&deliveries, &[([1; 32], 4)], |record, _| *record != 11 && *record != 13);
        assert_eq!(held.len(), 3);
        assert_eq!(held[0], HeldPlace { place: 1, records: vec![10], pacts: vec![[1; 32]], registered: false });
        assert_eq!(held[2], HeldPlace { place: 4, records: vec![], pacts: vec![[1; 32]], registered: true });
        assert!(held.iter().all(|h| h.place != 3), "a place with neither a record nor a registration is left out");
    }
}
