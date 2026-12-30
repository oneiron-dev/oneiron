//! Fail-closed causal split-brain CRDT merge, deterministic `OPEN_OFFERS_MAX` reconciliation,
//! and prefix-indexed key helpers (Patch F4).
//!
//! Wall-clock timestamps (`changed_at_ms`) NEVER override causal `generation` or tombstone
//! dominance:
//! - Across generations, higher `CausalVersion::generation` wins (causal re-open after observing
//!   a tombstone).
//! - Within the same generation, tombstones strictly dominate live states regardless of clock
//!   skew: `OfferState::Withdrawn > OfferState::Open`, `InviteState::Revoked > InviteState::Open`,
//!   and `LinkStateSeen::Removed > LinkStateSeen::ConfirmedHere > LinkStateSeen::Proposed`.
//! - Lineage sets (`lineage_projects`, `lineage_persons`) always take the full set union so
//!   erasing any source project or person deletes every replicated or withdrawn row everywhere.

use crate::forms::{InviteState, LinkStateSeen, OfferState};
use crate::pact_terms::OPEN_OFFERS_MAX;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

/// Causal version ordering replicas by `(generation, lamport, device)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CausalVersion {
    pub generation: u64,
    pub lamport: u64,
    pub device: [u8; 32],
}

/// Replicated offer state for fail-closed split-brain CRDT merge.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplicatedOffer {
    pub offer_id: [u8; 32],
    pub place_hash: [u8; 16],
    pub state: OfferState,
    pub shows: BTreeSet<[u8; 32]>,
    pub lineage_projects: BTreeSet<[u8; 32]>,
    pub version: CausalVersion,
    pub first_opened_lamport: u64,
    pub changed_at_ms: u64,
}

/// Replicated invite state for fail-closed split-brain CRDT merge.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplicatedInvite {
    pub link_hash: [u8; 32],
    pub place_hash: [u8; 16],
    pub state: InviteState,
    pub lineage_projects: BTreeSet<[u8; 32]>,
    pub version: CausalVersion,
    pub changed_at_ms: u64,
}

/// Replicated person-link state for fail-closed split-brain CRDT merge.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplicatedLink {
    pub here_person: [u8; 32],
    pub other_vault: [u8; 32],
    pub there_person: [u8; 32],
    pub state: LinkStateSeen,
    pub lineage_persons: BTreeSet<[u8; 32]>,
    pub version: CausalVersion,
    pub changed_at_ms: u64,
}

const fn offer_state_rank(state: OfferState) -> u8 {
    match state {
        OfferState::Open => 0,
        OfferState::Withdrawn => 1,
    }
}

const fn invite_state_rank(state: InviteState) -> u8 {
    match state {
        InviteState::Open => 0,
        InviteState::Revoked => 1,
    }
}

const fn link_state_rank(state: LinkStateSeen) -> u8 {
    match state {
        LinkStateSeen::Proposed => 0,
        LinkStateSeen::ConfirmedHere => 1,
        LinkStateSeen::Removed => 2,
    }
}

fn offer_wins(a: &ReplicatedOffer, b: &ReplicatedOffer) -> bool {
    let key_a = (
        a.version.generation,
        offer_state_rank(a.state),
        a.version.lamport,
        &a.version.device,
        a.changed_at_ms,
        &a.offer_id,
        &a.place_hash,
    );
    let key_b = (
        b.version.generation,
        offer_state_rank(b.state),
        b.version.lamport,
        &b.version.device,
        b.changed_at_ms,
        &b.offer_id,
        &b.place_hash,
    );
    match key_a.cmp(&key_b) {
        Ordering::Greater => true,
        Ordering::Less => false,
        Ordering::Equal => match a.state {
            OfferState::Withdrawn => true,
            OfferState::Open => a.shows >= b.shows,
        },
    }
}

