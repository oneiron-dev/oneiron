// PORTED FROM crates/oneiron/src/skill_attribution/late_credit.rs @ fc850abbb26
// subject_masses: PORTED FROM crates/oneiron/src/skill_attribution/credit_join.rs @ fc850abbb26
// contributed, ContributionTarget: PORTED FROM crates/oneiron/src/skill_attribution/contribution.rs @ fc850abbb26 and contribution_targets.rs
// decay_observation: PORTED FROM crates/oneiron/src/skill_attribution/decay_fit.rs @ fc850abbb26
//! Late credit over the derived-from edges a run actually used: each step passes on `attribution.lineage.share` of
//! the credit (per mille; 500 today), and the share for each step is fitted from sampled contribution checks
//! (FIX 2870).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

/// The most used edges one walk reads, and the deepest chain it follows. Ceilings that keep the process alive; the
/// run's own depth cap, when it has one, is the policy.
pub const MAX_USED_EDGES: usize = 65_536;
pub const MAX_CHAIN_DEPTH: usize = 256;

/// What one contribution check measures: a skill the run loaded, with and without its body; or one derived-from
/// edge the run used, with and without its source. A loaded skill's checks order before an edge's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContributionTarget<Id> {
    LoadedSkill(Id),
    UsedEdge { derived: Id, source: Id },
}

impl<Id: Copy> ContributionTarget<Id> {
    /// What the fork without it leaves out: the skill, or the edge's source.
    #[must_use]
    pub const fn removed(self) -> Id {
        match self {
            Self::LoadedSkill(skill) => skill,
            Self::UsedEdge { source, .. } => source,
        }
    }
}

/// The contribution rule: the fork with the target passed and the fork without it failed. A tie, or no
/// improvement, is no contribution.
#[must_use]
pub const fn contributed(with_target: bool, without_target: bool) -> bool {
    with_target && !without_target
}

/// What one matched check on a used edge observes of the share for each step (FIX 2870): on an edge whose derived
/// end is a root of the run's credit, `1.0` when it contributed, else `0.0`, one observation of unit weight; on any
/// other edge, nothing (never a zero). No epsilon, sample floor or depth beyond one step.
#[must_use]
pub fn decay_observation(adjacent: bool, with_target: bool, without_target: bool) -> Option<f64> {
    if !adjacent {
        None
    } else if contributed(with_target, without_target) {
        Some(1.0)
    } else {
        Some(0.0)
    }
}

/// The share for each step, from the Setting `attribution.lineage.share` (per mille, clamped to `0..=1000`).
#[must_use]
pub fn decay_from_per_mille(per_mille: i64) -> f64 {
    #[expect(clippy::cast_precision_loss, reason = "a value in 0..=1000 is exact in f64")]
    let value = per_mille.clamp(0, 1000) as f64;
    value / 1000.0
}

/// One derived-from edge the run used: whether the lineage still holds it (an erase between the run's close and
/// its outcome removes it), and its contribution check's verdict when one was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsedEdge<Id> {
    pub derived: Id,
    pub source: Id,
    pub still_held: bool,
    pub checked: Option<bool>,
}

/// How a run's credit passes on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CreditRule {
    pub enabled: bool,
    /// The run's depth cap; `Some(0)` passes nothing on.
    pub depth_cap: Option<u32>,
    /// Every step needs a check of its own.
    pub check_every_hop: bool,
    /// The share for each step, in `0..=1`.
    pub decay: f64,
}

/// One skill's late credit: the origin it came from (`None` for the run's output), the chain of edges (indices into
/// the used edges, root first), and its weight, `decay` to the chain's length.
#[derive(Debug, Clone, PartialEq)]
pub struct LateShare<Id> {
    pub subject: Id,
    pub origin_skill: Option<Id>,
    pub chain: Vec<usize>,
    pub weight: f64,
}

/// Why a walk is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WalkRefusal {
    /// More used edges than [`MAX_USED_EDGES`].
    TooManyEdges,
}

