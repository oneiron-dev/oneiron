//! Scoring a role's result from the scorer's margins (ported from old
//! `crates/oneiron-server/src/ai_host/training_pack/role_evaluation.rs`): one finite margin for each row of a part,
//! naming that row's bytes; preference accuracy counts a positive margin as the chosen side ranked first (zero is a
//! miss) with the mean margin beside it; a probability seat gets a temperature fitted on the TRAINING margins only,
//! then Brier and ECE on the held-out margins, each pair counted in both orders. "Passed" is the plan's authored
//! criterion, never the scorer's word. The spawn of the scorer and its score folder are dropped: the scorer is an
//! order of `gpu-jobs` (`train.test`, not built yet).

use crate::calibration;

/// The plan's criterion. No quality floor is implicit; an authored recipe may ask one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Criterion {
    pub minimum_accuracy: Option<f64>,
}

impl Criterion {
    /// A floor that is not a finite number in 0..=1 is refused (old `from_settings`).
    pub fn new(minimum_accuracy: Option<f64>) -> Result<Criterion, String> {
        if minimum_accuracy.is_some_and(|m| !(m.is_finite() && (0.0..=1.0).contains(&m))) {
            return Err("minimum_accuracy must be a finite number in 0..=1".into());
        }
        Ok(Criterion { minimum_accuracy })
    }

    pub fn passed(&self, accuracy: f64) -> bool {
        self.minimum_accuracy.is_none_or(|minimum| accuracy >= minimum)
    }
}

/// One margin as the scorer read it: the hash of the row's exact bytes it names, and the margin.
#[derive(Clone, Debug, PartialEq)]
pub struct MarginRead {
    pub row: [u8; 32],
    pub margin: f64,
}

/// The margins of one part in its row order: exactly one finite margin for each row, naming that row (old
/// `split_margins`); anything else is not this score.
pub fn part_margins(read: &[MarginRead], rows: &[[u8; 32]]) -> Result<Vec<f64>, String> {
    if read.len() != rows.len() {
        return Err("the scorer's margins are not this part's: another count".into());
    }
    read.iter().zip(rows).map(|(m, row)| if &m.row == row && m.margin.is_finite() { Ok(m.margin) } else { Err("the scorer's margins are not this part's".into()) }).collect()
}

/// Each margin as a binary case in both orders (old `both_orders`).
pub fn both_orders(margins: &[f64]) -> Vec<([f64; 2], bool)> {
    margins.iter().flat_map(|&margin| [([0.0, margin], true), ([0.0, -margin], false)]).collect()
}

/// A role's score from its margins.
#[derive(Clone, Debug, PartialEq)]
pub struct RoleScore {
    pub accuracy: f64,
    pub mean_margin: f64,
    pub passed: bool,
    /// For a probability seat: the temperature fitted on the training margins, then Brier and ECE on the held-out.
    pub calibration: Option<(f64, f64, f64)>,
}

/// Scores the held-out margins; `training` is read only for a probability seat's temperature. No held-out margin,
/// or margins whose sum is not finite: nothing to score.
pub fn role_score(training: &[f64], held_out: &[f64], criterion: Criterion, probability_seat: bool) -> Option<RoleScore> {
    if held_out.is_empty() {
        return None;
    }
    let n = held_out.len() as f64;
    let accuracy = held_out.iter().filter(|m| **m > 0.0).count() as f64 / n;
    let mean_margin = held_out.iter().sum::<f64>() / n;
    // Old `role_evaluation.rs` lines 578 to 591: margins whose sum overflows are refused, each finite or not.
    if !mean_margin.is_finite() {
        return None;
    }
    let calibration = (probability_seat && !training.is_empty()).then(|| {
        let fit = calibration::fit(&both_orders(training));
        let probabilities: Vec<(f64, bool)> = both_orders(held_out).into_iter().map(|(l, y)| (calibration::yes_probability(l, fit.temperature), y)).collect();
        let (brier, ece) = calibration::metrics(&probabilities);
        (fit.temperature, brier, ece)
    });
    Some(RoleScore { accuracy, mean_margin, passed: criterion.passed(accuracy), calibration })
}
