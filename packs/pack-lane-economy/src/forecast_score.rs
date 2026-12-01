// PORTED FROM crates/oneiron/src/experiment_arm/score.rs @ fc850abbb26
//! How well each declared runner model's rung forecasts came true on one lane (`lane.forecast.score`). A forecast
//! resolves when its rung's outcome is written: 1 for a pass, 0 for a fail. A rung that is open, waiting for review
//! or held keeps it pending. A rung closed invalid, or left open by an arm that closed (a withdrawal), leaves it
//! unresolved for good: counted, never scored. Once `lane.forecast.score_after` forecasts have resolved, the row
//! carries the Brier score and ten calibration bins. Forecasts never move an allowance.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The calibration bins: one for each tenth of `pass_per_mille`.
pub const CALIBRATION_BINS: usize = 10;
/// The width of one calibration bin, in thousandths.
const BIN_PER_MILLE: u16 = 100;

/// What became of one forecast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution {
    /// The rung's outcome is written: passed or not.
    Resolved(bool),
    /// The rung has no outcome yet.
    Pending,
    /// The rung closed with no outcome: never scored.
    Invalid,
}

/// The resolution of a forecast on a rung with `outcome`, closed invalid or not, on an arm open or not.
pub fn resolution_of(outcome: Option<bool>, rung_closed_invalid: bool, arm_open: bool) -> Resolution {
    match outcome {
        Some(passed) => Resolution::Resolved(passed),
        None if rung_closed_invalid || !arm_open => Resolution::Invalid,
        None => Resolution::Pending,
    }
}

/// One forecast as the score reads it.
#[derive(Debug, Clone, Copy)]
pub struct ForecastSeen<'a> {
    /// The runner's model as the arm declares it: a claim, never attested.
    pub model: &'a str,
    pub pass_per_mille: u16,
    pub resolution: Resolution,
}

/// One declared runner model's forecasts on one lane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForecastScoreRow {
    pub model: String,
    pub resolved: u32,
    pub pending: u32,
    pub invalid: u32,
    /// The resolved forecasts the lane wants before it scores (`lane.forecast.score_after`).
    pub needed: u32,
    /// `None` while fewer than `needed` (or no) forecasts have resolved.
    pub score: Option<ForecastScore>,
}

/// The score of a set of resolved forecasts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForecastScore {
    /// The mean of `(p - outcome)^2` with `p = pass_per_mille / 1000`, in millionths, rounded down: 0 is perfect,
    /// 250,000 a constant one half, 1,000,000 always certain and always wrong.
    pub brier_per_million: u64,
    /// [`CALIBRATION_BINS`] bins in rising order of `pass_per_mille`.
    pub bins: Vec<CalibrationBin>,
}

/// The resolved forecasts whose `pass_per_mille` falls in one bin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalibrationBin {
    /// The bin holds `from_per_mille` up to 99 more; the last bin also holds 1,000.
    pub from_per_mille: u16,
    pub forecasts: u32,
    pub passed: u32,
}

#[derive(Default)]
struct Tally {
    pending: u32,
    invalid: u32,
    resolved: Vec<(u16, bool)>,
}

/// The score rows of one lane's forecasts, one for each declared runner model in model order, scored once
/// `score_after` forecasts have resolved.
pub fn forecast_scores<'a>(forecasts: impl IntoIterator<Item = ForecastSeen<'a>>, score_after: u32) -> Vec<ForecastScoreRow> {
    let mut tallies: BTreeMap<&str, Tally> = BTreeMap::new();
    for forecast in forecasts {
        let tally = tallies.entry(forecast.model).or_default();
        match forecast.resolution {
            Resolution::Resolved(passed) => tally.resolved.push((forecast.pass_per_mille, passed)),
            Resolution::Pending => tally.pending = tally.pending.saturating_add(1),
            Resolution::Invalid => tally.invalid = tally.invalid.saturating_add(1),
        }
    }
    tallies
        .into_iter()
        .map(|(model, tally)| {
            let resolved = u32::try_from(tally.resolved.len()).unwrap_or(u32::MAX);
            ForecastScoreRow {
                model: model.to_owned(),
                resolved,
                pending: tally.pending,
                invalid: tally.invalid,
                needed: score_after,
                score: (resolved > 0 && resolved >= score_after).then(|| score(&tally.resolved)),
            }
        })
        .collect()
}

/// The Brier score and calibration bins of `resolved`, which is not empty.
fn score(resolved: &[(u16, bool)]) -> ForecastScore {
    let mut bins: Vec<CalibrationBin> = (0..CALIBRATION_BINS as u16)
        .map(|index| CalibrationBin { from_per_mille: index * BIN_PER_MILLE, forecasts: 0, passed: 0 })
        .collect();
    let mut squared_sum: u64 = 0;
    for &(pass_per_mille, passed) in resolved {
        let error = u64::from(pass_per_mille).abs_diff(if passed { 1_000 } else { 0 });
        squared_sum = squared_sum.saturating_add(error * error);
        let bin = &mut bins[usize::from(pass_per_mille / BIN_PER_MILLE).min(CALIBRATION_BINS - 1)];
        bin.forecasts += 1;
        bin.passed += u32::from(passed);
    }
    ForecastScore { brier_per_million: squared_sum / resolved.len() as u64, bins }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(model: &str, pass_per_mille: u16, resolution: Resolution) -> ForecastSeen<'_> {
        ForecastSeen { model, pass_per_mille, resolution }
    }

    #[test]
    fn a_score_waits_for_enough_resolved_forecasts() {
        let rows = forecast_scores([seen("a", 500, Resolution::Resolved(true)), seen("a", 500, Resolution::Pending)], 2);
        assert_eq!((rows[0].resolved, rows[0].pending, rows[0].score.clone()), (1, 1, None));
        assert!(forecast_scores([seen("a", 500, Resolution::Invalid)], 0)[0].score.is_none(), "none resolved, none scored");
    }

    #[test]
    fn brier_and_bins_count_in_whole_numbers() {
        let forecasts = [
            seen("b", 1_000, Resolution::Resolved(false)),
            seen("b", 1_000, Resolution::Resolved(true)),
            seen("a", 500, Resolution::Resolved(true)),
            seen("a", 500, Resolution::Resolved(false)),
        ];
        let rows = forecast_scores(forecasts, 1);
        assert_eq!(rows.iter().map(|row| row.model.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        let half = rows[0].score.clone().unwrap();
        assert_eq!(half.brier_per_million, 250_000);
        assert_eq!((half.bins[5].forecasts, half.bins[5].passed), (2, 1));
        let sure = rows[1].score.clone().unwrap();
        assert_eq!(sure.brier_per_million, 500_000);
        assert_eq!(sure.bins[9].forecasts, 2, "the last bin holds 1,000");
    }

    #[test]
    fn a_closed_arm_or_an_invalid_rung_leaves_a_forecast_unresolved_for_good() {
        assert_eq!(resolution_of(None, true, true), Resolution::Invalid);
        assert_eq!(resolution_of(None, false, false), Resolution::Invalid);
        assert_eq!(resolution_of(None, false, true), Resolution::Pending);
        assert_eq!(resolution_of(Some(false), false, false), Resolution::Resolved(false));
    }
}
