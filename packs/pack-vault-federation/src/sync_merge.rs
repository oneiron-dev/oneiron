//! A later generation can reopen a tombstone. Within a generation, withdrawal,
//! revocation and removal outrank every clock. Merge preserves lineage on both
//! sides so an erase still reaches every replica, even after withdrawal.

use crate::forms::{InviteState, LinkStateSeen, OfferState};
use crate::pact_terms::OPEN_OFFERS_MAX;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Causal version ordering replicas by `(generation, lamport, device)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CausalVersion {
    pub generation: u64,
    pub lamport: u64,
    pub device: [u8; 32],
}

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplicatedInvite {
    pub link_hash: [u8; 32],
    pub place_hash: [u8; 16],
    pub state: InviteState,
    pub lineage_projects: BTreeSet<[u8; 32]>,
    pub version: CausalVersion,
    pub changed_at_ms: u64,
}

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

impl CausalVersion {
    fn priority(&self, state_rank: u8, changed_at_ms: u64) -> impl Ord + '_ {
        (
            self.generation,
            state_rank,
            self.lamport,
            &self.device,
            changed_at_ms,
        )
    }
}

/// Commutative, associative and idempotent on normalized offers. The oldest
/// opening survives a merge. Withdrawn offers retain lineage but show nothing.
#[must_use]
pub fn merge_offer(a: &ReplicatedOffer, b: &ReplicatedOffer) -> ReplicatedOffer {
    fn priority(offer: &ReplicatedOffer) -> impl Ord + '_ {
        let rank = match offer.state {
            OfferState::Open => 0,
            OfferState::Withdrawn => 1,
        };
        (
            offer.version.priority(rank, offer.changed_at_ms),
            &offer.offer_id,
            &offer.place_hash,
            (offer.state == OfferState::Open).then_some(&offer.shows),
        )
    }
    let winner = if priority(a) >= priority(b) { a } else { b };
    let mut lineage_projects = &a.lineage_projects | &b.lineage_projects;
    lineage_projects.extend(&a.shows);
    lineage_projects.extend(&b.shows);
    ReplicatedOffer {
        shows: match winner.state {
            OfferState::Open => winner.shows.clone(),
            OfferState::Withdrawn => BTreeSet::new(),
        },
        lineage_projects,
        first_opened_lamport: a.first_opened_lamport.min(b.first_opened_lamport),
        ..*winner
    }
}

/// Revocation dominates open invites of the same generation.
#[must_use]
pub fn merge_invite(a: &ReplicatedInvite, b: &ReplicatedInvite) -> ReplicatedInvite {
    fn priority(invite: &ReplicatedInvite) -> impl Ord + '_ {
        let rank = match invite.state {
            InviteState::Open => 0,
            InviteState::Revoked => 1,
        };
        (
            invite.version.priority(rank, invite.changed_at_ms),
            &invite.link_hash,
            &invite.place_hash,
        )
    }
    let winner = if priority(a) >= priority(b) { a } else { b };
    ReplicatedInvite {
        lineage_projects: &a.lineage_projects | &b.lineage_projects,
        ..*winner
    }
}

/// Within one generation, removal dominates confirmation, which dominates proposal.
#[must_use]
pub fn merge_link(a: &ReplicatedLink, b: &ReplicatedLink) -> ReplicatedLink {
    fn priority(link: &ReplicatedLink) -> impl Ord + '_ {
        let rank = match link.state {
            LinkStateSeen::Proposed => 0,
            LinkStateSeen::ConfirmedHere => 1,
            LinkStateSeen::Removed => 2,
        };
        (
            link.version.priority(rank, link.changed_at_ms),
            &link.here_person,
            &link.other_vault,
            &link.there_person,
        )
    }
    let winner = if priority(a) >= priority(b) { a } else { b };
    ReplicatedLink {
        lineage_persons: &a.lineage_persons | &b.lineage_persons,
        ..*winner
    }
}

/// Keep the oldest [`OPEN_OFFERS_MAX`] open, ordered by first opening and
/// offer ID. Return withdrawn IDs in that order. Their lineage stays intact.
pub fn reconcile_open_offers_cap(
    offers_at_place: &mut BTreeMap<[u8; 32], ReplicatedOffer>,
) -> Vec<[u8; 32]> {
    let mut open: Vec<_> = offers_at_place
        .values_mut()
        .filter(|offer| offer.state == OfferState::Open)
        .collect();
    if open.len() <= OPEN_OFFERS_MAX {
        return Vec::new();
    }
    // Stable ordering preserves map-key order even for duplicate offer IDs.
    open.sort_by_key(|offer| (offer.first_opened_lamport, offer.offer_id));
    open.into_iter()
        .skip(OPEN_OFFERS_MAX)
        .map(|offer| {
            offer.state = OfferState::Withdrawn;
            offer.shows.clear();
            offer.offer_id
        })
        .collect()
}

/// Builds a 49-byte place-prefixed offer key `[place_hash_16 || b'/' || offer_id_32]`.
#[must_use]
pub fn place_prefixed_offer_key(place_hash: &[u8; 16], offer_id: &[u8; 32]) -> Vec<u8> {
    [place_offer_prefix(place_hash).as_slice(), offer_id].concat()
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
    [link_invite_prefix(link_hash).as_slice(), place_hash].concat()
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

    fn version(generation: u64, lamport: u64, device: u8) -> CausalVersion {
        CausalVersion {
            generation,
            lamport,
            device: [device; 32],
        }
    }
    fn ids(tags: &[u8]) -> BTreeSet<[u8; 32]> {
        tags.iter().map(|&tag| [tag; 32]).collect()
    }

    fn join<T: Eq + std::fmt::Debug + Serialize + serde::de::DeserializeOwned>(
        merge: fn(&T, &T) -> T,
        a: &T,
        b: &T,
        c: &T,
    ) -> T {
        let ab = merge(a, b);
        assert_eq!(ab, merge(b, a));
        assert_eq!(merge(&ab, c), merge(a, &merge(b, c)));
        assert_eq!(merge(&ab, &ab), ab);
        let bytes = postcard::to_allocvec(&ab).unwrap();
        assert_eq!(postcard::from_bytes::<T>(&bytes).unwrap(), ab);
        ab
    }

    fn offer(
        version: CausalVersion,
        changed_at_ms: u64,
        first_opened_lamport: u64,
        projects: &[u8],
    ) -> ReplicatedOffer {
        ReplicatedOffer {
            offer_id: [7; 32],
            place_hash: [3; 16],
            state: OfferState::Open,
            shows: ids(projects),
            lineage_projects: ids(projects),
            version,
            changed_at_ms,
            first_opened_lamport,
        }
    }

    #[test]
    fn sync_merge_tombstones_dominate_clock_skew_and_preserve_lineage() {
        let mut open = offer(version(1, 50, 9), 160000, 12, &[1, 2]);
        open.lineage_projects.insert([3; 32]);
        let mut closed = offer(version(1, 5, 1), 100000, 7, &[]);
        closed.state = OfferState::Withdrawn;
        closed.lineage_projects = ids(&[4]);
        let other = offer(version(1, 20, 4), 150000, 9, &[5]);
        let later = offer(version(2, 1, 1), 50000, 99, &[6]);
        let mut stale = offer(version(3, 1, 1), 10000, 200, &[7]);
        stale.state = OfferState::Withdrawn;
        stale.lineage_projects = ids(&[8]);

        assert_eq!(merge_offer(&open, &open), open);
        let first = join(merge_offer, &open, &closed, &other);
        let reopened = join(merge_offer, &first, &later, &stale);
        for (actual, winner, oldest, lineage) in [
            (&first, &closed, 7, ids(&[1, 2, 3, 4])),
            (
                &merge_offer(&first, &other),
                &closed,
                7,
                ids(&[1, 2, 3, 4, 5]),
            ),
            (
                &join(merge_offer, &open, &other, &later),
                &open,
                9,
                ids(&[1, 2, 3, 5]),
            ),
            (&reopened, &later, 7, ids(&[1, 2, 3, 4, 6])),
            (
                &join(merge_offer, &reopened, &stale, &open),
                &stale,
                7,
                ids(&[1, 2, 3, 4, 6, 7, 8]),
            ),
        ] {
            assert_eq!(actual.state, winner.state);
            assert_eq!(actual.version, winner.version);
            assert_eq!(actual.first_opened_lamport, oldest);
            assert_eq!(actual.lineage_projects, lineage);
            if winner.state == OfferState::Open {
                assert_eq!(actual.shows, winner.shows);
            } else {
                assert!(actual.shows.is_empty());
            }
        }

        let invite = |state, version, changed_at_ms, project| ReplicatedInvite {
            link_hash: [8; 32],
            place_hash: [3; 16],
            state,
            version,
            changed_at_ms,
            lineage_projects: ids(&[project]),
        };
        let open = invite(InviteState::Open, version(1, 30, 8), 260000, 1);
        let revoked = invite(InviteState::Revoked, version(1, 3, 1), 200000, 2);
        let later = invite(InviteState::Open, version(2, 1, 1), 10000, 3);
        let both = join(merge_invite, &open, &revoked, &later);
        assert_eq!(
            both,
            ReplicatedInvite {
                lineage_projects: ids(&[1, 2]),
                ..revoked
            }
        );
        assert_eq!(
            join(merge_invite, &both, &later, &open),
            ReplicatedInvite {
                lineage_projects: ids(&[1, 2, 3]),
                ..later
            }
        );

        let link = |state, version, changed_at_ms, person| ReplicatedLink {
            here_person: [1; 32],
            other_vault: [2; 32],
            there_person: [3; 32],
            state,
            version,
            changed_at_ms,
            lineage_persons: ids(&[person]),
        };
        use LinkStateSeen::{ConfirmedHere, Proposed, Removed};
        let mut value = link(Proposed, version(1, 80, 9), 360000, 1);
        let confirmed = link(ConfirmedHere, version(1, 40, 5), 330000, 2);
        let removed = link(Removed, version(1, 10, 1), 300000, 3);
        let next = link(Proposed, version(2, 1, 1), 1000, 4);
        for (winner, third, lineage_persons) in [
            (&confirmed, &removed, ids(&[1, 2])),
            (&removed, &next, ids(&[1, 2, 3])),
            (&next, &confirmed, ids(&[1, 2, 3, 4])),
        ] {
            value = join(merge_link, &value, winner, third);
            assert_eq!(
                value,
                ReplicatedLink {
                    lineage_persons,
                    ..*winner
                }
            );
        }
    }

    #[test]
    fn reconcile_open_offers_cap_converges_deterministically_at_64() {
        let partition = |device: u8| {
            (0u8..40)
                .map(|i| {
                    let (label, ordinal, project, first, clock, extra) = match device {
                        1 => (0x10, i, 100 + i, i / 2, 1000, 0xfe),
                        _ => (0x20, 39 - i, 150 + i, i / 2 + 10, 5000, 0xff),
                    };
                    let n = u64::from(i);
                    let mut o = offer(
                        version(1, n + 1, device),
                        clock + n,
                        first.into(),
                        &[project],
                    );
                    o.offer_id[0] = label;
                    o.offer_id[31] = ordinal;
                    o.lineage_projects.insert([extra; 32]);
                    o
                })
                .collect::<Vec<_>>()
        };
        let (a, b) = (partition(1), partition(2));
        let mut closed = offer(version(1, 1, 3), 500, 0, &[]);
        closed.state = OfferState::Withdrawn;
        closed.lineage_projects = ids(&[0xee]);
        let expected: Vec<_> = (24..40)
            .step_by(2)
            .flat_map(|i| [b[i + 1].offer_id, b[i].offer_id])
            .collect();
        let reconcile = |left: &[ReplicatedOffer], right: &[ReplicatedOffer]| {
            let mut map: BTreeMap<_, _> = left
                .iter()
                .chain(right)
                .chain([&closed])
                .map(|o| (o.offer_id, o.clone()))
                .collect();
            assert_eq!(reconcile_open_offers_cap(&mut map), expected);
            assert!(reconcile_open_offers_cap(&mut map).is_empty());
            assert_eq!(map.len(), 81);
            let open = map.values().filter(|o| o.state == OfferState::Open).count();
            assert_eq!(open, OPEN_OFFERS_MAX);
            assert_eq!(map[&closed.offer_id], closed);
            for kept in a.iter().chain(&b[..24]) {
                assert_eq!(&map[&kept.offer_id], kept);
            }
            for lost in &b[24..] {
                let after = &map[&lost.offer_id];
                assert_eq!(after.state, OfferState::Withdrawn);
                assert!(after.shows.is_empty());
                assert_eq!(after.lineage_projects, lost.lineage_projects);
            }
            map
        };
        assert_eq!(reconcile(&a, &b), reconcile(&b, &a));
    }

    #[test]
    fn offer_and_invite_ranges_isolate_their_prefix() {
        let check =
            |prefix: &[u8], first: &[u8], last: &[u8], a: Vec<u8>, b: Vec<u8>, foreign: Vec<u8>| {
                assert_eq!(prefix, [first, b"/"].concat());
                assert_eq!(a, [prefix, last].concat());
                assert!(b.starts_with(prefix) && !foreign.starts_with(prefix));
                let index = BTreeMap::from([(a, 1), (b, 2), (foreign, 3)]);
                let mut end = prefix.to_vec();
                end.resize(49, 0xff);
                let hits: Vec<_> = index
                    .range(prefix.to_vec()..=end)
                    .map(|(_, v)| *v)
                    .collect();
                assert_eq!(hits, [1, 2]);
            };
        let [p, q] = [[1; 16], [2; 16]];
        let [x, y] = [[1; 32], [2; 32]];
        let key = place_prefixed_offer_key;
        check(
            &place_offer_prefix(&p),
            &p,
            &x,
            key(&p, &x),
            key(&p, &y),
            key(&q, &x),
        );
        let key = link_prefixed_invite_key;
        check(
            &link_invite_prefix(&x),
            &x,
            &p,
            key(&x, &p),
            key(&x, &q),
            key(&y, &p),
        );
    }

    fn arb_version() -> impl Strategy<Value = CausalVersion> {
        (0u64..3, 0u64..5, 0u8..4).prop_map(|(g, l, d)| version(g, l, d))
    }

    fn arb_set32() -> impl Strategy<Value = BTreeSet<[u8; 32]>> {
        proptest::collection::btree_set((0u8..6).prop_map(|b| [b; 32]), 0..4)
    }

    fn arb_offer() -> impl Strategy<Value = ReplicatedOffer> {
        (
            any::<bool>(),
            arb_set32(),
            arb_set32(),
            arb_version(),
            0u64..8,
            0u64..200000,
        )
            .prop_map(
                |(open, shows, lineage_projects, v, first, at)| ReplicatedOffer {
                    state: if open {
                        OfferState::Open
                    } else {
                        OfferState::Withdrawn
                    },
                    shows,
                    lineage_projects,
                    ..offer(v, at, first, &[])
                },
            )
    }

    fn arb_invite() -> impl Strategy<Value = ReplicatedInvite> {
        (any::<bool>(), arb_set32(), arb_version(), 0u64..200000).prop_map(
            |(open, lineage_projects, version, changed_at_ms)| ReplicatedInvite {
                link_hash: [8; 32],
                place_hash: [3; 16],
                state: if open {
                    InviteState::Open
                } else {
                    InviteState::Revoked
                },
                lineage_projects,
                version,
                changed_at_ms,
            },
        )
    }

    fn arb_link() -> impl Strategy<Value = ReplicatedLink> {
        let state = prop::sample::select(vec![
            LinkStateSeen::Proposed,
            LinkStateSeen::ConfirmedHere,
            LinkStateSeen::Removed,
        ]);
        (state, arb_set32(), arb_version(), 0u64..200000).prop_map(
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
        fn merge_offer_forms_a_join_semilattice(a in arb_offer(), b in arb_offer(), c in arb_offer()) {
            let ab = join(merge_offer, &a, &b, &c);
            let aa = merge_offer(&a, &a);
            prop_assert_eq!(merge_offer(&aa, &aa), aa);
            prop_assert_eq!(
                ab.first_opened_lamport,
                a.first_opened_lamport.min(b.first_opened_lamport)
            );
            if ab.state == OfferState::Withdrawn {
                prop_assert!(ab.shows.is_empty());
            }
            prop_assert!(ab.shows.is_subset(&ab.lineage_projects));
            let lineage = &(&a.lineage_projects | &b.lineage_projects) | &(&a.shows | &b.shows);
            prop_assert_eq!(ab.lineage_projects, lineage);
        }

        #[test]
        fn merge_invite_forms_a_join_semilattice(a in arb_invite(), b in arb_invite(), c in arb_invite()) {
            let both = join(merge_invite, &a, &b, &c);
            prop_assert_eq!(
                both.lineage_projects,
                &a.lineage_projects | &b.lineage_projects
            );
            prop_assert_eq!(merge_invite(&a, &a), a);
        }

        #[test]
        fn merge_link_forms_a_join_semilattice(a in arb_link(), b in arb_link(), c in arb_link()) {
            let both = join(merge_link, &a, &b, &c);
            prop_assert_eq!(
                both.lineage_persons,
                &a.lineage_persons | &b.lineage_persons
            );
            prop_assert_eq!(merge_link(&a, &a), a);
        }
    }
}