/// Fail-closed CRDT merge of two replicated offer states.
///
/// Commutative, associative, and idempotent on normalized offers:
/// - Always takes the set union of `lineage_projects` (including any `shows`) and
///   `first_opened_lamport = a.first_opened_lamport.min(b.first_opened_lamport)`.
/// - Higher `version.generation` wins; within the same generation, `OfferState::Withdrawn`
///   strictly dominates `OfferState::Open` regardless of `changed_at_ms` clock skew.
/// - Whenever the merged state is `OfferState::Withdrawn`, `shows` is cleared while
///   `lineage_projects` retains the full union so project erase deletes the row everywhere.
#[must_use]
pub fn merge_offer(a: &ReplicatedOffer, b: &ReplicatedOffer) -> ReplicatedOffer {
    let mut lineage_projects: BTreeSet<[u8; 32]> = a
        .lineage_projects
        .union(&b.lineage_projects)
        .copied()
        .collect();
    lineage_projects.extend(a.shows.iter().copied());
    lineage_projects.extend(b.shows.iter().copied());

    let first_opened_lamport = a.first_opened_lamport.min(b.first_opened_lamport);
    let winner = if offer_wins(a, b) { a } else { b };
    let shows = match winner.state {
        OfferState::Open => winner.shows.clone(),
        OfferState::Withdrawn => BTreeSet::new(),
    };

    ReplicatedOffer {
        offer_id: winner.offer_id,
        place_hash: winner.place_hash,
        state: winner.state,
        shows,
        lineage_projects,
        version: winner.version,
        first_opened_lamport,
        changed_at_ms: winner.changed_at_ms,
    }
}

/// Fail-closed CRDT merge of two replicated invite states.
///
/// Always unions `lineage_projects`. Higher `version.generation` wins; within the same
/// generation, `InviteState::Revoked` strictly dominates `InviteState::Open` regardless of
/// `changed_at_ms` clock skew.
#[must_use]
pub fn merge_invite(a: &ReplicatedInvite, b: &ReplicatedInvite) -> ReplicatedInvite {
    let lineage_projects: BTreeSet<[u8; 32]> = a
        .lineage_projects
        .union(&b.lineage_projects)
        .copied()
        .collect();
    let key_a = (
        a.version.generation,
        invite_state_rank(a.state),
        a.version.lamport,
        &a.version.device,
        a.changed_at_ms,
        &a.link_hash,
        &a.place_hash,
    );
    let key_b = (
        b.version.generation,
        invite_state_rank(b.state),
        b.version.lamport,
        &b.version.device,
        b.changed_at_ms,
        &b.link_hash,
        &b.place_hash,
    );
    let winner = if key_a >= key_b { a } else { b };

    ReplicatedInvite {
        link_hash: winner.link_hash,
        place_hash: winner.place_hash,
        state: winner.state,
        lineage_projects,
        version: winner.version,
        changed_at_ms: winner.changed_at_ms,
    }
}

/// Fail-closed CRDT merge of two replicated person-link states.
///
/// Always unions `lineage_persons`. Higher `version.generation` wins; within the same
/// generation, `LinkStateSeen::Removed > LinkStateSeen::ConfirmedHere > LinkStateSeen::Proposed`
/// regardless of `changed_at_ms` clock skew.
#[must_use]
pub fn merge_link(a: &ReplicatedLink, b: &ReplicatedLink) -> ReplicatedLink {
    let lineage_persons: BTreeSet<[u8; 32]> = a
        .lineage_persons
        .union(&b.lineage_persons)
        .copied()
        .collect();
    let key_a = (
        a.version.generation,
        link_state_rank(a.state),
        a.version.lamport,
        &a.version.device,
        a.changed_at_ms,
        &a.here_person,
        &a.other_vault,
        &a.there_person,
    );
    let key_b = (
        b.version.generation,
        link_state_rank(b.state),
        b.version.lamport,
        &b.version.device,
        b.changed_at_ms,
        &b.here_person,
        &b.other_vault,
        &b.there_person,
    );
    let winner = if key_a >= key_b { a } else { b };

    ReplicatedLink {
        here_person: winner.here_person,
        other_vault: winner.other_vault,
        there_person: winner.there_person,
        state: winner.state,
        lineage_persons,
        version: winner.version,
        changed_at_ms: winner.changed_at_ms,
    }
}

