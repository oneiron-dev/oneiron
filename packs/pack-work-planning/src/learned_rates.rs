// PORTED FROM crates/oneiron/src/agent_dispatch/planner_live/learning.rs @ fc850abbb26
//! The measured reads the planner weighs, and what a thin project leaf borrows into them: each measured cell (solo
//! reliability, each pattern skill's reliability, each width's anchored team outcomes) reads its own evidence plus
//! `q` times the same cell at the vault's scope and type for that node, `q` the shared fade. Only the donor's
//! measured outcomes are added, never its prior and never as own runs; nothing is stored. Reading the cells, the
//! donor and its weight is the spine's: this module takes their numbers.

use std::collections::BTreeMap;

use crate::planner::{MeasuredRate, PatternCandidate};
use crate::width_outcomes::WidthMass;

/// A learning read's numbers as the planner weighs them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReadNumbers {
    pub mean: f64,
    /// The runs behind the estimate.
    pub runs: f64,
    /// The prior's weight in runs.
    pub prior_weight_runs: f64,
    /// The runs are the cell's own (not borrowed from a parent type or another mix).
    pub own: bool,
}

/// A read as the planner weighs it: own runs only when they are the cell's own.
#[must_use]
pub fn measured_rate(read: ReadNumbers) -> MeasuredRate {
    MeasuredRate { mean: read.mean, own_runs: if read.own { read.runs } else { 0.0 }, weight_runs: read.runs + read.prior_weight_runs }
}

/// A Beta read `(alpha, beta)` with the donor cell's measured `(wins, losses)` added at `weight`:
/// `mean = (a + q*w) / (a + b + q*(w + l))`, own runs unchanged, `q*(w + l)` more weight. The spine calls it only
/// where the donor cell has its own head and the read did not borrow it already.
#[must_use]
pub fn rate_with_donor(alpha: f64, beta: f64, read: ReadNumbers, donor: (f64, f64), weight: f64) -> MeasuredRate {
    let (wins, losses) = (weight * donor.0, weight * donor.1);
    MeasuredRate {
        mean: beta_mean(alpha + wins, beta + losses),
        own_runs: if read.own { read.runs } else { 0.0 },
        weight_runs: read.runs + read.prior_weight_runs + wins + losses,
    }
}

/// Adds `mass`, borrowed `(wins, losses)` per `(skill, width)`, at `weight` to the first admitted candidate of each
/// skill on `model`: mass that never counts as own runs. A skill the plan did not admit is passed over.
pub fn lend_widths(patterns: &mut [PatternCandidate], model: &str, mass: WidthMass, weight: f64) {
    let mut first_of: BTreeMap<String, usize> = BTreeMap::new();
    for (index, candidate) in patterns.iter().enumerate() {
        first_of.entry(candidate.skill.clone()).or_insert(index);
    }
    for ((skill, width), (wins, losses)) in mass {
        if let Some(&index) = first_of.get(&skill) {
            let lent = patterns[index].borrowed_widths.entry(width).or_default().entry(model.to_owned()).or_insert((0.0, 0.0));
            lent.0 += weight * wins;
            lent.1 += weight * losses;
        }
    }
}

/// The mean of a Beta `(alpha, beta)`, written so that neither large nor small parameters lose it
/// (`crates/oneiron-contracts/src/posterior.rs`).
#[must_use]
pub fn beta_mean(alpha: f64, beta: f64) -> f64 {
    if alpha <= beta {
        let ratio = alpha / beta;
        ratio / (1.0 + ratio)
    } else {
        1.0 / (1.0 + beta / alpha)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team_shape::CoordinationPattern;

    const READ: ReadNumbers = ReadNumbers { mean: 0.5, runs: 4.0, prior_weight_runs: 2.0, own: true };

    #[test]
    fn a_donor_adds_its_outcomes_at_the_weight_and_never_own_runs() {
        let rate = rate_with_donor(3.0, 3.0, READ, (4.0, 0.0), 0.5);
        assert_eq!((rate.mean, rate.own_runs, rate.weight_runs), (5.0 / 8.0, 4.0, 8.0));
        let lent = rate_with_donor(3.0, 3.0, ReadNumbers { own: false, ..READ }, (0.0, 0.0), 0.5);
        assert_eq!((lent.mean, lent.own_runs), (0.5, 0.0));
        assert_eq!(measured_rate(ReadNumbers { own: false, ..READ }), MeasuredRate { mean: 0.5, own_runs: 0.0, weight_runs: 6.0 });
        assert!((beta_mean(1e300, 1e300) - 0.5).abs() < 1e-12);
        assert!((beta_mean(1.0, 3.0) - 0.25).abs() < 1e-12);
    }

    #[test]
    fn borrowed_widths_land_on_the_first_admitted_candidate_only() {
        let candidate = |skill: &str| PatternCandidate {
            skill: skill.into(),
            pattern: CoordinationPattern::Vote,
            works_well_for: String::new(),
            rates: BTreeMap::new(),
            widths: BTreeMap::new(),
            borrowed_widths: BTreeMap::new(),
        };
        let mut patterns = vec![candidate("vote"), candidate("vote"), candidate("market")];
        let mass = WidthMass::from([(("vote".into(), 3), (2.0, 1.0)), (("unknown".into(), 3), (9.0, 9.0))]);
        lend_widths(&mut patterns, "m", mass.clone(), 0.5);
        lend_widths(&mut patterns, "m", mass, 0.5);
        assert_eq!(patterns[0].borrowed_widths[&3]["m"], (2.0, 1.0));
        assert!(patterns[1].borrowed_widths.is_empty() && patterns[2].borrowed_widths.is_empty());
    }
}
