// PORTED FROM crates/oneiron/src/dreamer_consolidation/routing.rs @ fc850abbb26
// (with `detect_conflicts` and `corroboration_count` of crates/oneiron/src/dreamer_consolidation/conflict.rs,
// lines 345 to 439 and 570 to 589, and crates/oneiron/src/dreamer_consolidation/judge_context.rs whole)
//! The three lanes of a settlement, over keys the caller made from each candidate:
//! 1. free keyed equality: an exact restatement attaches its evidence to the one it restates;
//! 2. scoped conflicts: the same full identity with values that differ, against siblings and the head;
//! 3. likeness nominations: inside one subject and place, a pair of other keys that are alike enough is a
//!    QUESTION for a verdict, never a merge.
//! And when a lone candidate replaces its head with no verdict: a single-valued predicate, or a head the
//! extractor bound it to, when the head's source is not trusted more than the candidate's evidence.

use crate::trust::{source_meet, source_widens_beyond};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::memory::{ClaimId, EntityId};
use core_pack_api::rows::scope::Place;
use std::collections::{BTreeMap, BTreeSet};

/// Ceiling of candidates in one call. Nomination compares the pairs of one subject and place, so its work
/// grows with the square of a slice's size; keeps the process alive, no policy.
pub const CANDIDATES_AT_MOST: usize = 2_048;
/// Ceiling of the dimensions of one embedding.
pub const DIMENSIONS_AT_MOST: usize = 8_192;

/// The full identity of a question: the FULL predicate, not its root. By construction a conflict is local to
/// a facet, a world, a relationship and a project (the place), and to the extractor's question topic.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ConflictIdentity {
    pub subject: EntityId,
    pub predicate: String,
    pub place: Place,
    /// The canonical question key the extractor gave, if any.
    pub topic: Option<Vec<u8>>,
}

/// The keys of one candidate: its identity, its topic key and its value key (normalized where the
/// predicate's rule says so), as canonical bytes.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CandidateKeys {
    pub identity: ConflictIdentity,
    pub topic_key: Vec<u8>,
    pub value_key: Vec<u8>,
}

/// A stored head the caller admitted as context: its identity and its canonical value bytes. Only a head the
/// consolidation may work on (`consolidatable`) takes part.
#[derive(Clone, Debug, PartialEq)]
pub struct PriorHead {
    pub claim: ClaimId,
    pub identity: ConflictIdentity,
    pub value: Vec<u8>,
    pub consolidatable: bool,
}

