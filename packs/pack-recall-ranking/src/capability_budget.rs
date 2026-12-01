// PORTED FROM crates/oneiron/src/pipeline/capabilities.rs @ fc850abbb26
// lines 1 to 20, 78 to 243 (the cap of each kind, the order kept, the semantic relevance of a skill) and 265 to 314
// (the lanes).
//! Skills and agent definitions are candidates with a budget apart from memory's: they never take a row of
//! the memory budget, and at most five of each kind are offered. Which rows are capabilities, whether a skill
//! is active and approved, and a skill's reliability are read by the spine (the last through the pack that
//! keeps it).

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use crate::match_rank::ScorePart;

/// The most candidates of each capability kind a reply offers.
pub const PER_KIND_CAPABILITY_LIMIT: usize = 5;
/// The bounded shortlist of skills scored for reliability before the five are chosen; no limit on active
/// skills.
pub const SKILL_RANK_CANDIDATE_LIMIT: usize = 256;

/// The lane a candidate is offered in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityLane {
    /// Memory: neither a capability nor a measured `learning.*` claim.
    Memory,
    Skill,
    Agent,
}

/// The first `PER_KIND_CAPABILITY_LIMIT` of each capability kind, in the order given (skills already in their
/// ranked order, agents in the reranker's). Memory rows are not capabilities and are left out.
pub fn take_capabilities<I: Copy>(eligible: &[(I, CapabilityLane)]) -> Vec<I> {
    let (mut skills, mut agents) = (0_usize, 0_usize);
    let mut taken = Vec::new();
    for &(row, lane) in eligible {
        let count = match lane {
            CapabilityLane::Skill => &mut skills,
            CapabilityLane::Agent => &mut agents,
            CapabilityLane::Memory => continue,
        };
        if *count < PER_KIND_CAPABILITY_LIMIT {
            *count += 1;
            taken.push(row);
        }
    }
    taken
}

/// The reads whose scores carry meaning for a skill's relevance.
pub fn is_semantic_read(part: ScorePart) -> bool {
    matches!(part, ScorePart::Words | ScorePart::Vector | ScorePart::SecondQuestion | ScorePart::SecondQuestionRetry | ScorePart::Media)
}

/// Each skill's relevance from the reads the run admitted: each read's scores divided by that read's best over
/// the skills, so word and vector scores both count without either unit winning; a skill's best such share.
/// `None` when no skill has a semantic score above zero: a question of time or sound alone leaves the skills
/// neutral.
pub fn skill_semantic_relevance<I: Copy + Eq + Hash>(
    skills: &HashSet<I>,
    parts: &HashMap<I, Vec<(ScorePart, f32)>>,
) -> Option<HashMap<I, f32>> {
    let mut best: HashMap<ScorePart, f32> = HashMap::new();
    for skill in skills {
        for &(part, score) in parts.get(skill).into_iter().flatten() {
            if is_semantic_read(part) && score.is_finite() && score > 0.0 {
                best.entry(part).and_modify(|held| *held = held.max(score)).or_insert(score);
            }
        }
    }
    if best.is_empty() {
        return None;
    }
    let mut relevance = HashMap::new();
    for skill in skills {
        for &(part, score) in parts.get(skill).into_iter().flatten() {
            if score.is_finite()
                && let Some(max) = best.get(&part)
            {
                let share = (score.max(0.0) / max).min(1.0);
                relevance.entry(*skill).and_modify(|held: &mut f32| *held = held.max(share)).or_insert(share);
            }
        }
    }
    Some(relevance)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_most_five_of_each_kind_are_offered_in_their_order() {
        let mut eligible: Vec<(u32, CapabilityLane)> = (0..7).map(|row| (row, CapabilityLane::Skill)).collect();
        eligible.extend((10..17).map(|row| (row, CapabilityLane::Agent)));
        eligible.push((99, CapabilityLane::Memory));
        assert_eq!(take_capabilities(&eligible), vec![0, 1, 2, 3, 4, 10, 11, 12, 13, 14]);
    }

    #[test]
    fn a_skills_relevance_is_its_best_share_of_each_reads_best() {
        let skills = HashSet::from([1_u32, 2, 3]);
        let parts = HashMap::from([
            (1_u32, vec![(ScorePart::Words, 8.0), (ScorePart::Vector, 0.2)]),
            (2, vec![(ScorePart::Words, 4.0), (ScorePart::Vector, 0.8)]),
            (3, vec![(ScorePart::Time, 0.9)]),
        ]);
        let relevance = skill_semantic_relevance(&skills, &parts).expect("a semantic score");
        assert_eq!(relevance[&1], 1.0);
        assert_eq!(relevance[&2], 1.0);
        assert!(!relevance.contains_key(&3));
        let only_time = HashMap::from([(3_u32, vec![(ScorePart::Time, 0.9), (ScorePart::Sound, 0.5)])]);
        assert_eq!(skill_semantic_relevance(&HashSet::from([3_u32]), &only_time), None);
        let half = HashMap::from([(1_u32, vec![(ScorePart::Words, 8.0)]), (2, vec![(ScorePart::Words, 2.0)])]);
        assert_eq!(skill_semantic_relevance(&HashSet::from([1_u32, 2]), &half).expect("scores")[&2], 0.25);
    }
}
