// PORTED FROM crates/oneiron/src/authority/slip_vault/connect.rs @ fc850abbb26
// with crates/oneiron/src/authority/slip_vault/connect_lifecycle.rs and, for the two rules they call,
// crates/oneiron/src/federation/connect_grant.rs (`is_guest_slice`, `require_one_connect_per_peer`), all @ fc850abbb26.
//! The offer, the match, the narrow and the stop of a pact. Nothing flows before both Owners signed
//! the same terms at the same epoch; a widening needs a fresh signature of both at the next epoch; a
//! narrowing is free for each Owner, within the signed ceiling; an ended pact takes no other move.
//! The states mirror the fold of Grant's pact acts (G52) as `fed.relationship` keeps them; the
//! slips, keys and signatures are Grant's and Secret's. Terms here are plain sets: for each
//! direction the places and the bands it shares.

use std::collections::BTreeSet;

/// A pact's state, as the row mirrors the fold of Grant's acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum PactState {
    /// Live: what the terms name flows.
    Active,
    /// A divergence was found; nothing flows until a fresh terms signed by both heals it.
    Suspended,
    /// Ended: a vault started from the pact took over.
    Promoted,
    /// Ended: one Owner disconnected.
    Disconnected,
    /// Ended: one Owner dissolved it.
    Dissolved,
}

impl PactState {
    /// Whether the pact ended; an ended pact takes no further move.
    #[must_use]
    pub const fn is_ended(self) -> bool {
        matches!(self, Self::Promoted | Self::Disconnected | Self::Dissolved)
    }

    /// Whether anything flows under the pact in this state.
    #[must_use]
    pub const fn flows(self) -> bool {
        matches!(self, Self::Active)
    }

    /// The pack's word for the state.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Active => "connected",
            Self::Suspended => "suspended",
            Self::Promoted => "promoted",
            Self::Disconnected => "disconnected",
            Self::Dissolved => "dissolved",
        }
    }

    /// The state a move to `next` leaves: an ended state outranks any other and stays.
    #[must_use]
    pub const fn after(self, next: Self) -> Self {
        if self.is_ended() { self } else { next }
    }
}

/// What one direction of a pact shares: named places (never the base place) and bands.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct DirectionTerms<P: Ord> {
    pub places: BTreeSet<P>,
    pub bands: BTreeSet<String>,
}

impl<P: Ord + Clone> DirectionTerms<P> {
    /// Whether these terms are within `ceiling`: every place and band of them is one of its.
    #[must_use]
    pub fn is_within(&self, ceiling: &Self) -> bool {
        self.places.is_subset(&ceiling.places) && self.bands.is_subset(&ceiling.bands)
    }

    /// What both name: the effective terms when one is a narrowing of the other.
    #[must_use]
    pub fn meet(&self, other: &Self) -> Self {
        Self {
            places: self.places.intersection(&other.places).cloned().collect(),
            bands: self.bands.intersection(&other.bands).cloned().collect(),
        }
    }

    /// Whether a guest of the other vault can be given these terms: at least one named place, and
    /// never `base` (FIX 3016).
    #[must_use]
    pub fn is_guest_slice(&self, base: &P) -> bool {
        !self.places.is_empty() && !self.places.contains(base)
    }
}

/// A pact's terms by direction: `lo_to_hi` is what the vault with the byte-wise smaller id shares.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PactTerms<P: Ord> {
    pub lo_to_hi: DirectionTerms<P>,
    pub hi_to_lo: DirectionTerms<P>,
}

impl<P: Ord> PactTerms<P> {
    /// The terms from this vault's side: what it shares (`outbound`) and what the peer shares.
    #[must_use]
    pub fn from_own(local: &[u8; 32], peer: &[u8; 32], outbound: DirectionTerms<P>, inbound: DirectionTerms<P>) -> Self {
        if local <= peer {
            Self { lo_to_hi: outbound, hi_to_lo: inbound }
        } else {
            Self { lo_to_hi: inbound, hi_to_lo: outbound }
        }
    }

    /// This vault's two halves: (what it shares, what the peer shares with it).
    #[must_use]
    pub fn own_halves(&self, local: &[u8; 32], peer: &[u8; 32]) -> (&DirectionTerms<P>, &DirectionTerms<P>) {
        if local <= peer { (&self.lo_to_hi, &self.hi_to_lo) } else { (&self.hi_to_lo, &self.lo_to_hi) }
    }
}

/// One pact this vault holds, as the check of a new offer reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldPact {
    pub pact: [u8; 32],
    pub peer: [u8; 32],
    pub state: PactState,
}

