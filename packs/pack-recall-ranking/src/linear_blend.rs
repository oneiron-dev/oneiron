// PORTED FROM crates/oneiron-retrieval/src/fusion.rs @ fc850abbb26
// lines 40 to 175 (the candidates and their channel relevance), 226 to 300 (the linear-log blend and the narrowing
// of its scores) and 340 to 430 (the normalized columns, the canonical order, z and spread); the seed weights of
// crates/oneiron-contracts/src/retrieval_telemetry.rs lines 68 to 86; cases: fusion/tests.rs lines 1 to 158.
//! The blend of every index read's ranked list into one score. Each list is z-scored against its own top rows (the
//! fusion length), so lists on different scales add up; a candidate a list did not return takes that list's lowest
//! z. The relevance sum and four modulators (recency, salience, confidence, gravity), each `ln(1+x)` and
//! z-normalized over the candidates, are weighted and summed in log space, then `exp`; the read-side decay (the
//! access factor) is a surfacing multiplier applied ONCE, after the blend, never a fifth signal.

use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};
use std::hash::Hash;

/// The ceiling of a blend score: finite, with headroom for the multipliers after the blend.
pub const BLEND_SCORE_CEILING: f32 = 1.0e18;

/// The weights of the blend (the Setting `recall.blend.w`, in thousandths).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlendWeights {
    pub recency: f32,
    pub salience: f32,
    pub confidence: f32,
    pub gravity: f32,
    pub relevance: f32,
}

impl BlendWeights {
    /// The five seed weights.
    pub const fn seed() -> Self {
        Self { recency: 0.175, salience: 0.15, confidence: 0.10, gravity: 0.075, relevance: 0.50 }
    }
}

/// One candidate's blend inputs; the body fills the modulators after `candidates_from_ranked_lists`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlendInput<I> {
    pub id: I,
    /// The sum over every list of the candidate's z in that list (the list's lowest z where it is missing).
    pub relevance: f64,
    pub recency: f64,
    pub salience: f32,
    pub confidence: f32,
    pub gravity: f32,
    /// The read-side multiplier in `[0, 1]`; 1 for a row no decay classifies.
    pub access_factor: f32,
}

/// The union of every list's candidates, in id order, each with its channel relevance and neutral modulators.
/// `sparse` names lists scored as a list of `list_length` whose other places are non-hits at 0.
pub fn candidates_from_ranked_lists<I: Copy + Ord + Hash>(lists: &[Vec<(I, f32)>], sparse: &[usize], list_length: usize) -> Vec<BlendInput<I>> {
    candidates_from_weighted_lists(lists, &[], sparse, list_length)
}

/// [`candidates_from_ranked_lists`], where each z of a list counts for the list's weight in the relevance sum; a list
/// `weights` does not reach counts for 1.
pub fn candidates_from_weighted_lists<I: Copy + Ord + Hash>(lists: &[Vec<(I, f32)>], weights: &[f64], sparse: &[usize], list_length: usize) -> Vec<BlendInput<I>> {
    let candidates: BTreeSet<I> = lists.iter().flatten().map(|(id, _)| *id).collect();
    let weight_of = |index: usize| weights.get(index).copied().unwrap_or(1.0);
    let channels: Vec<(HashMap<I, f64>, f64, f64)> = lists
        .iter()
        .enumerate()
        .filter(|(_, list)| !list.is_empty())
        .map(|(index, list)| {
            let mut by_id = HashMap::<I, f64>::new();
            for (id, score) in list {
                let slot = by_id.entry(*id).or_insert(f64::from(*score));
                *slot = slot.max(f64::from(*score));
            }
            if sparse.contains(&index) {
                // The best hits, then non-hits at 0, to exactly the fusion length; a pool of equal hits alone keeps
                // them at z 0 and a non-hit below, on the spread one more place, a non-hit, would give it.
                let mut pool: Vec<f64> = by_id.values().copied().collect();
                pool.sort_unstable_by(|left, right| right.total_cmp(left));
                pool.resize(list_length, 0.0);
                let scale = spread(&pool).or_else(|| {
                    let top = *pool.first().filter(|top| **top > 0.0)?;
                    pool.push(0.0);
                    Some((top, spread(&pool)?.1))
                });
                let z = |score: f64| scale.map_or(0.0, |(mean, stddev)| (score - mean) / stddev);
                by_id.values_mut().for_each(|value| *value = z(*value));
                return (by_id, z(0.0), weight_of(index));
            }
            let mut scores: Vec<f64> = list.iter().map(|(_, score)| f64::from(*score)).collect();
            scores.sort_unstable_by(|left, right| right.total_cmp(left));
            let window = &scores[..scores.len().min(list_length)];
            // A window whose scores are all equal carries no scale: its rows stay at z 0 and weaker rows past it
            // fall below on the whole list's spread. A list flat throughout stays neutral.
            let scale = spread(window).or_else(|| Some((*window.first()?, spread(&scores)?.1)));
            let z = |score: f64| scale.map_or(0.0, |(mean, stddev)| (score - mean) / stddev);
            let floor = list.iter().map(|(_, score)| z(f64::from(*score))).fold(f64::INFINITY, f64::min);
            by_id.values_mut().for_each(|value| *value = z(*value));
            (by_id, floor, weight_of(index))
        })
        .collect();
    candidates
        .into_iter()
        .map(|id| BlendInput {
            id,
            relevance: channels.iter().map(|(by_id, floor, weight)| weight * by_id.get(&id).copied().unwrap_or(*floor)).sum(),
            recency: 0.0,
            salience: 0.0,
            confidence: 0.0,
            gravity: 0.0,
            access_factor: 1.0,
        })
        .collect()
}

