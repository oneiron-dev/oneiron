//! The declaration, and the pack's rules on values: what a narrowing may do against a ceiling, an epoch's order,
//! the terms an offer keeps, and the two halves of the gate's sentence 6 that no row can prove before a delivery
//! exists. Grant's own fold of a pact is not reachable from a pack's contract and its moves are filled only by
//! signed acts, so these properties hold the pack's functions to the fold's stated rule, not to its code.

use crate::delivery_ledger::{Delivery, peer_delete_admitted};
use crate::pact_terms::{TermsFault, check_narrow, check_rescope, check_terms, covered, offer_id};
use crate::unsend::{Arrival, Choice, DeliveryState, ReplySetting, check_answer, land_reply};
use crate::{declaration, keys};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{GuestPower, PactParty, PactShare, PactState, PactTerms};
use core_pack_api::rows::scope::{Axis, Place};
use proptest::prelude::*;
use std::collections::BTreeSet;

const TEST: Purpose = Purpose::new("fed.unit_test");

fn id(text: &str) -> Id {
    Id::of(TEST, &[text.as_bytes()])
}

/// A place of one of three facets, whole or at one of two projects of it: a project's place is inside its facet's.
fn place(facet: u8, project: Option<u8>) -> Place {
    let project = project.map_or(Axis::Whole, |p| Axis::One(id(&format!("project-{p}"))));
    Place { world: id("world"), facet: Axis::One(id(&format!("facet-{facet}"))), relationship: Axis::Whole, project }
}

fn party(name: &str) -> PactParty {
    PactParty { vault: id(name), key: format!("stand-in-key-record-of-{name}").into_bytes() }
}

fn terms_of(epoch: u64, a: BTreeSet<PactShare>, b: BTreeSet<PactShare>) -> PactTerms {
    PactTerms::new(id("opening"), epoch, (party("vault-a"), a), (party("vault-b"), b))
}

fn powers() -> impl Strategy<Value = BTreeSet<GuestPower>> {
    prop_oneof![Just([GuestPower::Read].into()), Just([GuestPower::Propose].into()), Just([GuestPower::Read, GuestPower::Propose].into())]
}

fn share() -> impl Strategy<Value = PactShare> {
    (0u8..3, proptest::option::of(0u8..2), powers()).prop_map(|(facet, project, powers)| PactShare { place: place(facet, project), powers })
}

fn side() -> impl Strategy<Value = BTreeSet<PactShare>> {
    proptest::collection::btree_set(share(), 0..5)
}

/// A share that asks no more than `of`: the same place or a project inside it, and some of its powers.
fn narrower(of: &PactShare, deeper: bool, one_power: bool) -> PactShare {
    let mut place = of.place;
    if deeper && place.project == Axis::Whole {
        place.project = Axis::One(id("project-0"));
    }
    let powers = if one_power { of.powers.iter().take(1).copied().collect() } else { of.powers.clone() };
    PactShare { place, powers }
}

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the declaration validates");
    assert_eq!(d.pin(), declaration().pin());
}

#[test]
fn the_three_keys_that_guard_a_loss_are_risky_and_on_and_the_other_four_are_normal() {
    let d = declaration();
    let risky: BTreeSet<_> = d.keys.iter().filter(|key| !key.set_by.is_normal()).map(|key| key.name.clone()).collect();
    assert_eq!(risky, [keys::WRAPPER_STRIPS_VAULT_SHAPE, keys::RECEIVED_STAYS_FOREIGN, keys::PEER_DELETE_ONLY_OWN_DELIVERY].into());
    assert_eq!(d.keys.len(), 7);
}

/// A withdrawal drops the only stored copy of what an offer shows: the verb says it is one-way and names the loss.
#[test]
fn the_withdrawal_of_an_offer_declares_that_it_is_one_way_and_loses_data_with_no_copy() {
    use core_pack_api::decls::setting::Loss;
    use core_pack_api::{Access, Undo};
    let d = declaration();
    let withdraw = d.verbs.iter().find(|verb| verb.name == crate::verbs::OFFER_WITHDRAW).expect("declared");
    assert!(matches!(&withdraw.access, Access::Write { undo: Undo::OneWay, .. }), "{:?}", withdraw.access);
    assert_eq!(withdraw.losses, vec![Loss::DataWithNoCopy]);
}