/// The late credit of one outcome. Each origin (a skill that contributed, else the run's output) walks the used
/// edges outward, breadth first, from itself and the output. A beneficiary gets at most its strongest path: two
/// paths to one ancestor are not two runs. An edge the lineage no longer holds is a step skipped with the credit
/// only it reached (FIX 3105); an edge whose check says it did not contribute, or with no check where every step
/// needs one, passes nothing. No skill earns from a success of its own descendant (`own_ancestors`). Only a live
/// skill (`skills`) takes a share; the walk goes on through any node.
///
/// # Errors
///
/// [`WalkRefusal::TooManyEdges`].
pub fn late_shares<Id: Ord + Copy>(
    rule: CreditRule,
    edges: &[UsedEdge<Id>],
    contributing: &[Id],
    output: Option<Id>,
    own_ancestors: &BTreeMap<Id, BTreeSet<Id>>,
    skills: &BTreeSet<Id>,
) -> Result<Vec<LateShare<Id>>, WalkRefusal> {
    if edges.len() > MAX_USED_EDGES {
        return Err(WalkRefusal::TooManyEdges);
    }
    if !rule.enabled || rule.depth_cap == Some(0) || rule.decay <= 0.0 {
        return Ok(Vec::new());
    }
    let mut used: BTreeMap<Id, Vec<usize>> = BTreeMap::new();
    for (index, edge) in edges.iter().enumerate() {
        if !edge.still_held || edge.checked == Some(false) || (rule.check_every_hop && edge.checked.is_none()) {
            continue;
        }
        used.entry(edge.derived).or_default().push(index);
    }
    let depth_cap = rule.depth_cap.map_or(MAX_CHAIN_DEPTH, |cap| (cap as usize).min(MAX_CHAIN_DEPTH));
    let mut shares: BTreeMap<Id, LateShare<Id>> = BTreeMap::new();
    let mut origins: Vec<Option<Id>> = contributing.iter().copied().map(Some).collect();
    if origins.is_empty() && output.is_some() {
        origins.push(None);
    }
    let none = BTreeSet::new();
    for origin in origins {
        let ancestors = origin.and_then(|skill| own_ancestors.get(&skill)).unwrap_or(&none);
        let mut roots: Vec<Id> = origin.into_iter().collect();
        if let Some(output) = output
            && !roots.contains(&output)
        {
            roots.push(output);
        }
        // Each step's chain is its parent's plus one edge: an arena of (edge, parent), not a copied path.
        let mut arena: Vec<(usize, Option<usize>)> = Vec::new();
        let mut queue: VecDeque<(Id, Option<usize>, usize, f64)> =
            roots.into_iter().map(|root| (root, None, 0, 1.0)).collect();
        let mut reached = BTreeSet::new();
        while let Some((node, tail, depth, weight)) = queue.pop_front() {
            if !reached.insert(node) || depth >= depth_cap {
                continue;
            }
            for &index in used.get(&node).into_iter().flatten() {
                let edge = &edges[index];
                if reached.contains(&edge.source) {
                    continue;
                }
                let weight = weight * rule.decay;
                if weight <= 0.0 {
                    continue;
                }
                arena.push((index, tail));
                let link = arena.len() - 1;
                if skills.contains(&edge.source)
                    && !ancestors.contains(&edge.source)
                    && shares.get(&edge.source).is_none_or(|held| held.weight < weight)
                {
                    shares.insert(
                        edge.source,
                        LateShare { subject: edge.source, origin_skill: origin, chain: chain_of(&arena, link), weight },
                    );
                }
                queue.push_back((edge.source, Some(link), depth + 1, weight));
            }
        }
    }
    Ok(shares.into_values().collect())
}

/// Each subject's learning mass in a successful credit: a direct win counts whole, a late share only for a subject
/// that did not win directly.
#[must_use]
pub fn subject_masses<Id: Ord + Copy>(direct: &[Id], shares: &[LateShare<Id>]) -> BTreeMap<Id, f64> {
    let mut out: BTreeMap<Id, f64> = direct.iter().map(|subject| (*subject, 1.0)).collect();
    for share in shares {
        out.entry(share.subject).or_insert(share.weight);
    }
    out
}