/// The blend: each candidate's score, best first, ties by id, narrowed to `f32` without losing the order.
pub fn linear_log_blend<I: Copy + Ord>(inputs: &[BlendInput<I>], weights: BlendWeights) -> Vec<(I, f32)> {
    let mut inputs = inputs.to_vec();
    inputs.sort_by(compare_inputs);
    let column = |value: &dyn Fn(&BlendInput<I>) -> f64| z_normalized(inputs.iter().map(|input| value(input).ln_1p()).collect());
    let recency = column(&|input| input.recency);
    let salience = column(&|input| f64::from(input.salience));
    let confidence = column(&|input| f64::from(input.confidence));
    let gravity = column(&|input| f64::from(input.gravity));
    let scores = inputs
        .iter()
        .enumerate()
        .map(|(index, input)| {
            if input.access_factor <= 0.0 {
                return (input.id, 0.0);
            }
            let log_score = f64::from(weights.relevance) * input.relevance
                + f64::from(weights.recency) * recency[index]
                + f64::from(weights.salience) * salience[index]
                + f64::from(weights.confidence) * confidence[index]
                + f64::from(weights.gravity) * gravity[index];
            let wide = log_score.exp() * f64::from(input.access_factor);
            // Reject NaN before sorting. Positive overflow still narrows to the ceiling.
            (input.id, if wide.is_nan() { 0.0 } else { wide })
        })
        .collect();
    narrow_scores_desc(scores)
}

/// Best first, ties by id; a strictly lower `f64` stays strictly below its predecessor in `f32`, an exact tie stays
/// a tie for the id to order, and no score passes `BLEND_SCORE_CEILING`.
fn narrow_scores_desc<I: Copy + Ord>(mut scores: Vec<(I, f64)>) -> Vec<(I, f32)> {
    scores.sort_unstable_by(|(left_id, left), (right_id, right)| right.total_cmp(left).then_with(|| left_id.cmp(right_id)));
    let mut narrowed = Vec::with_capacity(scores.len());
    let mut previous: Option<(f64, f32)> = None;
    for (id, wide) in scores {
        let capped = (wide as f32).min(BLEND_SCORE_CEILING);
        let score = match previous {
            Some((previous_wide, previous_score)) if wide == previous_wide => previous_score,
            Some((_, previous_score)) => capped.min(previous_score.next_down().max(0.0)),
            None => capped,
        };
        previous = Some((wide, score));
        narrowed.push((id, score));
    }
    narrowed
}

fn compare_inputs<I: Ord>(a: &BlendInput<I>, b: &BlendInput<I>) -> Ordering {
    a.id.cmp(&b.id)
        .then_with(|| a.relevance.total_cmp(&b.relevance))
        .then_with(|| a.recency.total_cmp(&b.recency))
        .then_with(|| a.salience.total_cmp(&b.salience))
        .then_with(|| a.confidence.total_cmp(&b.confidence))
        .then_with(|| a.gravity.total_cmp(&b.gravity))
}

fn z_normalized(values: Vec<f64>) -> Vec<f64> {
    match spread(&values) {
        Some((mean, stddev)) => values.iter().map(|value| (value - mean) / stddev).collect(),
        None => vec![0.0; values.len()],
    }
}

