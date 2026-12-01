// PORTED FROM crates/oneiron/src/dreamer_consolidation/resources/prior.rs @ fc850abbb26
// (lines 151 to 260: matching, routing and standing of stored heads; with the rule of
// crates/oneiron/src/dreamer_consolidation/resources/restated.rs, lines 1 to 101, FIX 12043)
//! The stored heads a round meets: which stand on a branch and how, which match a candidate, how they join
//! the conflict sets, and when a candidate only restates the consolidation's own unvetted head.

use crate::lanes::{CandidateKeys, ConflictSet};
use core_pack_api::rows::memory::{ClaimId, Source};
use core_pack_api::rows::scope::{Axis, Place};
use std::collections::{BTreeMap, BTreeSet};

/// How a stored head stands on a branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// A head the consolidation may work on: merge context, a target of support, a prior.
    Prior,
    /// The consolidation's own unvetted head (approved by rule at birth): a correction may close it and
    /// nothing attaches to it.
    Provisional,
}

/// How a head can stand on a branch at `branch`, if at all: a head about an entity, in the branch's world
/// and facet, and in its relationship and project when the branch is bound to one.
pub fn head_standing(consolidatable: bool, correctable_generated: bool, about_entity: bool, head: &Place, branch: &Place) -> Option<Standing> {
    let standing = if consolidatable {
        Standing::Prior
    } else if correctable_generated {
        Standing::Provisional
    } else {
        return None;
    };
    let bound_fits = |head: Axis, branch: Axis| branch == Axis::Whole || head == branch;
    let fits = about_entity
        && head.world == branch.world
        && head.facet == branch.facet
        && bound_fits(head.relationship, branch.relationship)
        && bound_fits(head.project, branch.project);
    fits.then_some(standing)
}

/// The admitted heads, indexed by question (identity and topic key): each with its value key, ascending by id.
pub struct HeadIndex<'a> {
    by_question: BTreeMap<(&'a crate::lanes::ConflictIdentity, &'a [u8]), Vec<(ClaimId, &'a [u8])>>,
}

impl<'a> HeadIndex<'a> {
    pub fn new(heads: &'a [(ClaimId, CandidateKeys)]) -> Self {
        let mut by_question: BTreeMap<_, Vec<(ClaimId, &[u8])>> = BTreeMap::new();
        for (claim, keys) in heads {
            by_question.entry((&keys.identity, keys.topic_key.as_slice())).or_default().push((*claim, keys.value_key.as_slice()));
        }
        for list in by_question.values_mut() {
            list.sort_by_key(|h| h.0);
            list.dedup_by_key(|h| h.0);
        }
        HeadIndex { by_question }
    }

    /// The heads of the candidate's question, each with whether its value equals the candidate's.
    pub fn matching(&self, candidate: &CandidateKeys) -> Vec<(ClaimId, bool)> {
        self.by_question
            .get(&(&candidate.identity, candidate.topic_key.as_slice()))
            .map(|list| list.iter().map(|(id, value)| (*id, *value == candidate.value_key.as_slice())).collect())
            .unwrap_or_default()
    }
}

/// Joins the admitted heads to the sets of the lanes. A candidate whose question has exactly one head, of an
/// equal value, is that head's support and leaves its set (the head stays as context); a set left with no
/// candidate goes. Each set names every head its candidates matched; a candidate in no set that matched a
/// head of another value gets a set of its own.
pub fn route_heads(candidates: &[CandidateKeys], heads: &HeadIndex<'_>, mut sets: Vec<ConflictSet>) -> Vec<ConflictSet> {
    let matches: Vec<Vec<(ClaimId, bool)>> = candidates.iter().map(|c| heads.matching(c)).collect();
    let exact: BTreeSet<usize> = (0..candidates.len()).filter(|&i| matches!(matches[i].as_slice(), [(_, true)])).collect();
    for set in &mut sets {
        let ids: BTreeSet<ClaimId> = set.candidates.iter().flat_map(|&i| matches[i].iter().map(|m| m.0)).collect();
        set.prior_head = (ids.len() == 1).then(|| *ids.first().expect("one head"));
        set.prior_heads = ids.into_iter().collect();
        set.candidates.retain(|i| !exact.contains(i));
    }
    sets.retain(|set| !set.candidates.is_empty());
    let in_a_set: BTreeSet<usize> = sets.iter().flat_map(|s| s.candidates.iter().copied()).collect();
    for (index, found) in matches.into_iter().enumerate() {
        if found.iter().any(|m| !m.1) && !in_a_set.contains(&index) {
            sets.push(ConflictSet {
                identity: candidates[index].identity.clone(),
                candidates: vec![index],
                prior_head: (found.len() == 1).then(|| found[0].0),
                prior_heads: found.into_iter().map(|m| m.0).collect(),
            });
        }
    }
    sets
}

