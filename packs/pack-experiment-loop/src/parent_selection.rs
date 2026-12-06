// PORTED FROM crates/oneiron/src/autoreason_campaign/research/estimator.rs @ fc850abbb26
//! The tree of candidates: each branch's belief of beating the incumbent, and the choice of the next parent.
//!
//! Also carries `autoreason_campaign/selection.rs` (the DECIDE floor: the parent formula, the plateau, the
//! stagnation, the oracle) and the `reward` of `oneiron-verb-wire`'s research measurement. A branch holds a Beta
//! posterior over beating the incumbent; every measured node of its subtree is evidence, and a buggy one is a
//! failure. Information gain ranks parents only for an estimator version that won its held-out benchmark; the
//! parent formula is the floor and breaks its ties.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// The estimator's version; a benchmark names the version it measured, so a changed estimator must win again.
pub const ESTIMATOR_VERSION: &str = "beta-eig/2";
/// A benchmark with fewer cases is recorded but never admits its estimator: today's default of the brief's Setting
/// `experiment.select.min_benchmark_cases`.
pub const MIN_SELECTION_BENCHMARK_CASES: u64 = 30;
/// The root's prior when no ladder rung is pinned: uniform.
const UNINFORMED_PRIOR: (f64, f64) = (1.0, 1.0);
/// Nodes of one tree a belief pass reads, at most. A ceiling of this port.
pub const TREE_NODES_MAX: usize = 16_384;
/// Ancestors of one node, itself included, at most (the old exploration trial's lineage ceiling).
pub const LINEAGE_MAX: usize = 1_024;

/// Confirmed fact hits times the attribution score, less the hop cost (old `Measurement::reward`).
pub fn reward(confirmed_hits: f64, attribution: f64, hop_cost: f64) -> f64 {
    confirmed_hits * attribution - hop_cost
}

/// One node of the tree as the belief pass reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeNode {
    pub parents: Vec<[u8; 16]>,
    /// The search split's reward, when measured.
    pub search_reward: Option<f64>,
    /// The reliability of the knobs this node touched, 0..=1, when known.
    pub knob_reliability: Option<f64>,
    /// The experiment was recorded invalid (buggy): a failure, as evidence.
    pub invalid: bool,
}

/// A rung of the cold-start ladder, in the order it seeds a new posterior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PriorRung {
    User,
    Persona,
    Global,
}

/// One rung's Beta pseudo-counts and the receipt naming where they came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PriorSeed {
    pub rung: PriorRung,
    pub alpha: f64,
    pub beta: f64,
    pub source_ref: String,
}

/// One branch's belief at a round.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchBelief {
    pub alpha: f64,
    pub beta: f64,
    /// The posterior mean chance that a child of this branch beats the incumbent.
    pub p_beat: f64,
    /// The expected information, in nats, one more child outcome carries about that chance.
    pub information_gain: f64,
}