/// Deterministically reconciles split-brain excess open offers at a single place against
/// [`OPEN_OFFERS_MAX`] (`64`).
///
/// When more than `OPEN_OFFERS_MAX` offers are [`OfferState::Open`], open offers are sorted by
/// `(first_opened_lamport, offer_id)`: the oldest `OPEN_OFFERS_MAX` stay `Open`, and every
/// excess offer transitions to [`OfferState::Withdrawn`] with `shows` cleared while keeping
/// `lineage_projects` intact. Returns the overflowed `offer_id` list in deterministic sorted
/// order.
pub fn reconcile_open_offers_cap(
    offers_at_place: &mut BTreeMap<[u8; 32], ReplicatedOffer>,
) -> Vec<[u8; 32]> {
    let mut open: Vec<(u64, [u8; 32], [u8; 32])> = offers_at_place
        .iter()
        .filter(|(_, offer)| offer.state == OfferState::Open)
        .map(|(&key, offer)| (offer.first_opened_lamport, offer.offer_id, key))
        .collect();
    if open.len() <= OPEN_OFFERS_MAX {
        return Vec::new();
    }
    open.sort_unstable();
    let mut overflowed = Vec::with_capacity(open.len() - OPEN_OFFERS_MAX);
    for (_, offer_id, key) in open.into_iter().skip(OPEN_OFFERS_MAX) {
        if let Some(offer) = offers_at_place.get_mut(&key) {
            offer.state = OfferState::Withdrawn;
            offer.shows.clear();
        }
        overflowed.push(offer_id);
    }
    overflowed
}

/// Builds a 49-byte place-prefixed offer key `[place_hash_16 || b'/' || offer_id_32]`.
#[must_use]
pub fn place_prefixed_offer_key(place_hash: &[u8; 16], offer_id: &[u8; 32]) -> Vec<u8> {
    let mut key = Vec::with_capacity(49);
    key.extend_from_slice(place_hash);
    key.push(b'/');
    key.extend_from_slice(offer_id);
    key
}

/// Builds the 17-byte range prefix `[place_hash_16 || b'/']` for offers at `place_hash`.
#[must_use]
pub fn place_offer_prefix(place_hash: &[u8; 16]) -> [u8; 17] {
    let mut prefix = [0u8; 17];
    prefix[..16].copy_from_slice(place_hash);
    prefix[16] = b'/';
    prefix
}

/// Builds a 49-byte link-prefixed invite key `[link_hash_32 || b'/' || place_hash_16]`.
#[must_use]
pub fn link_prefixed_invite_key(link_hash: &[u8; 32], place_hash: &[u8; 16]) -> Vec<u8> {
    let mut key = Vec::with_capacity(49);
    key.extend_from_slice(link_hash);
    key.push(b'/');
    key.extend_from_slice(place_hash);
    key
}

