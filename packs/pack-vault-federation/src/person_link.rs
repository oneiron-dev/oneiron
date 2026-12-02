// PORTED FROM crates/oneiron/src/federation/coreference.rs @ fc850abbb26
//! The link between one person in both vaults (`fed.person_link`, FED-07, FED-I7). A link says two
//! persons are one person and NOTHING about their claims: it pools no claims and carries no weight.
//! It is local by default: nothing of it leaves this vault until the Owner gives a share consent
//! naming ONE pact, and a consent that names no pact, or another pact, links nothing. Here: the two
//! states, which consent counts for a link and a pact, the orientation a consent is filed against,
//! and what an unlink removes. The rows, the claims and the reads are the spine's.

/// A link's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LinkState {
    /// Asserted, not yet confirmed by the Owner; its claim is written as proposed.
    Proposed,
    /// Confirmed by the Owner; its claim is written as approved. Nothing else confirms a link.
    Confirmed,
}

/// One share consent as its claim reads, over the link `source -> target` it hangs on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareConsent<P> {
    pub source: P,
    pub target: P,
    /// The pact the consent names; `None` when its body names none or does not read.
    pub pact: Option<[u8; 32]>,
    /// The claim is live (not retracted or superseded).
    pub active: bool,
    /// The Owner approved the claim.
    pub approved: bool,
    /// The claim arrived from a peer: a peer asserting that WE consented vouches for nothing.
    pub from_peer: bool,
    pub valid_from: Option<u64>,
    pub valid_to: Option<u64>,
}

/// Whether a window holds `now`: both ends inclusive, an absent end open. A consent that has not
/// started, or has lapsed, is no consent.
#[must_use]
pub fn window_holds(valid_from: Option<u64>, valid_to: Option<u64>, now: u64) -> bool {
    valid_from.is_none_or(|from| from <= now) && valid_to.is_none_or(|to| now <= to)
}

impl<P: PartialEq> ShareConsent<P> {
    /// Whether this consent shares the link `source -> target` under `pact` at `now`: live,
    /// approved, written in this vault, in its window, on exactly that orientation, and naming
    /// exactly that pact.
    #[must_use]
    pub fn shares(&self, source: &P, target: &P, pact: &[u8; 32], now: u64) -> bool {
        self.active
            && self.approved
            && !self.from_peer
            && window_holds(self.valid_from, self.valid_to, now)
            && self.source == *source
            && self.target == *target
            && self.pact.as_ref() == Some(pact)
    }
}

/// Whether the link between `a` and `b` is shared under `pact` at `now`. EVERY stored orientation
/// is read: consent is a property of the link, not of which person was written as its source.
/// `stored(source, target)` says whether the link is stored that way; a consent outliving its link
/// vouches for nothing.
#[must_use]
pub fn link_shared_for_pact<P: PartialEq>(
    a: &P,
    b: &P,
    stored: impl Fn(&P, &P) -> bool,
    consents: &[ShareConsent<P>],
    pact: &[u8; 32],
    now: u64,
) -> bool {
    [(a, b), (b, a)]
        .into_iter()
        .any(|(source, target)| stored(source, target) && consents.iter().any(|c| c.shares(source, target, pact, now)))
}

/// The orientation a new consent is filed against, when the link is stored: `(a, b)` before
/// `(b, a)`, so the caller's order decides only the tie, never whether a link is found.
#[must_use]
pub fn orientation_to_file<P: Clone>(a: &P, b: &P, stored: impl Fn(&P, &P) -> bool) -> Option<(P, P)> {
    [(a, b), (b, a)]
        .into_iter()
        .find(|(source, target)| stored(source, target))
        .map(|(source, target)| (source.clone(), target.clone()))
}

/// What a claim on a link is about, as the unlink reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkClaimKind {
    /// The link's state claim.
    State,
    /// A share consent.
    ShareConsent,
    /// Anything else hung on the link.
    Other,
}

/// One claim hung on a stored orientation of a link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkClaim<P, C> {
    pub claim: C,
    pub source: P,
    pub target: P,
    pub kind: LinkClaimKind,
    pub active: bool,
}

/// What an unlink removes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlinkPlan<P, C> {
    /// Every stored orientation of the link.
    pub links: Vec<(P, P)>,
    /// Every live state claim and share consent on either orientation, each once, in id order.
    pub retract: Vec<C>,
}