/// Why a ladder, a tree or a round is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionRefusal {
    /// A seed is not positive and finite, names no source, or repeats a rung.
    LadderInvalid,
    /// A size over its ceiling (the constant's name).
    OverCeiling(&'static str),
    /// Invalid or ungrounded selection evidence (the old `SelectionError::Invalid` text).
    Invalid(&'static str),
}

/// One positive, finite seed per rung, each naming its source.
pub fn validate_ladder(ladder: &[PriorSeed]) -> Result<(), SelectionRefusal> {
    let mut rungs = BTreeSet::new();
    for seed in ladder {
        if seed.source_ref.trim().is_empty()
            || !seed.alpha.is_finite()
            || !seed.beta.is_finite()
            || seed.alpha <= 0.0
            || seed.beta <= 0.0
            || !(seed.alpha + seed.beta).is_finite()
            || !rungs.insert(seed.rung)
        {
            return Err(SelectionRefusal::LadderInvalid);
        }
    }
    Ok(())
}

/// A held-out benchmark win: enough cases, and the estimator strictly beats the parent formula.
pub fn benchmark_won(cases: u64, min_cases: u64, formula_score: f64, estimator_score: f64) -> bool {
    cases >= min_cases && estimator_score > formula_score
}

/// `attempt` and every ancestor, each once; refused past [`LINEAGE_MAX`].
fn lineage(
    nodes: &BTreeMap<[u8; 16], TreeNode>,
    attempt: [u8; 16],
) -> Result<BTreeSet<[u8; 16]>, SelectionRefusal> {
    let mut seen = BTreeSet::new();
    let mut stack = vec![attempt];
    while let Some(next) = stack.pop() {
        if !seen.insert(next) {
            continue;
        }
        if seen.len() > LINEAGE_MAX {
            return Err(SelectionRefusal::OverCeiling("LINEAGE_MAX"));
        }
        if let Some(node) = nodes.get(&next) {
            stack.extend(node.parents.iter().copied());
        }
    }
    Ok(seen)
}

/// Every branch's belief. A measured node whose reward beats the incumbent's is a success for it and each ancestor
/// once; any other measured node, and every invalid one, a failure. The root starts from the first rung of the
/// ladder; a child from its parents' mean without its own subtree, at the root's prior strength, halved toward its
/// knob reliability. `None` when the incumbent has no measured reward.
pub fn branch_beliefs(
    nodes: &BTreeMap<[u8; 16], TreeNode>,
    root: [u8; 16],
    incumbent: [u8; 16],
    ladder: &[PriorSeed],
) -> Result<Option<BTreeMap<[u8; 16], BranchBelief>>, SelectionRefusal> {
    if nodes.len() > TREE_NODES_MAX {
        return Err(SelectionRefusal::OverCeiling("TREE_NODES_MAX"));
    }
    validate_ladder(ladder)?;
    let Some(threshold) = nodes.get(&incumbent).and_then(|node| node.search_reward) else {
        return Ok(None);
    };
    let mut counts: BTreeMap<[u8; 16], (f64, f64)> = BTreeMap::new();
    for (key, node) in nodes {
        if *key == root {
            continue;
        }
        let beat = match (node.search_reward, node.invalid) {
            (_, true) => false,
            (Some(reward), false) => reward > threshold,
            (None, false) => continue,
        };
        for ancestor in lineage(nodes, *key)? {
            let entry = counts.entry(ancestor).or_default();
            if beat {
                entry.0 += 1.0;
            } else {
                entry.1 += 1.0;
            }
        }
    }
    let (alpha0, beta0) = ladder
        .iter()
        .min_by_key(|seed| seed.rung)
        .map_or(UNINFORMED_PRIOR, |seed| (seed.alpha, seed.beta));
    let strength = alpha0 + beta0;
    let mut children: BTreeMap<[u8; 16], Vec<[u8; 16]>> = BTreeMap::new();
    let mut waiting: BTreeMap<[u8; 16], usize> = BTreeMap::new();
    for (key, node) in nodes.iter().filter(|(key, _)| **key != root) {
        waiting.insert(*key, node.parents.len());
        for parent in &node.parents {
            children.entry(*parent).or_default().push(*key);
        }
    }
    let count = |key: &[u8; 16]| counts.get(key).copied().unwrap_or_default();
    let (wins, losses) = count(&root);
    let mut posterior = BTreeMap::from([(root, (alpha0 + wins, beta0 + losses))]);
    let mut ready = vec![root];
    while let Some(parent) = ready.pop() {
        for child in children.get(&parent).into_iter().flatten() {
            let Some(left) = waiting.get_mut(child) else {
                continue;
            };
            *left = left.saturating_sub(1);
            if *left > 0 {
                continue;
            }
            let node = &nodes[child];
            let (child_wins, child_losses) = count(child);
            // The parents' belief without this child's own subtree, so its outcomes are not counted twice.
            let means: Vec<f64> = node
                .parents
                .iter()
                .filter_map(|parent| posterior.get(parent))
                .map(|(alpha, beta)| {
                    let (alpha, beta) = (alpha - child_wins, beta - child_losses);
                    alpha / (alpha + beta)
                })
                .collect();
            if means.len() != node.parents.len() {
                continue;
            }
            let mut mean = means.iter().sum::<f64>() / means.len() as f64;
            if let Some(reliability) = node.knob_reliability {
                mean = f64::midpoint(mean, reliability);
            }
            posterior.insert(
                *child,
                (
                    mean * strength + child_wins,
                    (1.0 - mean) * strength + child_losses,
                ),
            );
            ready.push(*child);
        }
    }
    Ok(Some(
        posterior
            .into_iter()
            .map(|(key, (alpha, beta))| {
                let belief = BranchBelief {
                    alpha,
                    beta,
                    p_beat: alpha / (alpha + beta),
                    information_gain: information_gain(alpha, beta),
                };
                (key, belief)
            })
            .collect(),
    ))
}

/// The mutual information between one more Bernoulli outcome and a Beta(alpha, beta) belief about its rate:
/// H(mean) - E[H(p)], in nats.
pub fn information_gain(alpha: f64, beta: f64) -> f64 {
    let total = alpha + beta;
    let mean = alpha / total;
    let entropy = |p: f64| {
        if p <= 0.0 || p >= 1.0 {
            0.0
        } else {
            -p * p.ln() - (1.0 - p) * (1.0 - p).ln()
        }
    };
    let expected = -mean * (digamma(alpha + 1.0) - digamma(total + 1.0))
        - (1.0 - mean) * (digamma(beta + 1.0) - digamma(total + 1.0));
    (entropy(mean) - expected).max(0.0)
}

/// The digamma function for positive arguments: the recurrence up to 6, then its asymptotic series.
fn digamma(mut x: f64) -> f64 {
    let mut shift = 0.0;
    while x < 6.0 {
        shift -= x.recip();
        x += 1.0;
    }
    let inv = x.recip();
    let inv2 = inv * inv;
    shift + x.ln()
        - 0.5 * inv
        - inv2
            * (1.0 / 12.0
                - inv2 * (1.0 / 120.0 - inv2 * (1.0 / 252.0 - inv2 * (1.0 / 240.0 - inv2 / 132.0))))
}

/// An external measurement of one node: quality on the campaign's scale and the predicted gain of trying it next.
#[derive(Debug, Clone, PartialEq)]
pub struct MeasuredBranch {
    pub attempt_id: String,
    pub quality: f64,
    pub expected_gain: f64,
}

/// How a round ranks its parents: the formula, or an admitted information gain first by attempt id.
#[derive(Debug, Clone, PartialEq)]
pub enum ParentRanking {
    Formula,
    InformationGain(BTreeMap<String, f64>),
}

/// What a top-1 plateau does: keep the formula's pick, or fork from another measured parent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StagnationAction {
    Formula,
    Diversify,
}

