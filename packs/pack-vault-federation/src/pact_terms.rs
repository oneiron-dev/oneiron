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
use core_pack_api::decls::grant::{GuestPower, PactShare, PactState, PactTerms};
use core_pack_api::rows::scope::{Axis, Place};
use std::collections::{BTreeMap, BTreeSet};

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

/// Indexed view of one side's signed ceiling, keyed by [`Place`] so each share lookup checks
/// only its at-most-8 ancestors in the 4-axis `(world, facet, relationship, project)` lattice
/// (`O(M log M)` build and `O(N log M)` check instead of `O(N * M)`).
#[derive(Debug, Clone, Default)]
#[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
pub struct CeilingIndex {
    by_place: BTreeMap<Place, Vec<BTreeSet<GuestPower>>>,
}

impl CeilingIndex {
    /// Builds an index over `ceiling`, retaining maximal power sets per [`Place`] without unioning
    /// incomparable power sets so coverage matches [`covered`] identically.
    #[must_use]
    #[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
    pub fn from_shares(ceiling: &BTreeSet<PactShare>) -> Self {
        let mut by_place: BTreeMap<Place, Vec<BTreeSet<GuestPower>>> = BTreeMap::new();
        for share in ceiling {
            let entry = by_place.entry(share.place).or_default();
            if entry.iter().any(|existing| share.powers.is_subset(existing)) {
                continue;
            }
            entry.retain(|existing| !existing.is_subset(&share.powers));
            entry.push(share.powers.clone());
        }
        Self { by_place }
    }

    /// Whether `share` lies inside one share of the indexed ceiling: its place inside that
    /// share's place, and its powers a subset of that single share's powers.
    #[must_use]
    #[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
    pub fn covers(&self, share: &PactShare) -> bool {
        if self.by_place.is_empty() {
            return false;
        }
        let (facets, nf) = axis_ancestors(share.place.facet);
        let (rels, nr) = axis_ancestors(share.place.relationship);
        let (projs, np) = axis_ancestors(share.place.project);
        for &facet in &facets[..nf] {
            for &relationship in &rels[..nr] {
                for &project in &projs[..np] {
                    let ancestor = Place {
                        world: share.place.world,
                        facet,
                        relationship,
                        project,
                    };
                    if self.by_place.get(&ancestor).is_some_and(|power_sets| {
                        power_sets.iter().any(|powers| share.powers.is_subset(powers))
                    }) {
                        return true;
                    }
                }
            }
        }
        false
    }
}

fn axis_ancestors(axis: Axis) -> ([Axis; 2], usize) {
    match axis {
        Axis::Whole => ([Axis::Whole, Axis::Whole], 1),
        Axis::One(id) => ([Axis::One(id), Axis::Whole], 2),
    }
}

/// Whether `share` lies inside one share of `ceiling`: its place inside that share's place, its powers among its
/// powers. The rule by which Grant's fold reads "below the signed ceiling".
#[must_use]
#[allow(dead_code)] // reference oracle for `CeilingIndex::covers`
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
    if requested.opening != ceiling.opening
        || requested.epoch != ceiling.epoch
        || requested.parties != ceiling.parties
    {
        return Err("a narrowing names the pact, the epoch and the parties of the signed terms");
    }
    let within = requested.shows.iter().zip(&ceiling.shows).all(|(side, top)| {
        side.is_empty() || {
            let index = CeilingIndex::from_shares(top);
            side.iter().all(|share| index.covers(share))
        }
    });
    if within { Ok(()) } else { Err("a narrowing stays within the signed terms") }
}

/// Whether `requested` is an outbound-only narrowing of `ceiling` by `parties[local_party_idx]`
/// (FIX 7933): `local_party_idx < 2`, the same pact, epoch and parties, the peer's half
/// (`shows[1 - local_party_idx]`) strictly unchanged, and every share in the local party's half
/// (`shows[local_party_idx]`) covered by [`CeilingIndex::from_shares`].
///
/// # Errors
/// The rule that refuses.
#[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
pub(crate) fn check_narrow_for_party(
    requested: &PactTerms,
    ceiling: &PactTerms,
    local_party_idx: usize,
) -> Result<(), &'static str> {
    if local_party_idx >= 2 {
        return Err("a local party index is 0 or 1");
    }
    if requested.opening != ceiling.opening
        || requested.epoch != ceiling.epoch
        || requested.parties != ceiling.parties
    {
        return Err("a narrowing names the pact, the epoch and the parties of the signed terms");
    }
    let peer_idx = 1 - local_party_idx;
    if requested.shows[peer_idx] != ceiling.shows[peer_idx] {
        return Err("a party may narrow only its own outbound half");
    }
    let local_requested = &requested.shows[local_party_idx];
    if local_requested.is_empty() {
        return Ok(());
    }
    let index = CeilingIndex::from_shares(&ceiling.shows[local_party_idx]);
    if local_requested.iter().all(|share| index.covers(share)) {
        Ok(())
    } else {
        Err("a narrowing stays within the signed terms")
    }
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


