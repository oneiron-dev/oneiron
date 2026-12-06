// PORTED FROM crates/oneiron/src/memory/claim_cluster.rs @ fc850abbb26
//! The cohort tool: which claims plausibly speak of the same thing. A PROPOSAL only: it returns groups and
//! their cohesion, never a verdict, a merge or a close. Likeness alone closes no claim.
//!
//! Two stages, as the old file had them:
//! 1. Exact partition by `(subject, predicate root, place)`: a differing world, facet, relationship or project
//!    is another group even when the embeddings are equal. (The old key held world and facet; the place
//!    adds relationship and project, so no cohort joins two of them: the brief's gate, sentence 6.)
//! 2. Complete-link grouping inside a partition: claims in ascending id order; a claim joins the FIRST open
//!    cohort whose members are ALL at least `floor` alike to it (single-link would chain two unlike claims
//!    through a third).
//!
//! The result does not depend on the order of the input: ids must be unique (a tie would keep the caller's
//! order), then the claims are sorted by id. A cohort's id is the core's fingerprint of its partition and its
//! ascending members, so it is the same on every machine.

use core_pack_api::base::{Id, Purpose};
use core_pack_api::rows::memory::{ClaimId, EntityId};
use core_pack_api::rows::scope::{Axis, Place};
use std::collections::{BTreeMap, BTreeSet};

/// The floor of likeness for two claims to share a cohort, as the old pinned value (the Setting
/// `consolidate.cohort.floor`, 820 thousandths, carries it).
pub const COHESION_FLOOR_DEFAULT: f32 = 0.82;
/// Ceiling of claims in one call: complete-link compares a claim with every member of the cohorts it tries,
/// so the work grows with the square of a partition's size. Keeps the process alive; no policy.
pub const CLAIMS_AT_MOST: usize = 2_048;
/// Ceiling of the dimensions of one embedding.
pub const DIMENSIONS_AT_MOST: usize = 8_192;
/// The purpose a cohort's id is made under.
pub const COHORT_PURPOSE: Purpose = Purpose::new("consolidate.cohort");
/// A cohort of one is wholly like itself; also the start of the running minimum.
const SINGLETON_COHESION: f32 = 1.0;

/// The exact bucket: two claims share a cohort only when every field matches.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CohortPartition {
    pub subject: EntityId,
    /// The predicate without its last segment: `person.name.given` and `person.name.family` share `person.name`.
    pub predicate_root: String,
    /// World, facet, relationship and project, compared whole.
    pub place: Place,
}

/// One decoded claim and its embedding. The caller decodes and resolves the facet; nothing here reads a row.
#[derive(Clone, Debug, PartialEq)]
pub struct CohortClaim {
    pub claim: ClaimId,
    pub subject: EntityId,
    pub predicate: String,
    pub place: Place,
    pub embedding: Vec<f32>,
}

/// One proposed cohort: members and cohesion, no operation.
#[derive(Clone, Debug, PartialEq)]
pub struct Cohort {
    pub id: Id,
    pub partition: CohortPartition,
    /// Ascending by id.
    pub members: Vec<ClaimId>,
    /// The least likeness of any two members; 1.0 for one member.
    pub cohesion: f32,
}

/// Why the input was refused whole, before any grouping (no partial answer).
#[derive(Clone, Debug, PartialEq)]
pub enum CohortRefusal {
    /// The floor is outside `[-1, 1]` or is not a number.
    FloorOutsideRange,
    EmptyEmbedding,
    DimensionMismatch { expected: usize, got: usize },
    NonFiniteComponent { claim: ClaimId, index: usize },
    /// Two claims share an id: the answer would hang on the caller's order.
    DuplicateClaim(ClaimId),
    TooManyClaims { at_most: usize },
    TooManyDimensions { at_most: usize },
}

