// PORTED FROM crates/oneiron/src/autoreason_campaign/verdict.rs @ fc850abbb26
//! The held-out verdict of a campaign: keep the contender or keep the incumbent, by one ladder.
//!
//! The ladder and the derivation are kept whole. The checks that bind a report to its configuration (split
//! datasets, metric pins, the external anchor's dataset and revision) read the old report types; the spine binds a
//! verdict to its case set and its goal revision instead (left for the spine).

use serde::{Deserialize, Serialize};

/// One arm's held-out result: its effective score and its cost, and whether the smoke check killed it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArmHeldOut {
    pub effective_score: f64,
    pub cost_usd: f64,
    pub smoke_killed: bool,
}

/// What is derived from the two held-out results; never trusted on input.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct HeldOutDecision {
    /// The contender scored above the incumbent.
    pub contender_wins_held_out: bool,
    /// The incumbent is at least as good and no more expensive.
    pub incumbent_dominates: bool,
    /// Contender minus incumbent effective score.
    pub quality_delta: f64,
    /// The cost penalty in quality units, supplied by the caller; never converted here.
    pub cost_penalty: f64,
}

/// Keep the contender or discard it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExperimentVerdict {
    Keep,
    Discard,
}

/// The step of the ladder that decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerdictReason {
    HeldOutWinNetOfCost,
    SmokeKilled,
    IncumbentDominates,
    NoHeldOutWin,
    QualityDeltaBelowEpsilon,
}

/// The verdict with the numbers it was derived from; raw numbers ride along on every reason.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct CampaignVerdict {
    pub verdict: ExperimentVerdict,
    pub reason: VerdictReason,
    pub quality_delta: f64,
    pub cost_penalty: f64,
    /// `quality_delta - cost_penalty`.
    pub net_delta: f64,
}