proptest! {
    /// Old FIX 7933: a narrowing is free within the signed ceiling. Dropping shares, going deeper into a shared
    /// place and dropping powers never leaves the ceiling, on either side.
    #[test]
    fn a_narrowing_that_drops_shares_goes_deeper_or_drops_powers_stays_within_the_ceiling(a in side(), b in side(), keep in proptest::collection::vec(any::<(bool, bool, bool)>(), 10)) {
        let ceiling = terms_of(1, a.clone(), b.clone());
        let pick = |from: &BTreeSet<PactShare>, offset: usize| -> BTreeSet<PactShare> {
            from.iter().enumerate().filter(|(i, _)| keep[i + offset].0).map(|(i, s)| narrower(s, keep[i + offset].1, keep[i + offset].2)).collect()
        };
        let narrowed = terms_of(1, pick(&a, 0), pick(&b, 5));
        prop_assert_eq!(check_narrow(&narrowed, &ceiling), Ok(()));
        prop_assert_eq!(check_narrow(&ceiling, &ceiling), Ok(()));
    }

    /// A narrowing never widens: one share more at a place the ceiling's side does not hold, or one power more
    /// than the ceiling gives there, is refused, and so is a share moved to the other side.
    #[test]
    fn a_share_or_a_power_the_ceiling_does_not_give_is_no_narrowing(a in side(), b in side(), extra in share()) {
        let ceiling = terms_of(1, a.clone(), b.clone());
        let mut wider = a.clone();
        wider.insert(extra.clone());
        let asked = terms_of(1, wider, b.clone());
        prop_assert_eq!(check_narrow(&asked, &ceiling).is_ok(), covered(&extra, &a));
        // What one side shows gives the other side nothing.
        let mut crossed = b.clone();
        crossed.insert(extra.clone());
        prop_assert_eq!(check_narrow(&terms_of(1, a.clone(), crossed), &ceiling).is_ok(), covered(&extra, &b));
        // A place above a shared one is outside it, whatever its powers.
        let above = PactShare { place: Place { project: Axis::Whole, ..extra.place }, powers: extra.powers.clone() };
        if extra.place.project != Axis::Whole && !covered(&above, &a) {
            let mut up = a.clone();
            up.insert(above);
            prop_assert!(check_narrow(&terms_of(1, up, b), &ceiling).is_err());
        }
    }

    /// A narrowing names the signed terms' own pact, epoch and parties: the same shares under another epoch or
    /// opening are not a narrowing of these terms.
    #[test]
    fn the_same_shares_under_another_epoch_or_opening_are_no_narrowing(a in side(), b in side(), epoch in 2u64..9) {
        let ceiling = terms_of(1, a.clone(), b.clone());
        prop_assert!(check_narrow(&terms_of(epoch, a.clone(), b.clone()), &ceiling).is_err());
        let other = PactTerms { opening: id("another opening"), ..ceiling.clone() };
        prop_assert!(check_narrow(&other, &ceiling).is_err());
    }

    /// An epoch's order: a widening is prepared for the next epoch and no other, and an ended pact takes none.
    #[test]
    fn a_rescope_is_for_the_next_epoch_only_and_never_for_an_ended_pact(current in prop_oneof![0u64..5, Just(u64::MAX)], offered in prop_oneof![0u64..7, Just(u64::MAX)]) {
        for state in [PactState::Offered, PactState::Live, PactState::Suspended] {
            prop_assert_eq!(check_rescope(state, current, offered).is_ok(), current.checked_add(1) == Some(offered));
        }
        for ended in [PactState::Disconnected, PactState::Dissolved] {
            prop_assert!(check_rescope(ended, current, offered).is_err());
        }
    }

    /// The same terms are the same offer and the same pact, whichever party writes them first; terms that hold
    /// are kept; an epoch of 0, a vault with itself and a base place are not (old FIX 3016).
    #[test]
    fn terms_are_one_offer_whoever_writes_them_and_are_kept_only_when_they_hold(a in side(), b in side(), epoch in 1u64..9) {
        let ours = terms_of(epoch, a.clone(), b.clone());
        let theirs = PactTerms::new(id("opening"), epoch, (party("vault-b"), b.clone()), (party("vault-a"), a.clone()));
        prop_assert_eq!(offer_id(&ours), offer_id(&theirs));
        prop_assert_eq!(ours.pact_id(), theirs.pact_id());
        prop_assert_eq!(check_terms(&ours), Ok(()));
        prop_assert!(matches!(check_terms(&terms_of(0, a.clone(), b.clone())), Err(TermsFault::Malformed(_))));
        let alone = PactTerms { parties: [party("vault-a"), party("vault-a")], ..ours.clone() };
        prop_assert!(matches!(check_terms(&alone), Err(TermsFault::Malformed(_))));
        let mut base = a.clone();
        base.insert(PactShare { place: Place::whole_world(id("world")), powers: [GuestPower::Read].into() });
        prop_assert!(matches!(check_terms(&terms_of(epoch, base, b)), Err(TermsFault::Malformed(_))));
    }
}

