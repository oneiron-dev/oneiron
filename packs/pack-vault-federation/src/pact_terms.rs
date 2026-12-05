// PORTED FROM crates/oneiron/src/authority/slip_vault/connect.rs @ fc850abbb26
// with crates/oneiron/src/authority/slip_vault/connect_lifecycle.rs and, for the rule they call,
// crates/oneiron/src/federation/connect_grant.rs (`is_guest_slice`), all @ fc850abbb26.
//! What the pack checks of a pact's terms BEFORE it keeps or shows them, on values of the core's own forms
//! (`core_pack_api::decls::grant::PactTerms`). The pack prepares and shows; it judges nothing: the match of two
//! signed halves, the state of a pact, the terms in force and every end are the fold of Grant's own acts, and
//! this module holds no copy of them. Kept from the old code: a vault never connects to itself and a side never
//! shows its base place (FIX 3016); a narrowing is free within the signed ceiling (FIX 7933); a widening is
//! offered for the next epoch, and an ended pact takes none.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{PactShare, PactState, PactTerms};
use core_pack_api::rows::scope::Place;
use std::collections::BTreeSet;

/// The most shares one side of the terms may name: a ceiling in code on what a caller hands in.
pub const SHARES_MAX: usize = 4_096;
/// The most open offers the pack keeps at one place, counted among the rows AT that place alone (the place the
/// make writes to; offers at places inside it or above it are not counted): a ceiling in code.
pub const OPEN_OFFERS_MAX: usize = 64;

/// An offer's id: a fingerprint of the bytes both Owners would sign.
const PURPOSE_OFFER: Purpose = Purpose::new("fed.offer");

/// The id of the offer of `terms`. The same terms are the same offer, whichever vault writes them.
#[must_use]
pub fn offer_id(terms: &PactTerms) -> Id {
    Id::of(PURPOSE_OFFER, &[&terms.signed_bytes()])
}

/// Why terms are not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TermsFault {
    /// They do not hold on their own.
    Malformed(&'static str),
    /// They pass a ceiling of this module.
    TooLarge(&'static str),
    /// A party carries a key record ([`carries_key_record`]).
    KeyRecord,
}

/// Whether a party of `terms` carries a key record. A key record is bytes a caller chose: nothing here can tell a
/// public key from any other bytes, so this build keeps NONE, in no row and in no held call, until the core gives
/// a checked public-key record. Terms are prepared with both key records empty.
#[must_use]
pub fn carries_key_record(terms: &PactTerms) -> bool {
    terms.parties.iter().any(|party| !party.key.is_empty())
}

/// Whether `terms` show nothing on either side. Such terms name no place, so no erase reaches a row kept of them:
/// a make and a redeem refuse them, and the Gate's question before a hold does too, so no held call keeps them.
#[must_use]
pub fn shows_nothing(terms: &PactTerms) -> bool {
    terms.shows.iter().all(BTreeSet::is_empty)
}

/// What terms hold on their own: two different vaults, the lower id first, so never a vault with itself (FIX
/// 3016); an epoch from 1; no side shows a whole world, its base place (FIX 3016: a guest is given named places,
/// never base); no key record ([`carries_key_record`]); and the ceiling on shares. The first three are the rules
/// Grant's fold asks of every move of a pact.
///
/// # Errors
/// The rule that refuses.
pub fn check_terms(terms: &PactTerms) -> Result<(), TermsFault> {
    if terms.parties[0].vault >= terms.parties[1].vault {
        return Err(TermsFault::Malformed("the terms name two different vaults, the lower id first"));
    }
    if terms.epoch == 0 {
        return Err(TermsFault::Malformed("an epoch counts from 1"));
    }
    if carries_key_record(terms) {
        return Err(TermsFault::KeyRecord);
    }
    if terms.shows.iter().any(|side| side.len() > SHARES_MAX) {
        return Err(TermsFault::TooLarge("a side names more than 4,096 shares"));
    }
    if terms.shows.iter().flatten().any(|share| share.place == Place::whole_world(share.place.world)) {
        return Err(TermsFault::Malformed("a side shows named places, never its base place"));
    }
    Ok(())
}

/// Whether `share` lies inside one share of `ceiling`: its place inside that share's place, its powers among its
/// powers. The rule by which Grant's fold reads "below the signed ceiling".
#[must_use]
#[allow(dead_code)] // called by `check_narrow` alone
pub(crate) fn covered(share: &PactShare, ceiling: &BTreeSet<PactShare>) -> bool {
    ceiling.iter().any(|c| share.place.is_inside(&c.place) && share.powers.is_subset(&c.powers))
}

/// Whether `requested` is a narrowing of `ceiling` that an Owner may prepare alone (FIX 7933): the same pact,
/// epoch and parties, and on each side every share inside the ceiling's side. An Owner may widen a narrowing of
/// their own back up to the ceiling; anything above it is a widening ([`check_rescope`]).
///
/// # Errors
/// The rule that refuses.
#[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
pub(crate) fn check_narrow(requested: &PactTerms, ceiling: &PactTerms) -> Result<(), &'static str> {
    if requested.opening != ceiling.opening || requested.epoch != ceiling.epoch || requested.parties != ceiling.parties {
        return Err("a narrowing names the pact, the epoch and the parties of the signed terms");
    }
    let within = requested.shows.iter().zip(&ceiling.shows).all(|(side, top)| side.iter().all(|share| covered(share, top)));
    if within { Ok(()) } else { Err("a narrowing stays within the signed terms") }
}

/// Whether a widening (a rescope) may be prepared: the pact has not ended and the offer is for the next epoch,
/// to be signed afresh by both Owners.
///
/// # Errors
/// The rule that refuses.
#[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
pub(crate) fn check_rescope(state: PactState, current_epoch: u64, offered_epoch: u64) -> Result<(), &'static str> {
    if state.is_ended() {
        return Err("an ended pact takes no rescope");
    }
    match current_epoch.checked_add(1) {
        Some(next) if next == offered_epoch => Ok(()),
        _ => Err("a rescope is offered for the next epoch"),
    }
}