/// Builds the 33-byte range prefix `[link_hash_32 || b'/']` for invites under `link_hash`.
#[must_use]
pub fn link_invite_prefix(link_hash: &[u8; 32]) -> [u8; 33] {
    let mut prefix = [0u8; 33];
    prefix[..32].copy_from_slice(link_hash);
    prefix[32] = b'/';
    prefix
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::ops::Bound;

    fn id32(tag: u8) -> [u8; 32] {
        [tag; 32]
    }

    fn id16(tag: u8) -> [u8; 16] {
        [tag; 16]
    }

    fn ver(generation: u64, lamport: u64, dev: u8) -> CausalVersion {
        CausalVersion {
            generation,
            lamport,
            device: id32(dev),
        }
    }

    fn set32(tags: &[u8]) -> BTreeSet<[u8; 32]> {
        tags.iter().copied().map(id32).collect()
    }

    fn merge_offer_map(into: &mut BTreeMap<[u8; 32], ReplicatedOffer>, batch: &[ReplicatedOffer]) {
        for offer in batch {
            into.entry(offer.offer_id)
                .and_modify(|existing| *existing = merge_offer(existing, offer))
                .or_insert_with(|| offer.clone());
        }
    }

    #[test]
    fn sync_merge_tombstones_dominate_clock_skew_and_preserve_lineage() {
        // --- Offer: Withdrawn beats Open despite +60_000 ms clock skew & higher lamport ---
        let offer_open_skewed = ReplicatedOffer {
            offer_id: id32(0x10),
            place_hash: id16(0x01),
            state: OfferState::Open,
            shows: set32(&[0xA1, 0xA2]),
            lineage_projects: set32(&[0xA1, 0xA2, 0xB1]),
            version: ver(1, 50, 9),
            first_opened_lamport: 12,
            changed_at_ms: 100_000 + 60_000,
        };
        let offer_withdrawn = ReplicatedOffer {
            offer_id: id32(0x10),
            place_hash: id16(0x01),
            state: OfferState::Withdrawn,
            shows: BTreeSet::new(),
            lineage_projects: set32(&[0xB2]),
            version: ver(1, 5, 1),
            first_opened_lamport: 7,
            changed_at_ms: 100_000,
        };
        let offer_open_other = ReplicatedOffer {
            offer_id: id32(0x10),
            place_hash: id16(0x01),
            state: OfferState::Open,
            shows: set32(&[0xA3]),
            lineage_projects: set32(&[0xA3]),
            version: ver(1, 20, 4),
            first_opened_lamport: 9,
            changed_at_ms: 150_000,
        };

        let ab = merge_offer(&offer_open_skewed, &offer_withdrawn);
        let ba = merge_offer(&offer_withdrawn, &offer_open_skewed);
        assert_eq!(ab, ba, "merge_offer must be commutative");
        assert_eq!(ab.state, OfferState::Withdrawn);
        assert!(ab.shows.is_empty(), "withdrawn offer must clear shows");
        assert_eq!(ab.lineage_projects, set32(&[0xA1, 0xA2, 0xB1, 0xB2]));
        assert_eq!(ab.first_opened_lamport, 7);
        assert_eq!(merge_offer(&ab, &ab), ab, "merge_offer must be idempotent");
        assert_eq!(
            merge_offer(&offer_open_skewed, &offer_open_skewed),
            offer_open_skewed
        );

        let assoc_l = merge_offer(
            &merge_offer(&offer_open_skewed, &offer_withdrawn),
            &offer_open_other,
        );
        let assoc_r = merge_offer(
            &offer_open_skewed,
            &merge_offer(&offer_withdrawn, &offer_open_other),
        );
        assert_eq!(assoc_l, assoc_r, "merge_offer must be associative");
        assert_eq!(assoc_l.state, OfferState::Withdrawn);
        assert!(assoc_l.shows.is_empty());
        assert_eq!(
            assoc_l.lineage_projects,
            set32(&[0xA1, 0xA2, 0xA3, 0xB1, 0xB2])
        );

        // Same generation, both Open: higher version wins and shows unioned into lineage_projects.
        let open_open = merge_offer(&offer_open_other, &offer_open_skewed);
        assert_eq!(
            open_open,
            merge_offer(&offer_open_skewed, &offer_open_other)
        );
        assert_eq!(open_open.state, OfferState::Open);
        assert_eq!(open_open.version, offer_open_skewed.version);
        assert_eq!(open_open.shows, offer_open_skewed.shows);
        assert_eq!(open_open.first_opened_lamport, 9);
        assert_eq!(open_open.lineage_projects, set32(&[0xA1, 0xA2, 0xA3, 0xB1]));

        // Higher generation causal re-open beats prior-generation tombstone.
        let offer_reopen = ReplicatedOffer {
            offer_id: id32(0x10),
            place_hash: id16(0x01),
            state: OfferState::Open,
            shows: set32(&[0xC1]),
            lineage_projects: set32(&[0xC1]),
            version: ver(2, 1, 1),
            first_opened_lamport: 99,
            changed_at_ms: 50_000,
        };
        let reopened = merge_offer(&ab, &offer_reopen);
        assert_eq!(reopened, merge_offer(&offer_reopen, &ab));
        assert_eq!(reopened.state, OfferState::Open);
        assert_eq!(reopened.version.generation, 2);
        assert_eq!(reopened.shows, set32(&[0xC1]));
        assert_eq!(
            reopened.lineage_projects,
            set32(&[0xA1, 0xA2, 0xB1, 0xB2, 0xC1])
        );
        assert_eq!(reopened.first_opened_lamport, 7);

        // Higher generation Withdrawn must clear any stale shows.
        let offer_gen3_withdrawn = ReplicatedOffer {
            offer_id: id32(0x10),
            place_hash: id16(0x01),
            state: OfferState::Withdrawn,
            shows: set32(&[0xD1]),
            lineage_projects: set32(&[0xD2]),
            version: ver(3, 1, 1),
            first_opened_lamport: 200,
            changed_at_ms: 10_000,
        };
        let gen3 = merge_offer(&reopened, &offer_gen3_withdrawn);
        assert_eq!(gen3, merge_offer(&offer_gen3_withdrawn, &reopened));
        assert_eq!(gen3.state, OfferState::Withdrawn);
        assert!(gen3.shows.is_empty());
        assert!(gen3.lineage_projects.contains(&id32(0xD1)));
        assert!(gen3.lineage_projects.contains(&id32(0xD2)));
        assert!(gen3.lineage_projects.contains(&id32(0xC1)));

        // --- Invite: Revoked beats Open despite +60_000 ms clock skew ---
        let invite_open = ReplicatedInvite {
            link_hash: id32(0x20),
            place_hash: id16(0x02),
            state: InviteState::Open,
            lineage_projects: set32(&[0x11]),
            version: ver(1, 30, 8),
            changed_at_ms: 200_000 + 60_000,
        };
        let invite_revoked = ReplicatedInvite {
            link_hash: id32(0x20),
            place_hash: id16(0x02),
            state: InviteState::Revoked,
            lineage_projects: set32(&[0x12]),
            version: ver(1, 3, 1),
            changed_at_ms: 200_000,
        };
        let invite_reopen = ReplicatedInvite {
            link_hash: id32(0x20),
            place_hash: id16(0x02),
            state: InviteState::Open,
            lineage_projects: set32(&[0x13]),
            version: ver(2, 1, 1),
            changed_at_ms: 10_000,
        };

        let inv_ab = merge_invite(&invite_open, &invite_revoked);
        assert_eq!(inv_ab, merge_invite(&invite_revoked, &invite_open));
        assert_eq!(inv_ab.state, InviteState::Revoked);
        assert_eq!(inv_ab.lineage_projects, set32(&[0x11, 0x12]));
        assert_eq!(merge_invite(&inv_ab, &inv_ab), inv_ab);
        assert_eq!(
            merge_invite(&inv_ab, &invite_reopen),
            merge_invite(&invite_open, &merge_invite(&invite_revoked, &invite_reopen))
        );
        let inv_reopened = merge_invite(&inv_ab, &invite_reopen);
        assert_eq!(inv_reopened.state, InviteState::Open);
        assert_eq!(inv_reopened.version.generation, 2);
        assert_eq!(inv_reopened.lineage_projects, set32(&[0x11, 0x12, 0x13]));

        // --- Link: Removed > ConfirmedHere > Proposed despite +60_000 ms clock skew ---
        let link_proposed = ReplicatedLink {
            here_person: id32(0x31),
            other_vault: id32(0x32),
            there_person: id32(0x33),
            state: LinkStateSeen::Proposed,
            lineage_persons: set32(&[0x41]),
            version: ver(1, 80, 9),
            changed_at_ms: 300_000 + 60_000,
        };
        let link_confirmed = ReplicatedLink {
            here_person: id32(0x31),
            other_vault: id32(0x32),
            there_person: id32(0x33),
            state: LinkStateSeen::ConfirmedHere,
            lineage_persons: set32(&[0x42]),
            version: ver(1, 40, 5),
            changed_at_ms: 300_000 + 30_000,
        };
        let link_removed = ReplicatedLink {
            here_person: id32(0x31),
            other_vault: id32(0x32),
            there_person: id32(0x33),
            state: LinkStateSeen::Removed,
            lineage_persons: set32(&[0x43]),
            version: ver(1, 10, 1),
            changed_at_ms: 300_000,
        };
        let link_reopen = ReplicatedLink {
            here_person: id32(0x31),
            other_vault: id32(0x32),
            there_person: id32(0x33),
            state: LinkStateSeen::Proposed,
            lineage_persons: set32(&[0x44]),
            version: ver(2, 1, 1),
            changed_at_ms: 1_000,
        };

        let pc = merge_link(&link_proposed, &link_confirmed);
        assert_eq!(pc, merge_link(&link_confirmed, &link_proposed));
        assert_eq!(pc.state, LinkStateSeen::ConfirmedHere);
        assert_eq!(pc.lineage_persons, set32(&[0x41, 0x42]));

        let pcr_l = merge_link(&pc, &link_removed);
        let pcr_r = merge_link(&link_proposed, &merge_link(&link_confirmed, &link_removed));
        assert_eq!(pcr_l, pcr_r, "merge_link must be associative");
        assert_eq!(pcr_l.state, LinkStateSeen::Removed);
        assert_eq!(pcr_l.lineage_persons, set32(&[0x41, 0x42, 0x43]));
        assert_eq!(merge_link(&pcr_l, &pcr_l), pcr_l);

        let link_gen2 = merge_link(&pcr_l, &link_reopen);
        assert_eq!(link_gen2, merge_link(&link_reopen, &pcr_l));
        assert_eq!(link_gen2.state, LinkStateSeen::Proposed);
        assert_eq!(link_gen2.version.generation, 2);
        assert_eq!(link_gen2.lineage_persons, set32(&[0x41, 0x42, 0x43, 0x44]));

        // Verify serde round-trip on all causal structs.
        let encoded = postcard::to_allocvec(&reopened).expect("encode ReplicatedOffer");
        let decoded: ReplicatedOffer =
            postcard::from_bytes(&encoded).expect("decode ReplicatedOffer");
        assert_eq!(decoded, reopened);
        let encoded_inv = postcard::to_allocvec(&inv_reopened).expect("encode ReplicatedInvite");
        let decoded_inv: ReplicatedInvite =
            postcard::from_bytes(&encoded_inv).expect("decode ReplicatedInvite");
        assert_eq!(decoded_inv, inv_reopened);
        let encoded_link = postcard::to_allocvec(&link_gen2).expect("encode ReplicatedLink");
        let decoded_link: ReplicatedLink =
            postcard::from_bytes(&encoded_link).expect("decode ReplicatedLink");
        assert_eq!(decoded_link, link_gen2);
    }

    #[test]
    fn reconcile_open_offers_cap_converges_deterministically_at_64() {
        let place = id16(0x55);
        let mut partition_a = Vec::with_capacity(40);
        let mut partition_b = Vec::with_capacity(40);

        // 40 + 40 = 80 distinct open offers across two partitions, with intentional
        // first_opened_lamport ties so offer_id tie-breaking is also exercised.
        for i in 0u8..40 {
            let mut oid_a = [0u8; 32];
            oid_a[0] = 0x10;
            oid_a[31] = i;
            let proj_a = id32(100 + i);
            partition_a.push(ReplicatedOffer {
                offer_id: oid_a,
                place_hash: place,
                state: OfferState::Open,
                shows: BTreeSet::from([proj_a]),
                lineage_projects: BTreeSet::from([proj_a, id32(0xFE)]),
                version: ver(1, u64::from(i) + 1, 1),
                first_opened_lamport: u64::from(i / 2),
                changed_at_ms: 1_000 + u64::from(i),
            });

            let mut oid_b = [0u8; 32];
            oid_b[0] = 0x20;
            oid_b[31] = 39 - i;
            let proj_b = id32(150 + i);
            partition_b.push(ReplicatedOffer {
                offer_id: oid_b,
                place_hash: place,
                state: OfferState::Open,
                shows: BTreeSet::from([proj_b]),
                lineage_projects: BTreeSet::from([proj_b, id32(0xFF)]),
                version: ver(1, u64::from(i) + 1, 2),
                first_opened_lamport: u64::from(i / 2) + 10,
                changed_at_ms: 5_000 + u64::from(i),
            });
        }

        // Pre-existing withdrawn offer must not count toward OPEN_OFFERS_MAX.
        let preexisting_withdrawn = ReplicatedOffer {
            offer_id: id32(0x01),
            place_hash: place,
            state: OfferState::Withdrawn,
            shows: BTreeSet::new(),
            lineage_projects: set32(&[0xEE]),
            version: ver(1, 1, 3),
            first_opened_lamport: 0,
            changed_at_ms: 500,
        };

        let mut map_ab = BTreeMap::new();
        map_ab.insert(
            preexisting_withdrawn.offer_id,
            preexisting_withdrawn.clone(),
        );
        merge_offer_map(&mut map_ab, &partition_a);
        merge_offer_map(&mut map_ab, &partition_b);

        let mut map_ba = BTreeMap::new();
        map_ba.insert(preexisting_withdrawn.offer_id, preexisting_withdrawn);
        merge_offer_map(&mut map_ba, &partition_b);
        merge_offer_map(&mut map_ba, &partition_a);

        // Compute the expected oldest 64 and overflow 16 by (first_opened_lamport, offer_id).
        let mut expected_order: Vec<(u64, [u8; 32])> = partition_a
            .iter()
            .chain(partition_b.iter())
            .map(|o| (o.first_opened_lamport, o.offer_id))
            .collect();
        expected_order.sort_unstable();
        let expected_kept: BTreeSet<[u8; 32]> = expected_order[..OPEN_OFFERS_MAX]
            .iter()
            .map(|(_, id)| *id)
            .collect();
        let expected_overflow: Vec<[u8; 32]> = expected_order[OPEN_OFFERS_MAX..]
            .iter()
            .map(|(_, id)| *id)
            .collect();

        let overflow_ab = reconcile_open_offers_cap(&mut map_ab);
        let overflow_ba = reconcile_open_offers_cap(&mut map_ba);

        assert_eq!(map_ab, map_ba, "reconciled maps must converge bit-for-bit");
        assert_eq!(
            overflow_ab, overflow_ba,
            "overflow lists must converge bit-for-bit"
        );
        assert_eq!(overflow_ab.len(), 16);
        assert_eq!(overflow_ab, expected_overflow);

        let open_ids: BTreeSet<[u8; 32]> = map_ab
            .values()
            .filter(|o| o.state == OfferState::Open)
            .map(|o| o.offer_id)
            .collect();
        assert_eq!(open_ids.len(), OPEN_OFFERS_MAX);
        assert_eq!(open_ids, expected_kept);

        for id in &overflow_ab {
            let offer = &map_ab[id];
            assert_eq!(offer.state, OfferState::Withdrawn);
            assert!(offer.shows.is_empty(), "overflowed offer must clear shows");
            assert_eq!(
                offer.lineage_projects.len(),
                2,
                "overflowed offer must retain lineage_projects intact"
            );
        }

        // Idempotence: a second reconciliation pass is a no-op.
        let second_pass = reconcile_open_offers_cap(&mut map_ab);
        assert!(second_pass.is_empty());
        assert_eq!(map_ab, map_ba);

        // --- Prefix-indexed key layout and range isolation ---
        let place_a = id16(0x10);
        let place_b = id16(0x11);
        let offer_1 = id32(0x01);
        let offer_2 = id32(0x02);

        let key_a1 = place_prefixed_offer_key(&place_a, &offer_1);
        let key_a2 = place_prefixed_offer_key(&place_a, &offer_2);
        let key_b1 = place_prefixed_offer_key(&place_b, &offer_1);
        assert_eq!(key_a1.len(), 49);
        assert_eq!(&key_a1[..16], &place_a);
        assert_eq!(key_a1[16], b'/');
        assert_eq!(&key_a1[17..], &offer_1);

        let prefix_a = place_offer_prefix(&place_a);
        assert_eq!(prefix_a.len(), 17);
        assert!(key_a1.starts_with(&prefix_a));
        assert!(key_a2.starts_with(&prefix_a));
        assert!(!key_b1.starts_with(&prefix_a));

        let mut offer_index = BTreeMap::new();
        offer_index.insert(key_a1.clone(), "a1");
        offer_index.insert(key_a2.clone(), "a2");
        offer_index.insert(key_b1, "b1");
        let mut end_a = [0xffu8; 49];
        end_a[..17].copy_from_slice(&prefix_a);
        let hits_a: Vec<&str> = offer_index
            .range::<[u8], _>((
                Bound::Included(prefix_a.as_slice()),
                Bound::Included(end_a.as_slice()),
            ))
            .map(|(_, &v)| v)
            .collect();
        assert_eq!(hits_a, vec!["a1", "a2"]);

        let link_a = id32(0xAA);
        let link_b = id32(0xAB);
        let inv_key_a1 = link_prefixed_invite_key(&link_a, &place_a);
        let inv_key_a2 = link_prefixed_invite_key(&link_a, &place_b);
        let inv_key_b1 = link_prefixed_invite_key(&link_b, &place_a);
        assert_eq!(inv_key_a1.len(), 49);
        assert_eq!(&inv_key_a1[..32], &link_a);
        assert_eq!(inv_key_a1[32], b'/');
        assert_eq!(&inv_key_a1[33..], &place_a);

        let inv_prefix_a = link_invite_prefix(&link_a);
        assert_eq!(inv_prefix_a.len(), 33);
        assert!(inv_key_a1.starts_with(&inv_prefix_a));
        assert!(inv_key_a2.starts_with(&inv_prefix_a));
        assert!(!inv_key_b1.starts_with(&inv_prefix_a));

        let mut invite_index = BTreeMap::new();
        invite_index.insert(inv_key_a1, "la1");
        invite_index.insert(inv_key_a2, "la2");
        invite_index.insert(inv_key_b1, "lb1");
        let mut inv_end_a = [0xffu8; 49];
        inv_end_a[..33].copy_from_slice(&inv_prefix_a);
        let inv_hits_a: Vec<&str> = invite_index
            .range::<[u8], _>((
                Bound::Included(inv_prefix_a.as_slice()),
                Bound::Included(inv_end_a.as_slice()),
            ))
            .map(|(_, &v)| v)
            .collect();
        assert_eq!(inv_hits_a, vec!["la1", "la2"]);
    }

    fn arb_version() -> impl Strategy<Value = CausalVersion> {
        (0u64..3, 0u64..5, 0u8..4).prop_map(|(generation, lamport, dev)| CausalVersion {
            generation,
            lamport,
            device: [dev; 32],
        })
    }

    fn arb_set32() -> impl Strategy<Value = BTreeSet<[u8; 32]>> {
        proptest::collection::btree_set((0u8..6).prop_map(|b| [b; 32]), 0..4)
    }

    fn arb_offer() -> impl Strategy<Value = ReplicatedOffer> {
        (
            prop_oneof![Just(OfferState::Open), Just(OfferState::Withdrawn)],
            arb_set32(),
            arb_set32(),
            arb_version(),
            0u64..8,
            0u64..200_000,
        )
            .prop_map(
                |(state, shows, lineage_projects, version, first_opened_lamport, changed_at_ms)| {
                    ReplicatedOffer {
                        offer_id: [7; 32],
                        place_hash: [3; 16],
                        state,
                        shows,
                        lineage_projects,
                        version,
                        first_opened_lamport,
                        changed_at_ms,
                    }
                },
            )
    }

    fn arb_invite() -> impl Strategy<Value = ReplicatedInvite> {
        (
            prop_oneof![Just(InviteState::Open), Just(InviteState::Revoked)],
            arb_set32(),
            arb_version(),
            0u64..200_000,
        )
            .prop_map(|(state, lineage_projects, version, changed_at_ms)| {
                ReplicatedInvite {
                    link_hash: [8; 32],
                    place_hash: [3; 16],
                    state,
                    lineage_projects,
                    version,
                    changed_at_ms,
                }
            })
    }

    fn arb_link() -> impl Strategy<Value = ReplicatedLink> {
        (
            prop_oneof![
                Just(LinkStateSeen::Proposed),
                Just(LinkStateSeen::ConfirmedHere),
                Just(LinkStateSeen::Removed),
            ],
            arb_set32(),
            arb_version(),
            0u64..200_000,
        )
            .prop_map(
                |(state, lineage_persons, version, changed_at_ms)| ReplicatedLink {
                    here_person: [1; 32],
                    other_vault: [2; 32],
                    there_person: [3; 32],
                    state,
                    lineage_persons,
                    version,
                    changed_at_ms,
                },
            )
    }

    proptest! {
        #[test]
        fn merge_offer_forms_a_join_semilattice(
            a in arb_offer(),
            b in arb_offer(),
            c in arb_offer(),
        ) {
            let ab = merge_offer(&a, &b);
            let ba = merge_offer(&b, &a);
            prop_assert_eq!(&ab, &ba);
            prop_assert_eq!(merge_offer(&ab, &c), merge_offer(&a, &merge_offer(&b, &c)));
            let aa = merge_offer(&a, &a);
            prop_assert_eq!(merge_offer(&aa, &aa), aa);
            if ab.state == OfferState::Withdrawn {
                prop_assert!(ab.shows.is_empty());
            } else {
                prop_assert!(ab.shows.is_subset(&ab.lineage_projects));
            }
            prop_assert!(a.lineage_projects.is_subset(&ab.lineage_projects));
            prop_assert!(b.lineage_projects.is_subset(&ab.lineage_projects));
        }

        #[test]
        fn merge_invite_forms_a_join_semilattice(
            a in arb_invite(),
            b in arb_invite(),
            c in arb_invite(),
        ) {
            let ab = merge_invite(&a, &b);
            prop_assert_eq!(&ab, &merge_invite(&b, &a));
            prop_assert_eq!(merge_invite(&ab, &c), merge_invite(&a, &merge_invite(&b, &c)));
            prop_assert_eq!(merge_invite(&a, &a), a);
        }

        #[test]
        fn merge_link_forms_a_join_semilattice(
            a in arb_link(),
            b in arb_link(),
            c in arb_link(),
        ) {
            let ab = merge_link(&a, &b);
            prop_assert_eq!(&ab, &merge_link(&b, &a));
            prop_assert_eq!(merge_link(&ab, &c), merge_link(&a, &merge_link(&b, &c)));
            prop_assert_eq!(merge_link(&a, &a), a);
        }
    }
}