/// Whether this vault may offer, or accept, a pact `pact` with `peer`: never with itself; the
/// peer's half names places and never base (FIX 3016); one live pact per peer, an exact retry of
/// the same pact apart (FIX 3016).
///
/// # Errors
/// The rule that refuses.
pub fn check_offer<P: Ord + Clone>(
    local: &[u8; 32],
    peer: &[u8; 32],
    pact: &[u8; 32],
    inbound: &DirectionTerms<P>,
    base: &P,
    held: &[HeldPact],
) -> Result<(), &'static str> {
    if local == peer {
        return Err("a vault cannot connect to itself");
    }
    if !inbound.is_guest_slice(base) {
        return Err("the peer's half of a pact must name places, never base");
    }
    if held.iter().any(|h| h.peer == *peer && !h.state.is_ended() && h.pact != *pact) {
        return Err("this vault already has a live pact with that peer vault");
    }
    Ok(())
}

/// Whether an arriving offer is addressed to this vault from another.
#[must_use]
pub fn offer_is_for(local: &[u8; 32], from: &[u8; 32], to: &[u8; 32]) -> bool {
    to == local && from != local
}

/// One Owner's signed half: the epoch and the terms it signed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedHalf<'a, P: Ord> {
    pub epoch: u64,
    pub terms: &'a PactTerms<P>,
}

/// Whether the two halves match: the same terms at the same epoch. Before they do, nothing flows.
#[must_use]
pub fn halves_match<P: Ord>(own: Option<&SignedHalf<'_, P>>, peer: Option<&SignedHalf<'_, P>>) -> bool {
    matches!((own, peer), (Some(a), Some(b)) if a.epoch == b.epoch && a.terms == b.terms)
}

/// What an accept of signed terms at an epoch does against what the pact logged at that epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcceptOutcome {
    /// Nothing logged at that epoch: the terms are taken.
    Taken,
    /// The same terms were logged: an exact retry answers the logged state again and applies nothing.
    Retry,
    /// Other terms were logged at that epoch while the pact is live: they were never signed by both.
    Refused,
}

/// An accept against the terms logged at the same epoch (FIX 7907).
#[must_use]
pub fn accept_against_logged<P: Ord>(state: Option<PactState>, logged: Option<&PactTerms<P>>, offered: &PactTerms<P>) -> AcceptOutcome {
    match (state, logged) {
        (Some(state), Some(logged)) if !state.is_ended() => {
            if logged == offered { AcceptOutcome::Retry } else { AcceptOutcome::Refused }
        }
        (Some(_), Some(_)) => AcceptOutcome::Retry,
        _ => AcceptOutcome::Taken,
    }
}

/// Whether a widening (a rescope) may be offered: the pact has not ended and the offer is for the
/// next epoch, signed afresh by both.
///
/// # Errors
/// The rule that refuses.
pub const fn check_rescope(state: PactState, current_epoch: u64, offered_epoch: u64) -> Result<(), &'static str> {
    if state.is_ended() {
        return Err("an ended pact takes no rescope");
    }
    match current_epoch.checked_add(1) {
        Some(next) if next == offered_epoch => Ok(()),
        _ => Err("a rescope is offered for the next epoch"),
    }
}

/// Whether an Owner's narrowing of what it shares may apply: free, within the signed ceiling (FIX
/// 7933). An Owner may widen its own narrowing back up to the ceiling; another party's narrowing
/// stays, and what flows is the meet of the ceiling and every party's narrowing ([`effective_terms`]).
///
/// # Errors
/// The rule that refuses.
pub fn check_narrow<P: Ord + Clone>(requested: &DirectionTerms<P>, ceiling: &DirectionTerms<P>) -> Result<(), &'static str> {
    if requested.is_within(ceiling) { Ok(()) } else { Err("a narrowing stays within the signed terms") }
}

/// What flows in one direction: the signed ceiling met with every party's narrowing.
#[must_use]
pub fn effective_terms<P: Ord + Clone>(ceiling: &DirectionTerms<P>, narrowings: &[DirectionTerms<P>]) -> DirectionTerms<P> {
    narrowings.iter().fold(ceiling.clone(), |acc, n| acc.meet(n))
}