#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::decls::grant::PactParty;
    use std::time::Instant;

    const TEST: Purpose = Purpose::new("fed.pact_terms.test");

    fn test_id(label: &str) -> Id {
        Id::of(TEST, &[label.as_bytes()])
    }

    fn party(name: &str) -> PactParty {
        PactParty {
            vault: test_id(name),
            key: Vec::new(),
        }
    }

    #[test]
    fn pact_terms_ceiling_index_handles_max_shares_fast_and_enforces_outbound_only_narrow() {
        // 1. Exhaustive 4-axis lattice equivalence: CeilingIndex::covers vs reference covered,
        //    including incomparable power sets ({Read} + {Propose} must NOT cover {Read, Propose}).
        let w0 = test_id("w0");
        let w1 = test_id("w1");
        let f0 = Axis::One(test_id("f0"));
        let f1 = Axis::One(test_id("f1"));
        let r0 = Axis::One(test_id("r0"));
        let r1 = Axis::One(test_id("r1"));
        let p0 = Axis::One(test_id("p0"));
        let p1 = Axis::One(test_id("p1"));

        let read: BTreeSet<GuestPower> = [GuestPower::Read].into();
        let propose: BTreeSet<GuestPower> = [GuestPower::Propose].into();
        let both: BTreeSet<GuestPower> = [GuestPower::Read, GuestPower::Propose].into();
        let empty: BTreeSet<GuestPower> = BTreeSet::new();

        let split_place = Place {
            world: w0,
            facet: f0,
            relationship: Axis::Whole,
            project: Axis::Whole,
        };
        let ceiling_lattice: BTreeSet<PactShare> = [
            PactShare { place: split_place, powers: read.clone() },
            PactShare { place: split_place, powers: propose.clone() },
            PactShare {
                place: Place { world: w0, facet: f1, relationship: r0, project: Axis::Whole },
                powers: both.clone(),
            },
            PactShare {
                place: Place { world: w0, facet: Axis::Whole, relationship: r1, project: p0 },
                powers: read.clone(),
            },
            PactShare {
                place: Place { world: w1, facet: f0, relationship: r0, project: p1 },
                powers: empty.clone(),
            },
        ]
        .into();

        let index = CeilingIndex::from_shares(&ceiling_lattice);
        // Incomparable powers at split_place cover Read and Propose separately, NOT together.
        assert!(index.covers(&PactShare {
            place: Place { world: w0, facet: f0, relationship: r0, project: p0 },
            powers: read.clone(),
        }));
        assert!(index.covers(&PactShare {
            place: Place { world: w0, facet: f0, relationship: r0, project: p0 },
            powers: propose.clone(),
        }));
        assert!(!index.covers(&PactShare {
            place: Place { world: w0, facet: f0, relationship: r0, project: p0 },
            powers: both.clone(),
        }));

        for world in [w0, w1] {
            for facet in [Axis::Whole, f0, f1] {
                for relationship in [Axis::Whole, r0, r1] {
                    for project in [Axis::Whole, p0, p1] {
                        let place = Place { world, facet, relationship, project };
                        for powers in [&empty, &read, &propose, &both] {
                            let query = PactShare { place, powers: powers.clone() };
                            assert_eq!(
                                index.covers(&query),
                                covered(&query, &ceiling_lattice),
                                "mismatch for {query:?}",
                            );
                        }
                    }
                }
            }
        }

        // 2. SHARES_MAX = 4,096 per side: verify O((N + M) log M) CeilingIndex speed and accuracy.
        let facets: Vec<Axis> = (0..64).map(|i| Axis::One(test_id(&format!("mf-{i}")))).collect();
        let projects: Vec<Axis> = (0..64).map(|i| Axis::One(test_id(&format!("mp-{i}")))).collect();
        let narrow_rel = Axis::One(test_id("narrow-rel"));

        let mut side0_ceiling = BTreeSet::new();
        let mut side1_ceiling = BTreeSet::new();
        let mut side0_narrowed = BTreeSet::new();
        let mut side1_narrowed = BTreeSet::new();
        for (fi, &facet) in facets.iter().enumerate() {
            for (pi, &project) in projects.iter().enumerate() {
                side0_ceiling.insert(PactShare {
                    place: Place { world: w0, facet, relationship: Axis::Whole, project },
                    powers: both.clone(),
                });
                side0_narrowed.insert(PactShare {
                    place: Place {
                        world: w0,
                        facet,
                        relationship: if (fi + pi) % 2 == 0 { narrow_rel } else { Axis::Whole },
                        project,
                    },
                    powers: if pi % 3 == 0 { read.clone() } else { both.clone() },
                });
                side1_ceiling.insert(PactShare {
                    place: Place { world: w1, facet, relationship: Axis::Whole, project },
                    powers: both.clone(),
                });
                side1_narrowed.insert(PactShare {
                    place: Place { world: w1, facet, relationship: narrow_rel, project },
                    powers: propose.clone(),
                });
            }
        }
        assert_eq!(side0_ceiling.len(), SHARES_MAX);
        assert_eq!(side1_ceiling.len(), SHARES_MAX);

        let ceiling = PactTerms::new(
            test_id("opening"),
            1,
            (party("vault-a"), side0_ceiling.clone()),
            (party("vault-b"), side1_ceiling.clone()),
        );
        assert_eq!(check_terms(&ceiling), Ok(()));

        let both_narrowed = PactTerms::new(
            test_id("opening"),
            1,
            (party("vault-a"), side0_narrowed.clone()),
            (party("vault-b"), side1_narrowed.clone()),
        );

        let start = Instant::now();
        assert_eq!(check_narrow(&both_narrowed, &ceiling), Ok(()));
        let elapsed = start.elapsed();
        assert!(
            elapsed.as_secs() < 5,
            "indexed check_narrow at SHARES_MAX={SHARES_MAX} took too long: {elapsed:?}",
        );

        // One share outside ceiling is rejected.
        let outside_share = PactShare {
            place: Place {
                world: w0,
                facet: Axis::One(test_id("outside-facet")),
                relationship: Axis::Whole,
                project: Axis::Whole,
            },
            powers: read.clone(),
        };
        let mut widened_side0 = side0_narrowed.clone();
        widened_side0.insert(outside_share.clone());
        let widened_terms = PactTerms::new(
            test_id("opening"),
            1,
            (party("vault-a"), widened_side0),
            (party("vault-b"), side1_ceiling.clone()),
        );
        assert!(check_narrow(&widened_terms, &ceiling).is_err());

        // 3. Outbound-only narrowing (FIX 7933): check_narrow_for_party.
        let idx_a = ceiling.party_of(&test_id("vault-a")).unwrap();
        let idx_b = 1 - idx_a;

        // Party A narrows ONLY its own outbound half while keeping party B's half unchanged.
        let mut only_a_narrowed = ceiling.clone();
        only_a_narrowed.shows[idx_a] = ceiling.shows[idx_a].iter().take(10).cloned().collect();
        assert_eq!(check_narrow_for_party(&only_a_narrowed, &ceiling, idx_a), Ok(()));
        // Widening back up to the signed ceiling is allowed for own half.
        assert_eq!(check_narrow_for_party(&ceiling, &ceiling, idx_a), Ok(()));
        // Dropping all own shares is allowed when peer half stays untouched.
        let mut empty_a = ceiling.clone();
        empty_a.shows[idx_a] = BTreeSet::new();
        assert_eq!(check_narrow_for_party(&empty_a, &ceiling, idx_a), Ok(()));

        // Party B cannot submit a narrowing that alters party A's half (even though it narrows A).
        assert!(check_narrow_for_party(&only_a_narrowed, &ceiling, idx_b).is_err());
        // Narrowing BOTH halves is rejected for either single party.
        assert!(check_narrow_for_party(&both_narrowed, &ceiling, idx_a).is_err());
        assert!(check_narrow_for_party(&both_narrowed, &ceiling, idx_b).is_err());

        // Party B narrows ONLY its own outbound half.
        let mut only_b_narrowed = ceiling.clone();
        only_b_narrowed.shows[idx_b] = ceiling.shows[idx_b].iter().take(5).cloned().collect();
        assert_eq!(check_narrow_for_party(&only_b_narrowed, &ceiling, idx_b), Ok(()));
        assert!(check_narrow_for_party(&only_b_narrowed, &ceiling, idx_a).is_err());

        // Widening local party's own half past ceiling is rejected.
        let mut widened_local = ceiling.clone();
        widened_local.shows[idx_a].insert(outside_share);
        assert!(check_narrow_for_party(&widened_local, &ceiling, idx_a).is_err());

        // Invalid party index and mismatched opening/epoch/parties are rejected.
        assert!(check_narrow_for_party(&ceiling, &ceiling, 2).is_err());
        assert!(check_narrow_for_party(&ceiling, &ceiling, usize::MAX).is_err());
        let mut wrong_epoch = only_a_narrowed.clone();
        wrong_epoch.epoch = 2;
        assert!(check_narrow_for_party(&wrong_epoch, &ceiling, idx_a).is_err());
        let mut wrong_opening = only_a_narrowed;
        wrong_opening.opening = test_id("other-opening");
        assert!(check_narrow_for_party(&wrong_opening, &ceiling, idx_a).is_err());
    }
}