/// What an unlink of `a` and `b` removes. `None` when no orientation is stored (nothing to
/// unlink); the spine then refuses and writes nothing.
#[must_use]
pub fn unlink_plan<P: Clone + PartialEq, C: Ord + Clone>(
    a: &P,
    b: &P,
    stored: impl Fn(&P, &P) -> bool,
    claims: &[LinkClaim<P, C>],
) -> Option<UnlinkPlan<P, C>> {
    let links: Vec<(P, P)> = [(a, b), (b, a)]
        .into_iter()
        .filter(|(source, target)| stored(source, target))
        .map(|(source, target)| (source.clone(), target.clone()))
        .collect();
    if links.is_empty() {
        return None;
    }
    let retract: std::collections::BTreeSet<C> = claims
        .iter()
        .filter(|c| c.active && c.kind != LinkClaimKind::Other)
        .filter(|c| [(a, b), (b, a)].into_iter().any(|(s, t)| c.source == *s && c.target == *t))
        .map(|c| c.claim.clone())
        .collect();
    Some(UnlinkPlan { links, retract: retract.into_iter().collect() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACT: [u8; 32] = [7; 32];

    fn consent(source: u8, target: u8) -> ShareConsent<u8> {
        ShareConsent { source, target, pact: Some(PACT), active: true, approved: true, from_peer: false, valid_from: Some(10), valid_to: Some(20) }
    }

    #[test]
    fn fed_i7_a_consent_that_names_no_pact_or_another_links_nothing() {
        let stored = |s: &u8, t: &u8| (*s, *t) == (1, 2);
        assert!(link_shared_for_pact(&1, &2, stored, &[consent(1, 2)], &PACT, 15));
        assert!(!link_shared_for_pact(&1, &2, stored, &[ShareConsent { pact: None, ..consent(1, 2) }], &PACT, 15));
        assert!(!link_shared_for_pact(&1, &2, stored, &[ShareConsent { pact: Some([8; 32]), ..consent(1, 2) }], &PACT, 15));
    }

    #[test]
    fn a_consent_from_a_peer_unapproved_lapsed_or_without_its_link_vouches_for_nothing() {
        let stored = |s: &u8, t: &u8| (*s, *t) == (1, 2);
        for bad in [
            ShareConsent { from_peer: true, ..consent(1, 2) },
            ShareConsent { approved: false, ..consent(1, 2) },
            ShareConsent { active: false, ..consent(1, 2) },
        ] {
            assert!(!link_shared_for_pact(&1, &2, stored, &[bad], &PACT, 15));
        }
        assert!(!link_shared_for_pact(&1, &2, stored, &[consent(1, 2)], &PACT, 21));
        assert!(!link_shared_for_pact(&1, &2, stored, &[consent(1, 2)], &PACT, 9));
        assert!(link_shared_for_pact(&1, &2, stored, &[consent(1, 2)], &PACT, 20), "both ends inclusive");
        assert!(!link_shared_for_pact(&1, &2, |_: &u8, _: &u8| false, &[consent(1, 2)], &PACT, 15));
    }

    #[test]
    fn every_orientation_is_read_and_the_argument_order_decides_only_the_tie() {
        let stored = |s: &u8, t: &u8| (*s, *t) == (2, 1);
        assert!(link_shared_for_pact(&1, &2, stored, &[consent(2, 1)], &PACT, 15));
        assert!(!link_shared_for_pact(&1, &2, stored, &[consent(1, 2)], &PACT, 15), "a consent on an orientation not stored");
        let both = |_: &u8, _: &u8| true;
        assert_eq!(orientation_to_file(&1, &2, both), Some((1, 2)));
        assert_eq!(orientation_to_file(&2, &1, both), Some((2, 1)));
        assert_eq!(orientation_to_file(&1, &2, stored), Some((2, 1)));
    }

    #[test]
    fn an_unlink_removes_both_orientations_and_their_live_state_and_consents() {
        let claim = |claim: u32, source: u8, target: u8, kind, active| LinkClaim { claim, source, target, kind, active };
        let claims = [
            claim(1, 1, 2, LinkClaimKind::State, true),
            claim(2, 2, 1, LinkClaimKind::ShareConsent, true),
            claim(3, 1, 2, LinkClaimKind::Other, true),
            claim(4, 1, 2, LinkClaimKind::ShareConsent, false),
            claim(5, 1, 3, LinkClaimKind::State, true),
        ];
        let plan = unlink_plan(&1, &2, |_: &u8, _: &u8| true, &claims).unwrap();
        assert_eq!(plan, UnlinkPlan { links: vec![(1, 2), (2, 1)], retract: vec![1, 2] });
        assert_eq!(unlink_plan(&1, &2, |_: &u8, _: &u8| false, &claims), None);
    }
}