/// The predicate's root: everything before its last dot; a predicate with no inner dot is its own root.
pub fn predicate_root(predicate: &str) -> &str {
    match predicate.rfind('.') {
        Some(index) if index > 0 => &predicate[..index],
        _ => predicate,
    }
}

/// Groups `claims` into cohorts, every claim in exactly one; the cohorts ordered by partition, then as made.
pub fn group_claims_into_cohorts(claims: &[CohortClaim], floor: f32) -> Result<Vec<Cohort>, CohortRefusal> {
    check_input(claims, floor)?;
    let mut ordered: Vec<(&CohortClaim, f32)> = claims.iter().map(|c| (c, norm(&c.embedding))).collect();
    ordered.sort_by_key(|(c, _)| c.claim);
    let mut partitions: BTreeMap<CohortPartition, Vec<(&CohortClaim, f32)>> = BTreeMap::new();
    for entry in ordered {
        partitions.entry(partition_of(entry.0)).or_default().push(entry);
    }
    let mut cohorts = Vec::new();
    for (partition, members) in partitions {
        let mut open: Vec<(Vec<(&CohortClaim, f32)>, f32)> = Vec::new();
        'claim: for entry in members {
            for (cohort, cohesion) in &mut open {
                let worst = cohort.iter().fold(SINGLETON_COHESION, |least, member| least.min(cosine(entry, *member)));
                if worst >= floor {
                    cohort.push(entry);
                    *cohesion = cohesion.min(worst);
                    continue 'claim;
                }
            }
            open.push((vec![entry], SINGLETON_COHESION));
        }
        for (cohort, cohesion) in open {
            let members: Vec<ClaimId> = cohort.iter().map(|(c, _)| c.claim).collect();
            cohorts.push(Cohort { id: cohort_id(&partition, &members), partition: partition.clone(), members, cohesion });
        }
    }
    Ok(cohorts)
}

fn check_input(claims: &[CohortClaim], floor: f32) -> Result<(), CohortRefusal> {
    if !(-1.0..=1.0).contains(&floor) {
        return Err(CohortRefusal::FloorOutsideRange);
    }
    if claims.len() > CLAIMS_AT_MOST {
        return Err(CohortRefusal::TooManyClaims { at_most: CLAIMS_AT_MOST });
    }
    let Some(first) = claims.first() else { return Ok(()) };
    let dimensions = first.embedding.len();
    if dimensions == 0 {
        return Err(CohortRefusal::EmptyEmbedding);
    }
    if dimensions > DIMENSIONS_AT_MOST {
        return Err(CohortRefusal::TooManyDimensions { at_most: DIMENSIONS_AT_MOST });
    }
    // Unique ids are the precondition of an answer that does not hang on the input's order.
    let mut seen = BTreeSet::new();
    for claim in claims {
        if claim.embedding.len() != dimensions {
            return Err(CohortRefusal::DimensionMismatch { expected: dimensions, got: claim.embedding.len() });
        }
        if let Some(index) = claim.embedding.iter().position(|v| !v.is_finite()) {
            return Err(CohortRefusal::NonFiniteComponent { claim: claim.claim, index });
        }
        if !seen.insert(claim.claim) {
            return Err(CohortRefusal::DuplicateClaim(claim.claim));
        }
    }
    Ok(())
}

fn norm(v: &[f32]) -> f32 {
    v.iter().map(|x| x * x).sum::<f32>()
}

/// The cosine of two checked embeddings, with each squared norm made once; 0 where a norm is 0, clamped to
/// `[-1, 1]`, as the old distance rule.
fn cosine(a: (&CohortClaim, f32), b: (&CohortClaim, f32)) -> f32 {
    let dot: f32 = a.0.embedding.iter().zip(&b.0.embedding).map(|(x, y)| x * y).sum();
    if !dot.is_finite() || !a.1.is_finite() || !b.1.is_finite() || a.1 <= 0.0 || b.1 <= 0.0 {
        return 0.0;
    }
    (dot / (a.1.sqrt() * b.1.sqrt())).clamp(-1.0, 1.0)
}