fn chain_of(arena: &[(usize, Option<usize>)], mut link: usize) -> Vec<usize> {
    let mut chain = Vec::new();
    loop {
        let (edge, parent) = arena[link];
        chain.push(edge);
        match parent {
            Some(parent) => link = parent,
            None => break,
        }
    }
    chain.reverse();
    chain
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edge(derived: u8, source: u8) -> UsedEdge<u8> {
        UsedEdge { derived, source, still_held: true, checked: None }
    }

    fn rule(decay: f64) -> CreditRule {
        CreditRule { enabled: true, depth_cap: None, check_every_hop: false, decay }
    }

    #[test]
    fn credit_decays_by_step_and_a_beneficiary_keeps_its_strongest_path() {
        // 1 (origin) -> 2 -> 3, and 1 -> 3 directly.
        let edges = [edge(1, 2), edge(2, 3), edge(1, 3)];
        let skills = BTreeSet::from([2, 3]);
        let shares = late_shares(rule(0.5), &edges, &[1], None, &BTreeMap::new(), &skills).unwrap();
        assert_eq!(shares.len(), 2);
        assert_eq!((shares[0].subject, shares[0].weight, shares[0].chain.clone()), (2, 0.5, vec![0]));
        assert_eq!((shares[1].subject, shares[1].weight, shares[1].chain.clone()), (3, 0.5, vec![2]));
        let masses = subject_masses(&[1], &shares);
        assert_eq!(masses[&1], 1.0);
        assert_eq!(masses[&3], 0.5);
    }

    /// FIX 3105: an edge the lineage no longer holds is a step skipped; the outcome's other credit stands.
    #[test]
    fn fix_3105_an_erased_step_is_skipped_and_the_rest_stands() {
        let mut gone = edge(1, 2);
        gone.still_held = false;
        let edges = [gone, edge(1, 4), edge(2, 3)];
        let skills = BTreeSet::from([2, 3, 4]);
        let shares = late_shares(rule(0.5), &edges, &[1], None, &BTreeMap::new(), &skills).unwrap();
        assert_eq!(shares.iter().map(|s| s.subject).collect::<Vec<_>>(), vec![4]);
    }

    #[test]
    fn a_descendant_earns_its_ancestor_nothing_and_a_failed_check_passes_nothing() {
        let edges = [edge(1, 2), edge(2, 3)];
        let skills = BTreeSet::from([2, 3]);
        let ancestors = BTreeMap::from([(1, BTreeSet::from([3]))]);
        let shares = late_shares(rule(0.5), &edges, &[1], None, &ancestors, &skills).unwrap();
        assert_eq!(shares.iter().map(|s| (s.subject, s.chain.clone())).collect::<Vec<_>>(), vec![(2, vec![0])]);
        let mut failed = edge(1, 2);
        failed.checked = Some(false);
        assert!(late_shares(rule(0.5), &[failed], &[1], None, &BTreeMap::new(), &skills).unwrap().is_empty());
        let strict = CreditRule { check_every_hop: true, ..rule(0.5) };
        assert!(late_shares(strict, &edges, &[1], None, &BTreeMap::new(), &skills).unwrap().is_empty());
        let capped = CreditRule { depth_cap: Some(1), ..rule(0.5) };
        let one = late_shares(capped, &edges, &[1], None, &BTreeMap::new(), &skills).unwrap();
        assert_eq!(one.len(), 1);
        assert!(late_shares(CreditRule { depth_cap: Some(0), ..rule(0.5) }, &edges, &[1], None, &BTreeMap::new(), &skills).unwrap().is_empty());
        let from_output = late_shares(rule(0.25), &edges, &[], Some(1), &BTreeMap::new(), &skills).unwrap();
        assert_eq!(from_output.iter().map(|s| (s.subject, s.origin_skill, s.weight)).collect::<Vec<_>>(), vec![(2, None, 0.25), (3, None, 0.0625)]);
    }

    /// FIX 2870: only a check on an adjacent edge observes the share for each step; a contribution is with and not
    /// without.
    #[test]
    fn fix_2870_a_check_observes_the_step_share_only_on_an_adjacent_edge() {
        assert_eq!(decay_observation(false, true, false), None);
        assert_eq!(decay_observation(true, true, false), Some(1.0));
        assert_eq!(decay_observation(true, true, true), Some(0.0));
        assert_eq!(decay_observation(true, false, false), Some(0.0));
        assert_eq!(ContributionTarget::UsedEdge { derived: 1, source: 2 }.removed(), 2);
        assert!(ContributionTarget::LoadedSkill(9) < ContributionTarget::UsedEdge { derived: 0, source: 0 });
        assert!((decay_from_per_mille(500) - 0.5).abs() < f64::EPSILON);
    }
}