/// Why a decision or a verdict is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampaignVerdictRefusal {
    /// The cost penalty or the epsilon is NaN, infinite or negative.
    NotFiniteNonNegative(&'static str),
    /// A stored field does not match what the two results derive.
    DerivedFieldMismatch(&'static str),
    /// A taste's score is NaN, infinite or outside `[0, 1]` (`campaign_taste`).
    TasteScoreOutsideUnit,
    /// A taste names no external anchor digest (`campaign_taste`).
    TasteWithoutAnchor,
}

fn finite_non_negative(value: f64, field: &'static str) -> Result<f64, CampaignVerdictRefusal> {
    if !value.is_finite() || value < 0.0 {
        return Err(CampaignVerdictRefusal::NotFiniteNonNegative(field));
    }
    Ok(value)
}

/// The decision derived from the incumbent's and the contender's held-out results.
pub fn held_out_decision(
    incumbent: &ArmHeldOut,
    contender: &ArmHeldOut,
    cost_penalty: f64,
) -> Result<HeldOutDecision, CampaignVerdictRefusal> {
    let cost_penalty = finite_non_negative(cost_penalty, "cost_penalty")?;
    let quality_delta = contender.effective_score - incumbent.effective_score;
    Ok(HeldOutDecision {
        contender_wins_held_out: quality_delta > 0.0,
        incumbent_dominates: incumbent.effective_score >= contender.effective_score
            && incumbent.cost_usd <= contender.cost_usd,
        quality_delta,
        cost_penalty,
    })
}

/// A stored decision re-derived from its results: every derived field must match.
pub fn check_held_out_decision(
    incumbent: &ArmHeldOut,
    contender: &ArmHeldOut,
    decision: &HeldOutDecision,
) -> Result<(), CampaignVerdictRefusal> {
    let derived = held_out_decision(incumbent, contender, decision.cost_penalty)?;
    if decision.quality_delta != derived.quality_delta {
        return Err(CampaignVerdictRefusal::DerivedFieldMismatch(
            "quality_delta",
        ));
    }
    if decision.contender_wins_held_out != derived.contender_wins_held_out {
        return Err(CampaignVerdictRefusal::DerivedFieldMismatch(
            "contender_wins_held_out",
        ));
    }
    if decision.incumbent_dominates != derived.incumbent_dominates {
        return Err(CampaignVerdictRefusal::DerivedFieldMismatch(
            "incumbent_dominates",
        ));
    }
    Ok(())
}

/// The one ladder, in order: (1) either arm smoke-killed (a killed incumbent invalidates the experiment, so keep is
/// unreachable); (2) the incumbent dominates; (3) no held-out win (the search split never yields keep); (4) the net
/// gain is below epsilon; (5) keep.
pub fn campaign_verdict(
    incumbent: &ArmHeldOut,
    contender: &ArmHeldOut,
    decision: &HeldOutDecision,
    verdict_epsilon: f64,
) -> Result<CampaignVerdict, CampaignVerdictRefusal> {
    finite_non_negative(verdict_epsilon, "verdict_epsilon")?;
    check_held_out_decision(incumbent, contender, decision)?;
    let net_delta = decision.quality_delta - decision.cost_penalty;
    let reason = if incumbent.smoke_killed || contender.smoke_killed {
        VerdictReason::SmokeKilled
    } else if decision.incumbent_dominates {
        VerdictReason::IncumbentDominates
    } else if !decision.contender_wins_held_out {
        VerdictReason::NoHeldOutWin
    } else if net_delta < verdict_epsilon {
        VerdictReason::QualityDeltaBelowEpsilon
    } else {
        VerdictReason::HeldOutWinNetOfCost
    };
    let verdict = if reason == VerdictReason::HeldOutWinNetOfCost {
        ExperimentVerdict::Keep
    } else {
        ExperimentVerdict::Discard
    };
    Ok(CampaignVerdict {
        verdict,
        reason,
        quality_delta: decision.quality_delta,
        cost_penalty: decision.cost_penalty,
        net_delta,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn arm(effective_score: f64, cost_usd: f64, smoke_killed: bool) -> ArmHeldOut {
        ArmHeldOut {
            effective_score,
            cost_usd,
            smoke_killed,
        }
    }

    #[test]
    fn a_killed_incumbent_makes_keep_unreachable() {
        let (incumbent, contender) = (arm(0.1, 1.0, true), arm(0.9, 1.0, false));
        let decision = held_out_decision(&incumbent, &contender, 0.0).unwrap();
        let verdict = campaign_verdict(&incumbent, &contender, &decision, 0.0).unwrap();
        assert_eq!(
            (verdict.verdict, verdict.reason),
            (ExperimentVerdict::Discard, VerdictReason::SmokeKilled)
        );
        assert!(
            (verdict.quality_delta - 0.8).abs() < 1e-12,
            "raw numbers ride along on every reason"
        );
    }

    #[test]
    fn the_ladder_keeps_its_order() {
        let incumbent = arm(0.5, 1.0, false);
        let cases = [
            (
                arm(0.5, 2.0, false),
                0.0,
                0.0,
                VerdictReason::IncumbentDominates,
            ),
            (arm(0.4, 0.5, false), 0.0, 0.0, VerdictReason::NoHeldOutWin),
            (
                arm(0.6, 0.5, false),
                0.05,
                0.1,
                VerdictReason::QualityDeltaBelowEpsilon,
            ),
            (
                arm(0.6, 0.5, false),
                0.05,
                0.01,
                VerdictReason::HeldOutWinNetOfCost,
            ),
        ];
        for (contender, penalty, epsilon, reason) in cases {
            let decision = held_out_decision(&incumbent, &contender, penalty).unwrap();
            assert_eq!(
                campaign_verdict(&incumbent, &contender, &decision, epsilon)
                    .unwrap()
                    .reason,
                reason
            );
        }
    }

    #[test]
    fn a_stored_decision_that_drifts_is_refused() {
        let (incumbent, contender) = (arm(0.5, 1.0, false), arm(0.6, 1.0, false));
        let mut decision = held_out_decision(&incumbent, &contender, 0.0).unwrap();
        decision.incumbent_dominates = true;
        assert_eq!(
            campaign_verdict(&incumbent, &contender, &decision, 0.0),
            Err(CampaignVerdictRefusal::DerivedFieldMismatch(
                "incumbent_dominates"
            ))
        );
        assert!(held_out_decision(&incumbent, &contender, f64::NAN).is_err());
        assert!(held_out_decision(&incumbent, &contender, -0.1).is_err());
    }
}