/// The mean and standard deviation; `None` for one value or values that do not spread (every z is then 0).
fn spread(values: &[f64]) -> Option<(f64, f64)> {
    if values.len() <= 1 {
        return None;
    }
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    let variance = values.iter().map(|value| (value - mean) * (value - mean)).sum::<f64>() / values.len() as f64;
    let stddev = variance.sqrt();
    (stddev > f64::EPSILON).then_some((mean, stddev))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const LENGTH: usize = 80;

    fn relevance_of(inputs: &[BlendInput<u16>], id: u16) -> f64 {
        inputs.iter().find(|input| input.id == id).expect("a candidate").relevance
    }

    #[test]
    fn channel_relevance_orders_candidates_the_four_signals_tie() {
        let inputs = candidates_from_ranked_lists(&[vec![(7, 47.3), (1, 6.6), (3, 5.5)]], &[], LENGTH);
        let ranked = linear_log_blend(&inputs, BlendWeights::seed());
        assert_eq!(ranked.iter().map(|(id, _)| *id).collect::<Vec<u16>>(), vec![7, 1, 3], "relevance, not the id, orders tied modulators");
        assert!(ranked[0].1 > ranked[1].1 && ranked[1].1 > ranked[2].1);
    }

    #[test]
    fn an_overflowing_blend_cannot_revive_an_expired_claim() {
        let hits = vec![(1, 2.0), (2, 2.0), (3, 1.0)];
        let mut inputs = candidates_from_ranked_lists(&[hits], &[], LENGTH);
        inputs[0].access_factor = 0.0;
        inputs[2].relevance = f64::NAN;
        let weights = BlendWeights {
            relevance: 2_000.0,
            ..BlendWeights::seed()
        };
        let ranked = linear_log_blend(&inputs, weights);
        assert_eq!(ranked[0], (2, BLEND_SCORE_CEILING), "only the live hit");
        assert_eq!(ranked[1], (1, 0.0), "no access");
        assert_eq!(ranked[2].1, 0.0, "an invalid score cannot reach the ceiling");
    }

    #[test]
    fn a_full_sparse_list_of_equal_hits_keeps_a_non_hit_below() {
        let hits: Vec<(u16, f32)> = (1..=LENGTH as u16).map(|rank| (rank, 1.0)).collect();
        let mut text = hits.clone();
        text.push((0, 1.0));
        let inputs = candidates_from_ranked_lists(&[hits, text], &[0], LENGTH);
        assert!(relevance_of(&inputs, 0) < relevance_of(&inputs, 1));
    }

    /// A list counts for its weight: twice the weight of one is that list handed in twice, and weight 0 is no list.
    #[test]
    fn a_list_counts_for_its_weight() {
        let words = vec![(1_u16, 9.0), (2, 4.0), (3, 2.0)];
        let vector = vec![(1_u16, 0.2), (2, 0.9), (3, 0.4)];
        let both = [words.clone(), vector.clone()];
        let of = |weights: &[f64]| candidates_from_weighted_lists(&both, weights, &[], LENGTH);
        let plain = |lists: &[Vec<(u16, f32)>]| candidates_from_ranked_lists(lists, &[], LENGTH);
        assert_eq!(of(&[1.0, 1.0]), plain(&both));
        let twice = plain(&[words.clone(), vector.clone(), vector]);
        let alone = plain(&[words]);
        for (weights, same_as) in [([1.0, 2.0], twice), ([1.0, 0.0], alone)] {
            let weighted = of(&weights);
            for id in 1..=3 {
                let apart = relevance_of(&weighted, id) - relevance_of(&same_as, id);
                assert!(apart.abs() < 1e-12, "row {id} at {weights:?}");
            }
        }
    }

    proptest! {
        /// Whatever the lists, the blend is best first, strictly ordered where the wide scores differ, finite, and
        /// independent of the order its inputs came in.
        #[test]
        fn the_blend_is_ordered_finite_and_independent_of_input_order(
            list in proptest::collection::vec((0_u16..64, 0.0_f32..100.0), 1..40),
            recency in proptest::collection::vec(0.0_f64..1.0, 64),
        ) {
            let mut inputs = candidates_from_ranked_lists(&[list], &[], LENGTH);
            for input in &mut inputs {
                input.recency = recency[usize::from(input.id)];
            }
            let ranked = linear_log_blend(&inputs, BlendWeights::seed());
            prop_assert!(ranked.windows(2).all(|pair| pair[0].1 >= pair[1].1));
            prop_assert!(ranked.iter().all(|(_, score)| score.is_finite() && *score <= BLEND_SCORE_CEILING));
            inputs.reverse();
            prop_assert_eq!(linear_log_blend(&inputs, BlendWeights::seed()), ranked);
        }
    }
}
