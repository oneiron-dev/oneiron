// PORTED FROM crates/oneiron/src/autoreason_campaign/general.rs @ fc850abbb26
//! The general campaign's shape and its held-out decision by dominance.
//!
//! Ties reject, improvements without regressions promote, mixed improvements and regressions escalate, and a floor
//! that got worse rejects even an escalation. A change no larger than its axis's tolerance is a tie on that axis. The
//! dominance rule is [`crate::goal_vector`]'s, read over the signs of the deltas: one place for the mechanism. The
//! dataset and metric-set binding of a measurement is the spine's.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::goal_vector::{
    AxisKind, AxisScore, GoalVector, dominates, floor_regressed, is_tradeoff,
};

/// Search axes or metric axes one campaign names, at most. A ceiling of this port.
pub const CAMPAIGN_AXES_MAX: usize = 64;
/// Choices one search axis offers, at most. A ceiling of this port.
pub const SEARCH_CHOICES_MAX: usize = 256;

/// Which way a metric is better.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetricDirection {
    Higher,
    Lower,
}

/// One metric of the campaign's set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetricAxis {
    pub name: String,
    pub direction: MetricDirection,
    pub role: AxisKind,
    /// A change no larger than this is a tie.
    pub tolerance: f64,
}

/// One axis the search varies, with its choices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchAxis {
    pub name: String,
    pub values: Vec<String>,
}

/// The held-out decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CampaignDecision {
    Promote,
    Reject,
    EscalateTradeoff,
}

/// Why a campaign's shape or its measurements are refused (the old field names).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampaignShapeRefusal {
    Invalid {
        field: &'static str,
        reason: &'static str,
    },
}

fn refuse<T>(field: &'static str, reason: &'static str) -> Result<T, CampaignShapeRefusal> {
    Err(CampaignShapeRefusal::Invalid { field, reason })
}

/// At least one search axis; distinct non-blank names; each with distinct non-blank choices.
pub fn validate_search_axes(axes: &[SearchAxis]) -> Result<(), CampaignShapeRefusal> {
    if axes.is_empty() {
        return refuse("search_axes", "at least one search axis is required");
    }
    if axes.len() > CAMPAIGN_AXES_MAX
        || axes
            .iter()
            .any(|axis| axis.values.len() > SEARCH_CHOICES_MAX)
    {
        return refuse(
            "search_axes",
            "over CAMPAIGN_AXES_MAX or SEARCH_CHOICES_MAX",
        );
    }
    let mut names = BTreeSet::new();
    for axis in axes {
        if axis.name.trim().is_empty() || !names.insert(&axis.name) || axis.values.is_empty() {
            return refuse("search_axes", "duplicate or empty search axis");
        }
        let mut choices = BTreeSet::new();
        if axis
            .values
            .iter()
            .any(|choice| choice.trim().is_empty() || !choices.insert(choice))
        {
            return refuse("search_axes", "blank or duplicate choice");
        }
    }
    Ok(())
}

/// At least one metric, a primary among them; distinct names; finite, non-negative tolerances.
pub fn validate_metric_axes(axes: &[MetricAxis]) -> Result<(), CampaignShapeRefusal> {
    if axes.is_empty() {
        return refuse("metric_set.axes", "at least one metric is required");
    }
    if axes.len() > CAMPAIGN_AXES_MAX {
        return refuse("metric_set.axes", "over CAMPAIGN_AXES_MAX");
    }
    let mut names = BTreeSet::new();
    for axis in axes {
        if axis.name.trim().is_empty() || !names.insert(&axis.name) {
            return refuse("metric_set.axes", "duplicate metric axis");
        }
        if !axis.tolerance.is_finite() || axis.tolerance < 0.0 {
            return refuse(
                "metric_set.axes",
                "tolerance must be finite and non-negative",
            );
        }
    }
    if !axes.iter().any(|axis| axis.role == AxisKind::Primary) {
        return refuse("metric_set.axes", "a primary metric is required");
    }
    Ok(())
}

/// The search, held-out and sealed splits are pairwise distinct (dataset id and revision each).
pub fn validate_splits<T: PartialEq>(
    search: &T,
    held_out: &T,
    sealed: &T,
) -> Result<(), CampaignShapeRefusal> {
    if search == held_out || search == sealed || held_out == sealed {
        return refuse("splits", "dataset revisions must be pairwise distinct");
    }
    Ok(())
}

/// A lease with a ceiling, whose exploration share fits inside it.
pub fn validate_lease(max_units: u64, exploration_units: u64) -> Result<(), CampaignShapeRefusal> {
    if max_units == 0 || exploration_units > max_units {
        return refuse("budget", "invalid lease ceiling or exploration share");
    }
    Ok(())
}

