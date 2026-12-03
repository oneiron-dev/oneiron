// PORTED FROM crates/oneiron-base/src/learning_ranking.rs @ fc850abbb26
//! The shared estimate ranking of the old engine (`crates/oneiron-base/src/learning_ranking.rs` whole, and the Beta
//! arm of `learning_estimate.rs`: `fold_value`, `mean`, `ucb_bonus`; `crates/oneiron-contracts/src/posterior.rs`:
//! `beta_std_dev`): every choice's mean plus its exploration bonus over the set's own runs, highest first, ties by
//! the choice's key so that the same rows rank alike. The learned choices (the old team folder's
//! `choice_learning.rs`: `ranked`, `estimate`) and the planner card rank by it.

use crate::learned_rates::beta_mean;

/// A Beta parameter is never below this (the old `MIN_BETA_PARAMETER`).
const MIN_BETA_PARAMETER: f64 = 1e-6;

/// One choice with the faded outcomes of its own finished runs (fractions count as they are).
#[derive(Clone, Debug, PartialEq)]
pub struct ChoiceRecord {
    pub key: String,
    pub wins: f64,
    pub losses: f64,
}

/// One ranked choice: its own runs, the mean of its estimate, and the score it is ranked by.
#[derive(Clone, Debug, PartialEq)]
pub struct RankedChoice {
    pub key: String,
    pub runs: f64,
    pub mean: f64,
    pub score: f64,
}

/// A Beta's standard deviation, written through the mean so that tiny and huge parameters keep it.
fn beta_std_dev(alpha: f64, beta: f64) -> f64 {
    let mean = beta_mean(alpha, beta);
    (mean * (1.0 - mean) / (alpha + beta + 1.0)).sqrt()
}

/// The choices ranked by `mean + bonus`. The prior enters every choice at its weight: `prior_runs` runs at
/// `prior_mean` (the shipped prior of the old code is 2 runs at one half). The bonus is the exploration factor
/// times the estimate's deviation times `sqrt(2 ln n)`, `n` the set's own runs rounded up and at least one, so a
/// set with no record still explores. A borrowed prior adds weight to its choice's estimate, never own runs.
pub fn rank_by_estimate(records: &[ChoiceRecord], prior_runs: f64, prior_mean: f64, exploration: f64) -> Vec<RankedChoice> {
    let own: f64 = records.iter().map(|record| record.wins + record.losses).sum();
    let total = if own.is_finite() { own.ceil().max(1.0) } else { 1.0 };
    let mut ranked: Vec<RankedChoice> = records
        .iter()
        .map(|record| {
            let alpha = (prior_mean * prior_runs + record.wins).max(MIN_BETA_PARAMETER);
            let beta = ((1.0 - prior_mean) * prior_runs + record.losses).max(MIN_BETA_PARAMETER);
            let mean = beta_mean(alpha, beta);
            let bonus = exploration * beta_std_dev(alpha, beta) * (2.0 * total.ln()).max(0.0).sqrt();
            RankedChoice { key: record.key.clone(), runs: record.wins + record.losses, mean, score: mean + bonus }
        })
        .collect();
    ranked.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.key.cmp(&b.key)));
    ranked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(key: &str, wins: f64, losses: f64) -> ChoiceRecord {
        ChoiceRecord { key: key.into(), wins, losses }
    }

    #[test]
    fn a_set_with_no_record_ranks_by_key_and_still_scores_the_prior() {
        let ranked = rank_by_estimate(&[record("vote", 0.0, 0.0), record("solo", 0.0, 0.0)], 2.0, 0.5, 0.25);
        assert_eq!(ranked.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["solo", "vote"]);
        // One run in total: ln 1 = 0, so no bonus, and the mean is the prior's.
        assert!(ranked.iter().all(|r| (r.score - 0.5).abs() < 1e-12 && r.runs == 0.0));
    }

    #[test]
    fn a_choice_with_little_record_gets_the_larger_bonus_and_the_better_mean_still_wins() {
        let ranked = rank_by_estimate(&[record("committee", 1.0, 0.0), record("solo", 40.0, 10.0), record("vote", 5.0, 45.0)], 2.0, 0.5, 0.25);
        let by = |key: &str| ranked.iter().find(|r| r.key == key).expect("ranked").clone();
        assert!(by("committee").score - by("committee").mean > by("solo").score - by("solo").mean, "less record, more bonus");
        assert_eq!(ranked.last().map(|r| r.key.as_str()), Some("vote"), "a poor record with much evidence ranks last");
        assert!(by("solo").mean > 0.75 && by("vote").mean < 0.15);
    }

    proptest::proptest! {
        /// The same records in any order rank alike, and no score is below its mean.
        #[test]
        fn the_ranking_does_not_hang_on_the_order_of_arrival(cells in proptest::collection::vec((0u8..6, 0u32..50, 0u32..50), 0..6)) {
            let mut records: Vec<ChoiceRecord> = Vec::new();
            for (key, wins, losses) in cells {
                let key = format!("k{key}");
                if records.iter().all(|r| r.key != key) {
                    records.push(record(&key, f64::from(wins), f64::from(losses)));
                }
            }
            let forward = rank_by_estimate(&records, 2.0, 0.5, 0.25);
            records.reverse();
            proptest::prop_assert_eq!(&forward, &rank_by_estimate(&records, 2.0, 0.5, 0.25));
            proptest::prop_assert!(forward.iter().all(|r| r.score >= r.mean));
        }
    }
}