/// The campaign's selection policy, resolved by the spine.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectionPolicy {
    pub expected_gain_floor: f64,
    pub plateau_rounds: usize,
    pub stagnation_rounds: usize,
    pub stagnation_action: StagnationAction,
    pub escalate_plateau: bool,
}

/// Fresh, externally anchored evidence for one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OracleSignal {
    NoSignal,
    /// An outside oracle confirms the goal is met.
    GoalMet,
}

/// What one step decides; nothing here writes or reserves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionDecision {
    /// Fork from this measured parent.
    Fork { parent_id: String, stagnation: bool },
    /// The line is short: work pauses; it never claims the search failed.
    PausedBudget,
    /// The expected gain stayed below the floor for the pinned rounds.
    StoppedPlateau,
    /// The same plateau, put to the owner instead of stopped.
    EscalatePlateau,
    /// An outside oracle confirmed the goal.
    StoppedOracle,
}

/// One round's evidence. `child_counts` holds the direct children of every node of the campaign's tree; the bests
/// of earlier rounds are in time order, this round excluded.
#[derive(Debug, Clone, Copy)]
pub struct SelectionRound<'a> {
    pub child_counts: &'a BTreeMap<String, usize>,
    pub branches: &'a [MeasuredBranch],
    pub prior_best_qualities: &'a [f64],
    pub prior_best_gains: &'a [f64],
    pub budget_available: bool,
    pub oracle: OracleSignal,
    pub ranking: &'a ParentRanking,
}

fn log_sigmoid(value: f64) -> f64 {
    if value >= 0.0 {
        -(-value).exp().ln_1p()
    } else {
        value - value.exp().ln_1p()
    }
}