fn partition_of(claim: &CohortClaim) -> CohortPartition {
    CohortPartition {
        subject: claim.subject,
        predicate_root: predicate_root(&claim.predicate).to_owned(),
        place: claim.place,
    }
}

/// The parts a fingerprint takes of a subject, a predicate root and a place: a whole axis is an empty part, a
/// narrowed one its 33 stored bytes; the core frames every part's length, so the two never meet.
pub fn key_parts(subject: EntityId, predicate_root: &str, place: &Place) -> Vec<Vec<u8>> {
    let axis = |a: Axis| match a {
        Axis::Whole => Vec::new(),
        Axis::One(id) => id.to_stored().to_vec(),
    };
    let Place { world, facet, relationship, project } = *place;
    let (subject, world) = (subject.0.to_stored().to_vec(), world.to_stored().to_vec());
    vec![subject, predicate_root.as_bytes().to_vec(), world, axis(facet), axis(relationship), axis(project)]
}

/// The fingerprint of the partition and the ascending members.
fn cohort_id(partition: &CohortPartition, members: &[ClaimId]) -> Id {
    let key = key_parts(partition.subject, &partition.predicate_root, &partition.place);
    let member_bytes: Vec<[u8; 33]> = members.iter().map(|m| m.0.to_stored()).collect();
    let parts: Vec<&[u8]> = key.iter().map(Vec::as_slice).chain(member_bytes.iter().map(|m| m.as_slice())).collect();
    Id::of(COHORT_PURPOSE, &parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn axis(radians: f32) -> Vec<f32> {
        vec![radians.cos(), radians.sin(), 0.0, 0.0]
    }
    fn place(project: Axis) -> Place {
        Place { world: Id::of(COHORT_PURPOSE, &[b"world"]), facet: Axis::Whole, relationship: Axis::Whole, project }
    }
    fn claim(seed: u8, predicate: &str, embedding: Vec<f32>) -> CohortClaim {
        CohortClaim {
            claim: ClaimId::of(&[&[seed]]),
            subject: EntityId::of(&[b"subject"]),
            predicate: predicate.to_owned(),
            place: place(Axis::Whole),
            embedding,
        }
    }

    /// The old regression pin: two claims share an id, A1 and A2 unlike each other, B like both. With the
    /// tie kept in caller order B joined whichever came first; every order must now be refused alike.
    #[test]
    fn a_duplicate_claim_id_is_refused_in_every_order() {
        const SPLIT: f32 = 0.899_502; // acos(0.622)
        const BETWEEN: f32 = 0.301_137; // acos(0.955)
        let a1 = claim(1, "person.name", axis(0.0));
        let a2 = claim(1, "person.name", axis(SPLIT));
        let b = claim(3, "person.name", axis(BETWEEN));
        let cos = |x: &CohortClaim, y: &CohortClaim| cosine((x, norm(&x.embedding)), (y, norm(&y.embedding)));
        assert!(cos(&a1, &b) >= COHESION_FLOOR_DEFAULT && cos(&a2, &b) >= COHESION_FLOOR_DEFAULT);
        assert!(cos(&a1, &a2) < COHESION_FLOOR_DEFAULT);
        for order in [vec![a1.clone(), a2.clone(), b.clone()], vec![a2, a1, b]] {
            assert!(matches!(group_claims_into_cohorts(&order, COHESION_FLOOR_DEFAULT), Err(CohortRefusal::DuplicateClaim(_))));
        }
    }

    /// Complete link, not single link: A and C are unlike, B is like both; B joins A's cohort (first by id)
    /// and C, unlike A, opens its own.
    #[test]
    fn a_bridge_claim_does_not_chain_two_unlike_claims() {
        let (a, b, c) = (claim(1, "person.name", axis(0.0)), claim(2, "person.name", axis(0.5)), claim(3, "person.name", axis(1.0)));
        let cohorts = group_claims_into_cohorts(&[c.clone(), b.clone(), a.clone()], COHESION_FLOOR_DEFAULT).unwrap();
        assert_eq!(cohorts.len(), 2);
        let with_a = cohorts.iter().find(|k| k.members.contains(&a.claim)).unwrap();
        assert!(!with_a.members.contains(&c.claim));
        assert!(cohorts.iter().all(|k| k.cohesion >= COHESION_FLOOR_DEFAULT));
    }

    /// The exact partition: equal embeddings in another project or under another predicate root never meet;
    /// two leaves of one root do.
    #[test]
    fn a_differing_project_or_root_is_another_partition() {
        let mut other_project = claim(2, "person.name.given", axis(0.0));
        other_project.place = place(Axis::One(Id::of(COHORT_PURPOSE, &[b"project"])));
        let set = [claim(1, "person.name.given", axis(0.0)), other_project, claim(3, "person.age", axis(0.0)), claim(4, "person.name.family", axis(0.0))];
        let cohorts = group_claims_into_cohorts(&set, COHESION_FLOOR_DEFAULT).unwrap();
        assert_eq!(cohorts.len(), 3);
        let mut leaves_of_one_root = vec![set[0].claim, set[3].claim];
        leaves_of_one_root.sort();
        assert!(cohorts.iter().any(|k| k.members == leaves_of_one_root));
    }

    #[test]
    fn malformed_input_is_refused_whole() {
        assert_eq!(group_claims_into_cohorts(&[], f32::NAN), Err(CohortRefusal::FloorOutsideRange));
        assert_eq!(group_claims_into_cohorts(&[claim(1, "a.b", vec![])], 0.5), Err(CohortRefusal::EmptyEmbedding));
        let mixed = [claim(1, "a.b", vec![1.0, 0.0]), claim(2, "a.b", vec![1.0])];
        assert_eq!(group_claims_into_cohorts(&mixed, 0.5), Err(CohortRefusal::DimensionMismatch { expected: 2, got: 1 }));
        let bad = claim(1, "a.b", vec![1.0, f32::INFINITY]);
        assert_eq!(group_claims_into_cohorts(&[bad.clone()], 0.5), Err(CohortRefusal::NonFiniteComponent { claim: bad.claim, index: 1 }));
        let many: Vec<CohortClaim> = (0..=CLAIMS_AT_MOST).map(|i| CohortClaim { claim: ClaimId::of(&[&i.to_le_bytes()]), ..claim(0, "a.b", vec![1.0]) }).collect();
        assert_eq!(group_claims_into_cohorts(&many, 0.5), Err(CohortRefusal::TooManyClaims { at_most: CLAIMS_AT_MOST }));
    }

    #[test]
    fn predicate_root_drops_the_leaf_only() {
        assert_eq!(predicate_root("core.conflict.open"), "core.conflict");
        assert_eq!(predicate_root("profile"), "profile");
        assert_eq!(predicate_root(".hidden"), ".hidden");
    }

    proptest! {
        /// The promise of the tool: the same claims in any order give the same cohorts, ids and cohesion.
        #[test]
        fn the_cohorts_do_not_depend_on_the_input_order(angles in prop::collection::vec(0.0f32..3.0, 1..24), roots in prop::collection::vec(0u8..3, 24), rotate in 0usize..24) {
            let set: Vec<CohortClaim> = angles.iter().enumerate().map(|(i, a)| claim(i as u8, ["a.x", "a.y.z", "b.x"][roots[i] as usize], axis(*a))).collect();
            let mut turned = set.clone();
            turned.rotate_left(rotate % set.len());
            turned.reverse();
            prop_assert_eq!(group_claims_into_cohorts(&set, COHESION_FLOOR_DEFAULT).unwrap(), group_claims_into_cohorts(&turned, COHESION_FLOOR_DEFAULT).unwrap());
        }
    }
}