/// One set that must be decided: its identity, the candidates (by index) and the heads it meets.
#[derive(Clone, Debug, PartialEq)]
pub struct ConflictSet {
    pub identity: ConflictIdentity,
    pub candidates: Vec<usize>,
    /// The head, when exactly one stands: only a unique head may be replaced.
    pub prior_head: Option<ClaimId>,
    /// Every head of this identity, ascending.
    pub prior_heads: Vec<ClaimId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneRefusal {
    TooManyCandidates { at_most: usize },
    /// The likeness floor is not a finite value in `[0, 1]`.
    FloorOutsideUnit,
    /// An embedding is empty, too long, of another length than its pair, not finite, or all zero.
    EmbeddingInvalid,
}

/// Text under a predicate whose rule normalizes: whitespace runs become one space, all in lower case.
pub fn normalize_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// Lane 1: candidates whose keys and replaced head are equal, grouped; the first index of each group is the
/// one kept, the others attach their evidence to it ([`Restatement::absorb`]). Groups in key order. A head
/// being replaced is part of the key, so a conflicting head is never hidden by equality.
pub fn group_exact_restatements(keys: &[(CandidateKeys, Option<ClaimId>)]) -> Vec<Vec<usize>> {
    let mut groups: BTreeMap<&(CandidateKeys, Option<ClaimId>), Vec<usize>> = BTreeMap::new();
    for (index, key) in keys.iter().enumerate() {
        groups.entry(key).or_default().push(index);
    }
    groups.into_values().collect()
}

/// What a restatement carries to the candidate it attaches to.
#[derive(Clone, Debug, PartialEq)]
pub struct Restatement<Hop> {
    pub evidence: Vec<EntityId>,
    pub provenance: Vec<Hop>,
    pub evidence_meet: Source,
    pub learned_at_ms: u64,
}

impl<Hop: Ord + Clone> Restatement<Hop> {
    /// Evidence joined, sorted, each once; provenance hops appended once each, in order; the trust meet;
    /// the earliest learning.
    pub fn absorb(&mut self, other: Restatement<Hop>) {
        self.evidence.extend(other.evidence);
        self.evidence.sort();
        self.evidence.dedup();
        let mut held: BTreeSet<Hop> = self.provenance.iter().cloned().collect();
        for hop in other.provenance {
            if held.insert(hop.clone()) {
                self.provenance.push(hop);
            }
        }
        self.evidence_meet = source_meet(self.evidence_meet, other.evidence_meet);
        self.learned_at_ms = self.learned_at_ms.min(other.learned_at_ms);
    }
}

/// Lane 2: `CONFLICT(a, b)` when `a` and `b` share the full identity and their canonical values differ; `b`
/// ranges over sibling candidates and the consolidatable heads of that identity. Sets in identity order.
pub fn detect_conflicts(
    candidates: &[(ConflictIdentity, Vec<u8>)],
    priors: &[PriorHead],
) -> Result<Vec<ConflictSet>, LaneRefusal> {
    if candidates.len() > CANDIDATES_AT_MOST {
        return Err(LaneRefusal::TooManyCandidates { at_most: CANDIDATES_AT_MOST });
    }
    let mut heads: BTreeMap<&ConflictIdentity, Vec<&PriorHead>> = BTreeMap::new();
    for prior in priors.iter().filter(|p| p.consolidatable) {
        heads.entry(&prior.identity).or_default().push(prior);
    }
    let mut groups: BTreeMap<&ConflictIdentity, Vec<(usize, &[u8])>> = BTreeMap::new();
    for (index, (identity, value)) in candidates.iter().enumerate() {
        groups.entry(identity).or_default().push((index, value));
    }
    let mut sets = Vec::new();
    for (identity, members) in groups {
        let mut matched = heads.remove(identity).unwrap_or_default();
        matched.sort_by_key(|p| p.claim);
        matched.dedup_by_key(|p| p.claim);
        let values: BTreeSet<&[u8]> = members.iter().map(|m| m.1).chain(matched.iter().map(|p| p.value.as_slice())).collect();
        if values.len() > 1 {
            sets.push(ConflictSet {
                identity: identity.clone(),
                candidates: members.into_iter().map(|m| m.0).collect(),
                prior_head: (matched.len() == 1).then(|| matched[0].claim),
                prior_heads: matched.iter().map(|p| p.claim).collect(),
            });
        }
    }
    Ok(sets)
}

/// Lane 3: inside one subject and place, a pair is nominated when it is a keyed conflict (same identity and
/// topic, other value) or, under other keys, when both have embeddings at least `floor` alike. Nominated pairs
/// join into sets; each set is a question for a verdict, never a merge. Sets in the order of their first
/// joined member; members ascending; the identity is the first member's.
pub fn nominate_for_verdict(
    candidates: &[(CandidateKeys, Option<Vec<f32>>)],
    floor: f64,
) -> Result<Vec<ConflictSet>, LaneRefusal> {
    if !floor.is_finite() || !(0.0..=1.0).contains(&floor) {
        return Err(LaneRefusal::FloorOutsideUnit);
    }
    if candidates.len() > CANDIDATES_AT_MOST {
        return Err(LaneRefusal::TooManyCandidates { at_most: CANDIDATES_AT_MOST });
    }
    let mut slices: BTreeMap<(EntityId, Place), Vec<usize>> = BTreeMap::new();
    for (index, (keys, _)) in candidates.iter().enumerate() {
        slices.entry((keys.identity.subject, keys.identity.place)).or_default().push(index);
    }
    let mut parents: Vec<usize> = (0..candidates.len()).collect();
    let mut nominated = BTreeSet::new();
    for slice in slices.values() {
        for (n, &i) in slice.iter().enumerate() {
            for &j in &slice[n + 1..] {
                let (a, b) = (&candidates[i], &candidates[j]);
                let same_question = a.0.identity == b.0.identity && a.0.topic_key == b.0.topic_key;
                let joined = if same_question {
                    a.0.value_key != b.0.value_key
                } else {
                    match (&a.1, &b.1) {
                        (Some(x), Some(y)) => cosine(x, y)? >= floor,
                        _ => false,
                    }
                };
                if joined {
                    let (root_i, root_j) = (find(&mut parents, i), find(&mut parents, j));
                    parents[root_j] = root_i;
                    nominated.extend([i, j]);
                }
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for index in nominated {
        groups.entry(find(&mut parents, index)).or_default().push(index);
    }
    Ok(groups
        .into_values()
        .map(|members| ConflictSet { identity: candidates[members[0]].0.identity.clone(), candidates: members, prior_head: None, prior_heads: Vec::new() })
        .collect())
}

/// The root of `i`'s set; the path is shortened on the way (the roots, and so the sets, are unchanged).
fn find(parents: &mut [usize], i: usize) -> usize {
    let mut root = i;
    while parents[root] != root {
        root = parents[root];
    }
    let mut at = i;
    while parents[at] != root {
        let next = parents[at];
        parents[at] = root;
        at = next;
    }
    root
}

/// The cosine in double precision; an invalid or all-zero embedding refuses the call.
pub fn cosine(a: &[f32], b: &[f32]) -> Result<f64, LaneRefusal> {
    if a.len() != b.len() || a.is_empty() || a.len() > DIMENSIONS_AT_MOST || a.iter().chain(b).any(|v| !v.is_finite()) {
        return Err(LaneRefusal::EmbeddingInvalid);
    }
    let (mut dot, mut an, mut bn) = (0.0_f64, 0.0_f64, 0.0_f64);
    for (x, y) in a.iter().zip(b) {
        let (x, y) = (f64::from(*x), f64::from(*y));
        dot += x * y;
        an += x * x;
        bn += y * y;
    }
    if an == 0.0 || bn == 0.0 {
        return Err(LaneRefusal::EmbeddingInvalid);
    }
    Ok((dot / (an.sqrt() * bn.sqrt())).clamp(-1.0, 1.0))
}

/// One candidate of a set, as the replacement rules read it.
#[derive(Clone, Debug, PartialEq)]
pub struct SetMember {
    pub claim: ClaimId,
    pub evidence_meet: Source,
    /// The head the extractor bound this candidate to as its correction, if any.
    pub corrects: Option<ClaimId>,
}

/// The head of a set, as the replacement rules read it. A head with no source label counts as stated.
#[derive(Clone, Debug, PartialEq)]
pub struct HeadFacts {
    pub claim: ClaimId,
    pub subject: EntityId,
    pub predicate: String,
    pub source: Option<Source>,
}

fn head_not_more_trusted(head: &HeadFacts, member: &SetMember) -> bool {
    !source_widens_beyond(head.source.unwrap_or(Source::UserStated), member.evidence_meet)
}

/// A lone candidate on a single-valued predicate replaces the head with no verdict when the head is not
/// trusted more than the candidate's evidence. `single_valued` is false when the predicate policy failed
/// closed.
pub fn replaces_single_valued_head(members: &[SetMember], head: Option<&HeadFacts>, single_valued: bool) -> bool {
    matches!((members, head), ([member], Some(head)) if single_valued && head_not_more_trusted(head, member))
}

/// A lone candidate the extractor bound to the head it corrects replaces it with no verdict, when that head
/// is the set's only one, has the set's subject and predicate, and is not trusted more than its evidence.
pub fn replaces_bound_head(set: &ConflictSet, members: &[SetMember], head: Option<&HeadFacts>) -> bool {
    let ([member], Some(head)) = (members, head) else { return false };
    member.corrects == Some(head.claim)
        && set.prior_heads == [head.claim]
        && head.subject == set.identity.subject
        && head.predicate == set.identity.predicate
        && head_not_more_trusted(head, member)
}

/// A head offered as support, as the corroboration count reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PriorSupport {
    /// It may serve as evidence at all (a generated head may be merged with but supports nothing).
    pub admissible: bool,
    pub source: Option<Source>,
    /// The trust taint of the evidence it was drawn from.
    pub taint: Option<Source>,
}

/// Independent support of one candidate: each distinct source of its own evidence once, and each head that
/// may serve as evidence and is not imported, by label or by taint (another person's claim is never firsthand).
pub fn corroboration_count(independent_sources: usize, priors: &[PriorSupport]) -> usize {
    let imported = Some(Source::Imported);
    independent_sources + priors.iter().filter(|p| p.admissible && p.source != imported && p.taint != imported).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::Id;
    use core_pack_api::rows::scope::Axis;

    fn place(project: &[u8]) -> Place {
        let id = |b: &[u8]| Id::of(crate::cohort::COHORT_PURPOSE, &[b]);
        Place { world: id(b"world"), facet: Axis::Whole, relationship: Axis::Whole, project: Axis::One(id(project)) }
    }
    fn identity(predicate: &str, project: &[u8]) -> ConflictIdentity {
        ConflictIdentity { subject: EntityId::of(&[b"ana"]), predicate: predicate.into(), place: place(project), topic: None }
    }
    fn keys(predicate: &str, project: &[u8], value: &str) -> CandidateKeys {
        CandidateKeys { identity: identity(predicate, project), topic_key: Vec::new(), value_key: value.as_bytes().to_vec() }
    }
    fn head(seed: &[u8], predicate: &str, value: &str) -> PriorHead {
        PriorHead { claim: ClaimId::of(&[seed]), identity: identity(predicate, b"p"), value: value.as_bytes().to_vec(), consolidatable: true }
    }

    #[test]
    fn an_equal_value_is_no_conflict_and_a_differing_one_meets_the_unique_head() {
        let same = [(identity("person.city", b"p"), b"Kyoto".to_vec())];
        assert_eq!(detect_conflicts(&same, &[head(b"h", "person.city", "Kyoto")]).unwrap(), vec![]);
        let other = [(identity("person.city", b"p"), b"Osaka".to_vec())];
        let sets = detect_conflicts(&other, &[head(b"h", "person.city", "Kyoto"), head(b"h", "person.city", "Kyoto")]).unwrap();
        assert_eq!(sets.len(), 1);
        assert_eq!((sets[0].prior_head, sets[0].prior_heads.len()), (Some(ClaimId::of(&[b"h"])), 1));
        let two_heads = detect_conflicts(&other, &[head(b"h", "person.city", "Kyoto"), head(b"k", "person.city", "Nara")]).unwrap();
        assert_eq!((two_heads[0].prior_head, two_heads[0].prior_heads.len()), (None, 2));
        let not_consolidatable = PriorHead { consolidatable: false, ..head(b"h", "person.city", "Kyoto") };
        assert_eq!(detect_conflicts(&other, &[not_consolidatable]).unwrap(), vec![]);
    }

    /// A conflict is local to its project: equal identities in two projects never meet.
    #[test]
    fn a_conflict_is_local_to_its_place() {
        let set = [(identity("person.city", b"p"), b"Kyoto".to_vec()), (identity("person.city", b"q"), b"Osaka".to_vec())];
        assert_eq!(detect_conflicts(&set, &[]).unwrap(), vec![]);
    }

    #[test]
    fn an_exact_restatement_groups_with_what_it_restates_unless_it_replaces_another_head() {
        let k = keys("person.city", b"p", "kyoto");
        let groups = group_exact_restatements(&[(k.clone(), None), (keys("person.city", b"p", "nara"), None), (k.clone(), None), (k, Some(ClaimId::of(&[b"h"])))]);
        assert_eq!(groups.len(), 3);
        assert!(groups.contains(&vec![0, 2]));
        let mut kept = Restatement { evidence: vec![EntityId::of(&[b"t2"])], provenance: vec![1u8, 2], evidence_meet: Source::UserStated, learned_at_ms: 9 };
        kept.absorb(Restatement { evidence: vec![EntityId::of(&[b"t2"]), EntityId::of(&[b"t1"])], provenance: vec![2, 3], evidence_meet: Source::Imported, learned_at_ms: 4 });
        assert_eq!((kept.evidence.len(), kept.provenance, kept.evidence_meet, kept.learned_at_ms), (2, vec![1, 2, 3], Source::Imported, 4));
    }

    /// Nominations stay in one slice; a pair of other keys joins only by likeness; sets are questions.
    #[test]
    fn nominations_join_by_keyed_conflict_or_likeness_inside_one_slice() {
        let set = vec![
            (keys("person.city", b"p", "kyoto"), None),
            (keys("person.city", b"p", "osaka"), None),
            (keys("person.home", b"p", "a house"), Some(vec![1.0, 0.0])),
            (keys("person.residence", b"p", "a flat"), Some(vec![0.99, 0.1])),
            (keys("person.residence", b"q", "a flat"), Some(vec![1.0, 0.0])),
        ];
        let sets = nominate_for_verdict(&set, 0.9).unwrap();
        let members: Vec<Vec<usize>> = sets.iter().map(|s| s.candidates.clone()).collect();
        assert_eq!(members, vec![vec![0, 1], vec![2, 3]]);
        assert!(sets.iter().all(|s| s.prior_head.is_none()));
        let zero = vec![(keys("a.b", b"p", "x"), Some(vec![0.0, 0.0])), (keys("a.c", b"p", "y"), Some(vec![1.0, 0.0]))];
        assert_eq!(nominate_for_verdict(&zero, 0.5), Err(LaneRefusal::EmbeddingInvalid));
        assert_eq!(nominate_for_verdict(&[], 1.5), Err(LaneRefusal::FloorOutsideUnit));
    }

    /// A single-valued predicate replaces with no verdict only from a source trusted at least as much; a head
    /// a person stated (or with no label) is not replaced from weaker evidence.
    #[test]
    fn a_lone_candidate_replaces_a_head_only_from_evidence_trusted_at_least_as_much() {
        let member = |meet| SetMember { claim: ClaimId::of(&[b"c"]), evidence_meet: meet, corrects: Some(ClaimId::of(&[b"h"])) };
        let stated = HeadFacts { claim: ClaimId::of(&[b"h"]), subject: EntityId::of(&[b"ana"]), predicate: "person.city".into(), source: Some(Source::UserStated) };
        assert!(replaces_single_valued_head(&[member(Source::UserStated)], Some(&stated), true));
        assert!(!replaces_single_valued_head(&[member(Source::Generated)], Some(&stated), true));
        assert!(!replaces_single_valued_head(&[member(Source::UserStated)], Some(&stated), false));
        let unlabelled = HeadFacts { source: None, ..stated.clone() };
        assert!(!replaces_single_valued_head(&[member(Source::Observed)], Some(&unlabelled), true));
        let set = ConflictSet { identity: identity("person.city", b"p"), candidates: vec![0], prior_head: Some(stated.claim), prior_heads: vec![stated.claim] };
        assert!(replaces_bound_head(&set, &[member(Source::UserStated)], Some(&stated)));
        assert!(!replaces_bound_head(&set, &[member(Source::Generated)], Some(&stated)));
        assert!(!replaces_bound_head(&ConflictSet { prior_heads: vec![stated.claim, ClaimId::of(&[b"k"])], ..set }, &[member(Source::UserStated)], Some(&stated)));
    }

    #[test]
    fn imported_or_inadmissible_heads_add_no_support() {
        let p = |admissible, source, taint| PriorSupport { admissible, source, taint };
        let priors = [p(true, Some(Source::UserStated), None), p(false, Some(Source::Generated), None), p(true, Some(Source::Imported), None), p(true, Some(Source::Observed), Some(Source::Imported))];
        assert_eq!(corroboration_count(2, &priors), 3);
        assert_eq!(normalize_text("  New\tYORK  city "), "new york city");
    }
}