/// The two ceilings on what a caller hands in, each refused with its own fault: a key record over 65,536 bytes and a
/// side of more than 4,096 shares. At the ceiling the terms are kept.
#[test]
fn terms_over_a_ceiling_are_too_large_and_terms_at_the_ceiling_are_kept() {
    use crate::pact_terms::{KEY_RECORD_MAX_BYTES, SHARES_MAX};
    let many = |n: usize| -> BTreeSet<PactShare> {
        (0..n).map(|i| PactShare { place: Place { project: Axis::One(id(&format!("project-{i}"))), ..place(0, None) }, powers: [GuestPower::Read].into() }).collect()
    };
    assert_eq!(check_terms(&terms_of(1, many(SHARES_MAX), BTreeSet::new())), Ok(()));
    assert!(matches!(check_terms(&terms_of(1, BTreeSet::new(), many(SHARES_MAX + 1))), Err(TermsFault::TooLarge(_))));
    let mut long_key = terms_of(1, BTreeSet::new(), BTreeSet::new());
    long_key.parties[1].key = vec![7; KEY_RECORD_MAX_BYTES];
    assert_eq!(check_terms(&long_key), Ok(()));
    long_key.parties[1].key.push(7);
    assert!(matches!(check_terms(&long_key), Err(TermsFault::TooLarge(_))));
}

fn delivered(record: u32, sender: u8, grant: u8) -> Delivery<u8, u32, u8> {
    Delivery { record, pact: [1; 32], epoch: 1, grant, source_vault: [sender; 32], digest: [0; 32], place: 10 }
}

/// Sentence 6, its second half, ON VALUES (no row of `fed.delivered` can exist before a delivery does): a delete
/// asked by a peer for a row that peer did not deliver is refused; so is one for a row it delivered under another
/// Grant; its own delivery under the same Grant is admitted; the refusal names the Setting that would admit it.
#[test]
fn a_delete_asked_by_a_peer_for_a_row_that_peer_did_not_deliver_is_refused_on_values() {
    let ledger = [delivered(1, 7, 1), delivered(2, 8, 1)];
    assert_eq!(peer_delete_admitted(&ledger, &[7; 32], &1, &1, true), Ok(()));
    let not_its_own = peer_delete_admitted(&ledger, &[7; 32], &1, &2, true).expect_err("another vault delivered row 2");
    assert!(not_its_own.contains("fed.peer_delete.only_own_delivery"));
    assert!(peer_delete_admitted(&ledger, &[7; 32], &2, &1, true).is_err(), "the same vault under another Grant");
    assert!(peer_delete_admitted(&ledger, &[7; 32], &1, &3, true).is_err(), "a row nobody delivered");
    assert_eq!(peer_delete_admitted(&ledger, &[7; 32], &1, &2, false), Ok(()), "the Setting, off, admits it");
}

/// Sentence 6, its first half, ON VALUES (no reply can arrive before a way in exists): an ask answered "decline"
/// with a reason moves the sender's state to declined; the answer deletes nothing and keeps every copy; a decline
/// with no reason is no answer.
#[test]
fn an_ask_answered_decline_with_a_reason_is_declined_at_the_sender_and_erases_nothing_on_values() {
    let decline = ReplySetting::from_value("decline").standing_answer::<u32>(1_000).expect("a standing decline");
    assert_eq!(decline.choice, Choice::Decline);
    assert!(decline.reason_code.is_some() && decline.delete.is_empty() && Choice::Decline.keeps_copies());
    assert_eq!(check_answer(&decline, 1_000), Ok(()));
    let bare = crate::unsend::Answer::<u32>::bare(Choice::Decline, None, Some(2_000));
    assert!(check_answer(&bare, 1_000).is_err(), "a decline carries its reason");
    assert_eq!(land_reply(Some(DeliveryState::Delivered), Choice::Decline.reply_outcome()), (Arrival::Filed, Some(DeliveryState::Declined)));
    assert_eq!(land_reply(Some(DeliveryState::Declined), Choice::Decline.reply_outcome()), (Arrival::AlreadyFiled, None), "the same reply again files nothing");
}