/// FIX 12043: a candidate that matched no admitted head, and restates (same identity, place, topic and value)
/// the consolidation's own unvetted head that the round did not list, is already said: nothing is written and
/// nothing attaches. The candidate's own head met again is its replay, not a restatement; an imported
/// restatement is never judged here (it keeps its review).
pub fn restates_unvetted_head(candidate: &CandidateKeys, candidate_claim: ClaimId, evidence_meet: Source, unvetted: &[(ClaimId, CandidateKeys)]) -> bool {
    evidence_meet != Source::Imported && unvetted.iter().any(|(claim, keys)| *claim != candidate_claim && keys == candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lanes::ConflictIdentity;
    use core_pack_api::base::Id;
    use core_pack_api::rows::memory::EntityId;

    fn id(b: &[u8]) -> Id {
        Id::of(crate::cohort::COHORT_PURPOSE, &[b])
    }
    fn place(project: Axis) -> Place {
        Place { world: id(b"world"), facet: Axis::Whole, relationship: Axis::Whole, project }
    }
    fn keys(value: &str) -> CandidateKeys {
        let identity = ConflictIdentity { subject: EntityId::of(&[b"ana"]), predicate: "person.city".into(), place: place(Axis::Whole), topic: None };
        CandidateKeys { identity, topic_key: Vec::new(), value_key: value.as_bytes().to_vec() }
    }
    fn claim(b: &[u8]) -> ClaimId {
        ClaimId::of(&[b])
    }

    #[test]
    fn a_head_stands_only_in_the_branch_s_world_and_facet_and_bound_project() {
        let project = Axis::One(id(b"p"));
        assert_eq!(head_standing(true, true, true, &place(project), &place(Axis::Whole)), Some(Standing::Prior));
        assert_eq!(head_standing(false, true, true, &place(project), &place(project)), Some(Standing::Provisional));
        assert_eq!(head_standing(true, false, true, &place(Axis::Whole), &place(project)), None);
        assert_eq!(head_standing(false, false, true, &place(project), &place(project)), None);
        assert_eq!(head_standing(true, false, false, &place(project), &place(project)), None);
    }

    /// An equal candidate against its one head is support, not a question; a differing one is a set with that
    /// head; a set keeps every head its members matched.
    #[test]
    fn an_equal_candidate_supports_its_head_and_a_differing_one_meets_it() {
        let heads = [(claim(b"h"), keys("kyoto"))];
        let index = HeadIndex::new(&heads);
        let candidates = [keys("kyoto"), keys("osaka")];
        assert_eq!(index.matching(&candidates[0]), vec![(claim(b"h"), true)]);
        let sibling_set = ConflictSet { identity: candidates[0].identity.clone(), candidates: vec![0, 1], prior_head: None, prior_heads: vec![] };
        let routed = route_heads(&candidates, &index, vec![sibling_set]);
        assert_eq!(routed.len(), 1);
        assert_eq!((routed[0].candidates.clone(), routed[0].prior_head), (vec![1], Some(claim(b"h"))));
        let alone = route_heads(&candidates[1..], &index, vec![]);
        assert_eq!((alone[0].candidates.clone(), alone[0].prior_heads.clone()), (vec![0], vec![claim(b"h")]));
        assert_eq!(route_heads(&candidates[..1], &index, vec![]), vec![]);
    }

    #[test]
    fn fix_12043_a_restatement_of_an_unvetted_head_is_already_said() {
        let unvetted = [(claim(b"h"), keys("kyoto"))];
        assert!(restates_unvetted_head(&keys("kyoto"), claim(b"c"), Source::UserStated, &unvetted));
        assert!(!restates_unvetted_head(&keys("kyoto"), claim(b"h"), Source::UserStated, &unvetted));
        assert!(!restates_unvetted_head(&keys("kyoto"), claim(b"c"), Source::Imported, &unvetted));
        assert!(!restates_unvetted_head(&keys("osaka"), claim(b"c"), Source::UserStated, &unvetted));
    }
}