/// The DECIDE floor, in the old order: refuse bad policy and evidence; an oracle's goal stops; a short line pauses;
/// a plateau stops or escalates; else fork from the parent ranked by information gain (when admitted), then by
/// log sigmoid(quality) - ln(1 + children), then quality or fewer children, then the smaller attempt id. A top-1
/// stagnation under `Diversify` forks from another parent where one exists.
pub fn decide_experiment(
    policy: SelectionPolicy,
    round: SelectionRound<'_>,
) -> Result<SelectionDecision, SelectionRefusal> {
    let invalid = |reason| Err(SelectionRefusal::Invalid(reason));
    if !policy.expected_gain_floor.is_finite()
        || policy.expected_gain_floor < 0.0
        || policy.plateau_rounds == 0
        || policy.stagnation_rounds == 0
    {
        return invalid("invalid policy floor or round count");
    }
    if round.child_counts.len() > TREE_NODES_MAX {
        return Err(SelectionRefusal::OverCeiling("TREE_NODES_MAX"));
    }
    if round.branches.is_empty() {
        return invalid("no measured branches");
    }
    if round
        .prior_best_qualities
        .iter()
        .any(|value| !value.is_finite())
        || round
            .prior_best_gains
            .iter()
            .any(|value| !value.is_finite() || *value < 0.0)
    {
        return invalid("non-finite or negative round history");
    }
    let mut seen = BTreeSet::new();
    for branch in round.branches {
        if !seen.insert(branch.attempt_id.as_str()) {
            return invalid("duplicate measured branch");
        }
        if !round.child_counts.contains_key(&branch.attempt_id) {
            return invalid("measured branch absent from run tree");
        }
        if !branch.quality.is_finite()
            || !branch.expected_gain.is_finite()
            || branch.expected_gain < 0.0
        {
            return invalid("invalid branch measurement");
        }
        if let ParentRanking::InformationGain(gains) = round.ranking
            && !gains
                .get(&branch.attempt_id)
                .is_some_and(|gain| gain.is_finite() && *gain >= 0.0)
        {
            return invalid("information gain missing or invalid for a branch");
        }
    }
    let best_quality = round
        .branches
        .iter()
        .map(|branch| branch.quality)
        .fold(f64::NEG_INFINITY, f64::max);
    let best_gain = round
        .branches
        .iter()
        .map(|branch| branch.expected_gain)
        .fold(0.0_f64, f64::max);
    if round.oracle == OracleSignal::GoalMet {
        return Ok(SelectionDecision::StoppedOracle);
    }
    if !round.budget_available {
        return Ok(SelectionDecision::PausedBudget);
    }
    let previous_below = round
        .prior_best_gains
        .iter()
        .rev()
        .take_while(|gain| **gain < policy.expected_gain_floor)
        .count();
    if best_gain < policy.expected_gain_floor && previous_below >= policy.plateau_rounds - 1 {
        return Ok(if policy.escalate_plateau {
            SelectionDecision::EscalatePlateau
        } else {
            SelectionDecision::StoppedPlateau
        });
    }
    let mut previous_best = best_quality;
    let stagnant = round
        .prior_best_qualities
        .iter()
        .rev()
        .take_while(|quality| {
            let no_improvement = previous_best <= **quality;
            previous_best = **quality;
            no_improvement
        })
        .count()
        >= policy.stagnation_rounds;
    let top_id = round
        .branches
        .iter()
        .filter(|branch| branch.quality == best_quality)
        .map(|branch| branch.attempt_id.as_str())
        .min()
        .ok_or(SelectionRefusal::Invalid("no top branch"))?;
    let alternate_exists = round
        .branches
        .iter()
        .any(|branch| branch.attempt_id != top_id);
    let children = |branch: &MeasuredBranch| round.child_counts[&branch.attempt_id];
    let parent = round
        .branches
        .iter()
        .filter(|branch| {
            !stagnant
                || policy.stagnation_action == StagnationAction::Formula
                || !alternate_exists
                || branch.attempt_id != top_id
        })
        .max_by(|a, b| {
            let gain_order = match round.ranking {
                ParentRanking::Formula => std::cmp::Ordering::Equal,
                ParentRanking::InformationGain(gains) => {
                    gains[&a.attempt_id].total_cmp(&gains[&b.attempt_id])
                }
            };
            // In log space: a finite negative quality can make the sigmoid underflow, and the order must stay exact.
            let log_weight = |branch: &MeasuredBranch| {
                log_sigmoid(branch.quality) - (1.0 + children(branch) as f64).ln()
            };
            gain_order
                .then_with(|| log_weight(a).total_cmp(&log_weight(b)))
                .then_with(|| {
                    if a.quality == b.quality {
                        children(b).cmp(&children(a))
                    } else if children(a) == children(b) {
                        a.quality.total_cmp(&b.quality)
                    } else {
                        std::cmp::Ordering::Equal
                    }
                })
                .then_with(|| b.attempt_id.cmp(&a.attempt_id))
        })
        .ok_or(SelectionRefusal::Invalid("no selectable branch"))?;
    Ok(SelectionDecision::Fork {
        parent_id: parent.attempt_id.clone(),
        stagnation: stagnant,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(parents: &[u8], reward: Option<f64>) -> TreeNode {
        TreeNode {
            parents: parents.iter().map(|n| [*n; 16]).collect(),
            search_reward: reward,
            knob_reliability: None,
            invalid: false,
        }
    }

    #[test]
    fn a_buggy_node_is_a_failure_for_itself_and_each_ancestor() {
        let mut nodes = BTreeMap::from([
            ([0; 16], node(&[], Some(0.5))),
            ([1; 16], node(&[0], Some(0.9))),
            ([2; 16], node(&[1], None)),
        ]);
        nodes.get_mut(&[2; 16]).unwrap().invalid = true;
        let beliefs = branch_beliefs(&nodes, [0; 16], [0; 16], &[])
            .unwrap()
            .unwrap();
        let root = beliefs[&[0; 16]];
        assert_eq!(
            (root.alpha, root.beta),
            (2.0, 2.0),
            "one win and one failure over the uniform prior"
        );
        assert!(beliefs[&[2; 16]].p_beat < beliefs[&[1; 16]].p_beat);
        assert!(
            branch_beliefs(&nodes, [0; 16], [2; 16], &[])
                .unwrap()
                .is_none(),
            "an unmeasured incumbent gives no belief"
        );
    }

    #[test]
    fn the_first_rung_of_the_ladder_seeds_the_root_and_a_repeated_rung_is_refused() {
        let seed = |rung, alpha| PriorSeed {
            rung,
            alpha,
            beta: 1.0,
            source_ref: "receipt-1".into(),
        };
        let nodes = BTreeMap::from([([0; 16], node(&[], Some(0.5)))]);
        let beliefs = branch_beliefs(
            &nodes,
            [0; 16],
            [0; 16],
            &[seed(PriorRung::Global, 9.0), seed(PriorRung::User, 3.0)],
        );
        assert_eq!(beliefs.unwrap().unwrap()[&[0; 16]].alpha, 3.0);
        assert_eq!(
            validate_ladder(&[seed(PriorRung::User, 3.0), seed(PriorRung::User, 2.0)]),
            Err(SelectionRefusal::LadderInvalid)
        );
    }

    #[test]
    fn a_lineage_past_its_ceiling_is_refused() {
        let mut nodes = BTreeMap::new();
        let id = |n: usize| {
            let mut key = [0; 16];
            key[..8].copy_from_slice(&(n as u64).to_le_bytes());
            key
        };
        nodes.insert(id(0), node(&[], Some(0.5)));
        for n in 1..=LINEAGE_MAX {
            nodes.insert(
                id(n),
                TreeNode {
                    parents: vec![id(n - 1)],
                    ..node(&[], Some(0.1))
                },
            );
        }
        assert_eq!(
            branch_beliefs(&nodes, id(0), id(0), &[]),
            Err(SelectionRefusal::OverCeiling("LINEAGE_MAX"))
        );
    }

    #[test]
    fn information_gain_shrinks_as_evidence_grows() {
        assert!(information_gain(1.0, 1.0) > information_gain(10.0, 10.0));
        assert!(information_gain(10.0, 10.0) > information_gain(100.0, 100.0));
        assert!(information_gain(1.0, 1.0) >= 0.0);
        assert!(
            benchmark_won(30, MIN_SELECTION_BENCHMARK_CASES, 0.5, 0.51)
                && !benchmark_won(29, MIN_SELECTION_BENCHMARK_CASES, 0.5, 0.9)
                && !benchmark_won(30, MIN_SELECTION_BENCHMARK_CASES, 0.5, 0.5)
        );
    }

    fn policy() -> SelectionPolicy {
        SelectionPolicy {
            expected_gain_floor: 0.1,
            plateau_rounds: 2,
            stagnation_rounds: 2,
            stagnation_action: StagnationAction::Diversify,
            escalate_plateau: false,
        }
    }

    fn branch(id: &str, quality: f64, expected_gain: f64) -> MeasuredBranch {
        MeasuredBranch {
            attempt_id: id.into(),
            quality,
            expected_gain,
        }
    }

    #[test]
    fn the_formula_prefers_quality_over_crowded_parents_and_an_oracle_stops_first() {
        let counts = BTreeMap::from([("a".to_owned(), 5), ("b".to_owned(), 0)]);
        let branches = [branch("a", 0.6, 0.5), branch("b", 0.5, 0.5)];
        let round = SelectionRound {
            child_counts: &counts,
            branches: &branches,
            prior_best_qualities: &[],
            prior_best_gains: &[],
            budget_available: true,
            oracle: OracleSignal::NoSignal,
            ranking: &ParentRanking::Formula,
        };
        assert_eq!(
            decide_experiment(policy(), round),
            Ok(SelectionDecision::Fork {
                parent_id: "b".into(),
                stagnation: false
            })
        );
        assert_eq!(
            decide_experiment(
                policy(),
                SelectionRound {
                    oracle: OracleSignal::GoalMet,
                    budget_available: false,
                    ..round
                }
            ),
            Ok(SelectionDecision::StoppedOracle)
        );
        assert_eq!(
            decide_experiment(
                policy(),
                SelectionRound {
                    budget_available: false,
                    ..round
                }
            ),
            Ok(SelectionDecision::PausedBudget)
        );
    }

    #[test]
    fn a_plateau_stops_or_escalates_and_a_stagnant_top_forks_elsewhere() {
        let counts = BTreeMap::from([("a".to_owned(), 0), ("b".to_owned(), 0)]);
        let low = [branch("a", 0.9, 0.01), branch("b", 0.1, 0.01)];
        let round = SelectionRound {
            child_counts: &counts,
            branches: &low,
            prior_best_qualities: &[],
            prior_best_gains: &[0.05],
            budget_available: true,
            oracle: OracleSignal::NoSignal,
            ranking: &ParentRanking::Formula,
        };
        assert_eq!(
            decide_experiment(policy(), round),
            Ok(SelectionDecision::StoppedPlateau)
        );
        let escalate = SelectionPolicy {
            escalate_plateau: true,
            ..policy()
        };
        assert_eq!(
            decide_experiment(escalate, round),
            Ok(SelectionDecision::EscalatePlateau)
        );
        let busy = [branch("a", 0.9, 0.5), branch("b", 0.1, 0.5)];
        let stagnant = SelectionRound {
            branches: &busy,
            prior_best_qualities: &[0.9, 0.9],
            prior_best_gains: &[],
            ..round
        };
        assert_eq!(
            decide_experiment(policy(), stagnant),
            Ok(SelectionDecision::Fork {
                parent_id: "b".into(),
                stagnation: true
            })
        );
    }

    #[test]
    fn ungrounded_evidence_is_refused_before_a_choice() {
        let counts = BTreeMap::from([("a".to_owned(), 0)]);
        let branches = [branch("z", 0.5, 0.5)];
        let round = SelectionRound {
            child_counts: &counts,
            branches: &branches,
            prior_best_qualities: &[],
            prior_best_gains: &[],
            budget_available: true,
            oracle: OracleSignal::NoSignal,
            ranking: &ParentRanking::InformationGain(BTreeMap::new()),
        };
        assert_eq!(
            decide_experiment(policy(), round),
            Err(SelectionRefusal::Invalid(
                "measured branch absent from run tree"
            ))
        );
    }
}