/// What a disconnect does: `Ok(None)` when the pact is already disconnected (nothing new is
/// written), the new state otherwise. Both directions stop; nothing is erased.
///
/// # Errors
/// A pact that ended otherwise takes no further move.
pub const fn disconnect(state: PactState) -> Result<Option<PactState>, &'static str> {
    match state {
        PactState::Disconnected => Ok(None),
        PactState::Promoted | PactState::Dissolved => Err("an ended pact takes no further move"),
        PactState::Active | PactState::Suspended => Ok(Some(PactState::Disconnected)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terms(places: &[u8], bands: &[&str]) -> DirectionTerms<u8> {
        DirectionTerms { places: places.iter().copied().collect(), bands: bands.iter().map(|b| (*b).to_owned()).collect() }
    }

    #[test]
    fn nothing_flows_before_both_signed_the_same_terms_at_the_same_epoch() {
        let a = PactTerms { lo_to_hi: terms(&[1], &[]), hi_to_lo: terms(&[2], &[]) };
        let b = PactTerms { lo_to_hi: terms(&[1, 3], &[]), hi_to_lo: terms(&[2], &[]) };
        let half = |epoch, terms| SignedHalf { epoch, terms };
        assert!(!halves_match(Some(&half(1, &a)), None));
        assert!(!halves_match(Some(&half(1, &a)), Some(&half(2, &a))));
        assert!(!halves_match(Some(&half(1, &a)), Some(&half(1, &b))));
        assert!(halves_match(Some(&half(1, &a)), Some(&half(1, &a))));
    }

    #[test]
    fn an_ended_state_outranks_any_other_and_takes_no_move() {
        let all = [PactState::Active, PactState::Suspended, PactState::Promoted, PactState::Disconnected, PactState::Dissolved];
        for from in all {
            for to in all {
                let after = from.after(to);
                assert_eq!(after, if from.is_ended() { from } else { to });
            }
            assert_eq!(from.flows(), from == PactState::Active);
        }
        assert_eq!(disconnect(PactState::Active), Ok(Some(PactState::Disconnected)));
        assert_eq!(disconnect(PactState::Disconnected), Ok(None));
        assert!(disconnect(PactState::Dissolved).is_err());
        assert!(check_rescope(PactState::Disconnected, 1, 2).is_err());
    }

    #[test]
    fn a_widening_is_offered_only_for_the_next_epoch() {
        assert!(check_rescope(PactState::Active, 1, 2).is_ok());
        assert!(check_rescope(PactState::Active, 1, 3).is_err());
        assert!(check_rescope(PactState::Active, 1, 1).is_err());
        assert!(check_rescope(PactState::Suspended, u64::MAX, 0).is_err());
    }

    #[test]
    fn fix_7933_a_narrowing_is_free_within_the_ceiling_and_another_partys_stays() {
        let ceiling = terms(&[1, 2, 3], &["work"]);
        assert!(check_narrow(&terms(&[1], &["work"]), &ceiling).is_ok());
        assert!(check_narrow(&terms(&[1, 4], &[]), &ceiling).is_err());
        assert!(check_narrow(&terms(&[1], &["health"]), &ceiling).is_err());
        let flows = effective_terms(&ceiling, &[terms(&[1, 2], &["work"]), terms(&[2, 3], &["work"])]);
        assert_eq!(flows, terms(&[2], &["work"]));
    }

    #[test]
    fn fix_3016_one_live_pact_per_peer_and_the_peers_half_names_places_never_base() {
        let (local, peer, pact) = ([1; 32], [2; 32], [9; 32]);
        let base = 0u8;
        assert!(check_offer(&local, &local, &pact, &terms(&[1], &[]), &base, &[]).is_err());
        assert!(check_offer(&local, &peer, &pact, &terms(&[], &[]), &base, &[]).is_err());
        assert!(check_offer(&local, &peer, &pact, &terms(&[0, 1], &[]), &base, &[]).is_err());
        let live = HeldPact { pact: [8; 32], peer, state: PactState::Active };
        assert!(check_offer(&local, &peer, &pact, &terms(&[1], &[]), &base, std::slice::from_ref(&live)).is_err());
        assert!(check_offer(&local, &peer, &[8; 32], &terms(&[1], &[]), &base, std::slice::from_ref(&live)).is_ok(), "an exact retry");
        let ended = HeldPact { state: PactState::Disconnected, ..live };
        assert!(check_offer(&local, &peer, &pact, &terms(&[1], &[]), &base, &[ended]).is_ok());
        assert!(offer_is_for(&local, &peer, &local));
        assert!(!offer_is_for(&local, &local, &local));
    }

    #[test]
    fn fix_7907_other_terms_logged_at_the_epoch_refuse_and_the_same_are_a_retry() {
        let a = PactTerms { lo_to_hi: terms(&[1], &[]), hi_to_lo: terms(&[2], &[]) };
        let b = PactTerms { lo_to_hi: terms(&[1, 3], &[]), hi_to_lo: terms(&[2], &[]) };
        assert_eq!(accept_against_logged(None, None, &a), AcceptOutcome::Taken);
        assert_eq!(accept_against_logged(Some(PactState::Active), Some(&a), &a), AcceptOutcome::Retry);
        assert_eq!(accept_against_logged(Some(PactState::Active), Some(&a), &b), AcceptOutcome::Refused);
    }

    #[test]
    fn the_smaller_vault_id_shares_lo_to_hi() {
        let (small, big) = ([1; 32], [2; 32]);
        let from_small = PactTerms::from_own(&small, &big, terms(&[1], &[]), terms(&[2], &[]));
        let from_big = PactTerms::from_own(&big, &small, terms(&[2], &[]), terms(&[1], &[]));
        assert_eq!(from_small, from_big);
        assert_eq!(from_small.own_halves(&small, &big).0, &terms(&[1], &[]));
        assert_eq!(from_small.own_halves(&big, &small).0, &terms(&[2], &[]));
    }
}