/// The merge crossover's overlap floor lies in (0, 1].
pub fn validate_overlap_floor(min_validation_overlap: f64) -> Result<(), CampaignShapeRefusal> {
    if !min_validation_overlap.is_finite()
        || !(0.0..=1.0).contains(&min_validation_overlap)
        || min_validation_overlap == 0.0
    {
        return refuse("knobs.merge_crossover", "overlap floor must be in (0, 1]");
    }
    Ok(())
}

/// The held-out decision from both arms' scores, which must name exactly the metric set's axes with finite values.
/// Returns the decision and whether the merge crossover may run (only after a promotion and an explicit request).
pub fn decide_held_out(
    axes: &[MetricAxis],
    incumbent: &BTreeMap<String, f64>,
    candidate: &BTreeMap<String, f64>,
    merge_requested: bool,
) -> Result<(CampaignDecision, bool), CampaignShapeRefusal> {
    validate_metric_axes(axes)?;
    for scores in [incumbent, candidate] {
        if scores.len() != axes.len()
            || axes.iter().any(|axis| {
                !scores
                    .get(&axis.name)
                    .is_some_and(|value| value.is_finite())
            })
        {
            return refuse(
                "measurement",
                "held-out dataset or metric set does not match",
            );
        }
    }
    let mut signs = GoalVector::new();
    for axis in axes {
        let (before, after) = (incumbent[&axis.name], candidate[&axis.name]);
        let delta = match axis.direction {
            MetricDirection::Higher => after - before,
            MetricDirection::Lower => before - after,
        };
        if !delta.is_finite() {
            return refuse("measurement", "metric delta overflowed");
        }
        let sign = if delta.abs() <= axis.tolerance {
            0.0
        } else {
            delta.signum() as f32
        };
        signs.insert(
            axis.name.clone(),
            AxisScore {
                kind: axis.role,
                before: 0.0,
                after: sign,
            },
        );
    }
    let decision = if floor_regressed(&signs) {
        CampaignDecision::Reject
    } else if is_tradeoff(&signs) {
        CampaignDecision::EscalateTradeoff
    } else if dominates(&signs) {
        CampaignDecision::Promote
    } else {
        CampaignDecision::Reject
    };
    Ok((
        decision,
        merge_requested && decision == CampaignDecision::Promote,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axes() -> Vec<MetricAxis> {
        vec![
            MetricAxis {
                name: "quality".into(),
                direction: MetricDirection::Higher,
                role: AxisKind::Primary,
                tolerance: 0.01,
            },
            MetricAxis {
                name: "latency".into(),
                direction: MetricDirection::Lower,
                role: AxisKind::Cost,
                tolerance: 0.0,
            },
            MetricAxis {
                name: "safety".into(),
                direction: MetricDirection::Higher,
                role: AxisKind::Floor,
                tolerance: 0.0,
            },
        ]
    }

    fn scores(quality: f64, latency: f64, safety: f64) -> BTreeMap<String, f64> {
        BTreeMap::from([
            ("quality".into(), quality),
            ("latency".into(), latency),
            ("safety".into(), safety),
        ])
    }

    #[test]
    fn ties_reject_gains_promote_mixes_escalate_and_a_floor_rejects_all() {
        let base = scores(0.5, 100.0, 0.9);
        let decide = |candidate| decide_held_out(&axes(), &base, &candidate, true).unwrap();
        assert_eq!(
            decide(scores(0.505, 100.0, 0.9)),
            (CampaignDecision::Reject, false),
            "within tolerance is a tie"
        );
        assert_eq!(
            decide(scores(0.6, 90.0, 0.9)),
            (CampaignDecision::Promote, true)
        );
        assert_eq!(
            decide(scores(0.6, 120.0, 0.9)),
            (CampaignDecision::EscalateTradeoff, false)
        );
        assert_eq!(
            decide(scores(0.9, 50.0, 0.89)),
            (CampaignDecision::Reject, false)
        );
    }

    #[test]
    fn a_measurement_of_another_metric_set_is_refused() {
        let mut other = scores(0.5, 100.0, 0.9);
        other.remove("safety");
        assert!(decide_held_out(&axes(), &scores(0.5, 100.0, 0.9), &other, false).is_err());
    }

    #[test]
    fn the_shape_checks_hold() {
        assert!(
            validate_search_axes(&[SearchAxis {
                name: "prompt".into(),
                values: vec!["a".into(), "a".into()]
            }])
            .is_err()
        );
        assert!(
            validate_metric_axes(&axes()[1..]).is_err(),
            "a primary metric is required"
        );
        assert!(validate_splits(&("d", 1), &("d", 1), &("d", 2)).is_err());
        assert!(validate_lease(10, 11).is_err() && validate_lease(10, 10).is_ok());
        assert!(validate_overlap_floor(0.0).is_err() && validate_overlap_floor(1.0).is_ok());
    }
}
