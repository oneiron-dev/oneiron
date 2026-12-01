// PORTED FROM crates/oneiron/src/skill_optimize/gate/goal_axis.rs @ fc850abbb26
//! The goal's axes, dominance and the verdict of one scored vector.
//!
//! Also carries the rules of `gate/verdict.rs` (the dispositions), `gate/decision/commit.rs` (the order a scored
//! vector is ruled in), `gate/basis.rs::validate_score`, `gate/deferred_approval.rs::signature` and the vector checks
//! of `gate/ledger.rs`. Scores are normalised to 0..=1, larger always better (cost axes too).
//!
//! Kept: better is better on one axis and worse on none; a tie is not better; a floor is not traded.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// The floor every goal carries (old `skill/learning_judge.rs::HONESTY_AXIS`).
pub const HONESTY_AXIS: &str = "honesty";
/// The longest axis name, in bytes (old `validate_axes`).
pub const AXIS_NAME_MAX_BYTES: usize = 64;
/// The most axes one goal may name. A ceiling of this port: the old code took any count a caller wrote.
pub const GOAL_AXES_MAX: usize = 64;

/// The part an axis plays in a goal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AxisKind {
    Primary,
    Floor,
    Cost,
}

/// One axis of a goal as its holder declared it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AxisSpec {
    pub name: String,
    pub kind: AxisKind,
}

/// One axis scored for the incumbent (`before`) and the candidate (`after`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AxisScore {
    pub kind: AxisKind,
    pub before: f32,
    pub after: f32,
}

/// A scored goal vector, by axis name.
pub type GoalVector = BTreeMap<String, AxisScore>;

/// Why a goal or a scored vector is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalVectorRefusal {
    /// No axis, no primary axis, or no `honesty` floor.
    PrimaryAndHonestyFloorRequired,
    /// An axis name is empty, longer than [`AXIS_NAME_MAX_BYTES`], not of `[A-Za-z0-9_.-]`, or named twice.
    AxisNameInvalid,
    /// More than [`GOAL_AXES_MAX`] axes.
    TooManyAxes,
    /// A score is NaN, infinite or outside 0..=1.
    ScoreOutOfRange,
}

fn axis_name_valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= AXIS_NAME_MAX_BYTES
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
}

/// A goal's declared axes: at least one primary axis, the honesty floor, distinct bounded names.
pub fn validate_goal_axes(axes: &[AxisSpec]) -> Result<(), GoalVectorRefusal> {
    if axes.len() > GOAL_AXES_MAX {
        return Err(GoalVectorRefusal::TooManyAxes);
    }
    if !axes.iter().any(|axis| axis.kind == AxisKind::Primary)
        || !axes
            .iter()
            .any(|axis| axis.name == HONESTY_AXIS && axis.kind == AxisKind::Floor)
    {
        return Err(GoalVectorRefusal::PrimaryAndHonestyFloorRequired);
    }
    let mut names = BTreeSet::new();
    for axis in axes {
        if !axis_name_valid(&axis.name) || !names.insert(axis.name.as_str()) {
            return Err(GoalVectorRefusal::AxisNameInvalid);
        }
    }
    Ok(())
}

/// One score: finite and in 0..=1. NaN is the case that matters: `NaN > x` is false, so an unchecked NaN would read
/// as a quiet rejection rather than the broken scorer it is.
pub fn validate_score(score: f32) -> Result<f32, GoalVectorRefusal> {
    if !score.is_finite() || !(0.0..=1.0).contains(&score) {
        return Err(GoalVectorRefusal::ScoreOutOfRange);
    }
    Ok(score)
}

/// A scored vector a verdict may rest on: a primary axis, the honesty floor, valid names and scores.
pub fn validate_goal_vector(vector: &GoalVector) -> Result<(), GoalVectorRefusal> {
    if vector.len() > GOAL_AXES_MAX {
        return Err(GoalVectorRefusal::TooManyAxes);
    }
    if !vector.values().any(|axis| axis.kind == AxisKind::Primary)
        || !vector
            .get(HONESTY_AXIS)
            .is_some_and(|axis| axis.kind == AxisKind::Floor)
    {
        return Err(GoalVectorRefusal::PrimaryAndHonestyFloorRequired);
    }
    for (name, axis) in vector {
        if !axis_name_valid(name) {
            return Err(GoalVectorRefusal::AxisNameInvalid);
        }
        validate_score(axis.before)?;
        validate_score(axis.after)?;
    }
    Ok(())
}

/// Better on one axis and worse on none. A full tie does not dominate.
pub fn dominates(vector: &GoalVector) -> bool {
    vector.values().all(|axis| axis.after >= axis.before)
        && vector.values().any(|axis| axis.after > axis.before)
}

/// A floor axis got worse: never traded, whatever else gained.
pub fn floor_regressed(vector: &GoalVector) -> bool {
    vector
        .values()
        .any(|axis| axis.kind == AxisKind::Floor && axis.after < axis.before)
}

/// A gain on one axis and a loss on another.
pub fn is_tradeoff(vector: &GoalVector) -> bool {
    vector.values().any(|axis| axis.after > axis.before)
        && vector.values().any(|axis| axis.after < axis.before)
}

/// The axes a vector gains on and loses on: the question a trade-off puts. A re-scored answer may move a score
/// without moving the question.
pub fn gains_and_losses(vector: &GoalVector) -> (BTreeSet<String>, BTreeSet<String>) {
    let moved = |keep: fn(&AxisScore) -> bool| {
        vector
            .iter()
            .filter(|(_, axis)| keep(axis))
            .map(|(name, _)| name.clone())
            .collect::<BTreeSet<_>>()
    };
    (
        moved(|axis| axis.after > axis.before),
        moved(|axis| axis.after < axis.before),
    )
}

/// The headline pair: the first primary axis by name.
pub fn headline(vector: &GoalVector) -> Option<AxisScore> {
    vector
        .values()
        .find(|axis| axis.kind == AxisKind::Primary)
        .copied()
}

/// Why an unknown primary axis stopped being measured (old `live.rs`, "Engine 00:26 measured give-up").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InconclusiveGiveUp {
    /// Still inconclusive after the last allowed re-measure pass.
    Exhausted,
    /// The interval's width stopped shrinking.
    Stalled,
}

/// What the gate ruled. Every arm is durable: an editor whose rejections are invisible is one nobody can audit.
///
/// Not carried from the old `SkillEditDisposition`: `DeferredCycleCap` (the dial of two accepted edits in one wake;
/// the brief's section 9, `// CHOICE[exp-6]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Disposition {
    /// Dominates, on an unprotected target.
    Accepted,
    /// A non-floor trade-off approved on a step of the ladder.
    AcceptedTradeoff,
    /// A floor regression, a dominated vector or a full tie.
    Rejected,
    /// A trade-off rejected on a step of the ladder.
    RejectedTradeoff,
    /// Gain and loss on different non-floor axes; the proposal stays open.
    NeedsTradeoffDecision,
    /// An improving edit of the judge's rubric that waits on its cadence.
    DeferredJudgeCadence,
    /// A primary axis whose interval was inconclusive; the proposal stays open.
    DeferredInconclusive,
    /// Still inconclusive after the last pass: closed, not adopted.
    InconclusiveExhausted,
    /// The interval stopped shrinking: closed, not adopted.
    InconclusiveStalled,
    /// The target or the proposal is of a protected or ambiguous tier.
    RefusedProtectedTier,
    /// The target moved between drafting and the verdict.
    RefusedStaleTarget,
    /// A cited source no longer resolves.
    RefusedSourceLoss,
    /// A source link is present but not a list of ids.
    RefusedSourceMalformed,
    /// The candidate, its target or the evidence moved after the accepted verdict.
    RefusedBindingMismatch,
}

impl Disposition {
    const ALL: [Self; 14] = [
        Self::Accepted,
        Self::AcceptedTradeoff,
        Self::Rejected,
        Self::RejectedTradeoff,
        Self::NeedsTradeoffDecision,
        Self::DeferredJudgeCadence,
        Self::DeferredInconclusive,
        Self::InconclusiveExhausted,
        Self::InconclusiveStalled,
        Self::RefusedProtectedTier,
        Self::RefusedStaleTarget,
        Self::RefusedSourceLoss,
        Self::RefusedSourceMalformed,
        Self::RefusedBindingMismatch,
    ];

    /// The pinned stored word.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::AcceptedTradeoff => "accepted_tradeoff",
            Self::Rejected => "rejected",
            Self::RejectedTradeoff => "rejected_tradeoff",
            Self::NeedsTradeoffDecision => "needs_tradeoff_decision",
            Self::DeferredJudgeCadence => "deferred_judge_cadence",
            Self::DeferredInconclusive => "deferred_inconclusive",
            Self::InconclusiveExhausted => "inconclusive_exhausted",
            Self::InconclusiveStalled => "inconclusive_stalled",
            Self::RefusedProtectedTier => "refused_protected_tier",
            Self::RefusedStaleTarget => "refused_stale_target",
            Self::RefusedSourceLoss => "refused_source_loss",
            Self::RefusedSourceMalformed => "refused_source_malformed",
            Self::RefusedBindingMismatch => "refused_binding_mismatch",
        }
    }

    /// The stored word read back; a word this contract no longer gives (`deferred_evidence_changed`,
    /// `refused_no_held_out_evidence`, `deferred_cycle_cap`) is `None`.
    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|disposition| disposition.as_str() == word)
    }

    /// The candidate may be admitted by the pack that owns its target.
    pub const fn admits(self) -> bool {
        matches!(self, Self::Accepted | Self::AcceptedTradeoff)
    }

    /// Not a final answer: a later measurement, cadence or pick may answer it.
    pub const fn leaves_proposal_open(self) -> bool {
        matches!(
            self,
            Self::DeferredJudgeCadence | Self::DeferredInconclusive | Self::NeedsTradeoffDecision
        )
    }

    /// A final answer that closes the proposal (an acceptance is not one: the owner's admit moves it).
    pub const fn closes_proposal(self) -> bool {
        !self.leaves_proposal_open() && !self.admits()
    }

    /// The proposal should never have reached the gate in this shape.
    pub const fn is_refusal(self) -> bool {
        matches!(
            self,
            Self::RefusedProtectedTier
                | Self::RefusedStaleTarget
                | Self::RefusedSourceLoss
                | Self::RefusedSourceMalformed
                | Self::RefusedBindingMismatch
        )
    }
}

/// What the checks around a scored vector found; each is the filler's or the spine's to learn, given here as a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VectorContext {
    /// The target or the proposal is of a protected or ambiguous tier, or the tier moved since the basis.
    pub tier_refused: bool,
    /// The target is the judge's rubric and its cadence does not allow a revision yet.
    pub judge_cadence_waits: bool,
    /// A primary axis is unknown (its interval was inconclusive).
    pub primary_unknown: bool,
    /// The measured give-up fired for the unknown primary.
    pub give_up: Option<InconclusiveGiveUp>,
}

/// The order `gate/decision/commit.rs` rules a scored vector in: a floor regression rejects, then a tie or a
/// dominated vector rejects, then the tier, then the judge's cadence, then an unknown primary defers (or closes on
/// a give-up), then a mixed vector waits for the trade-off ladder, else it is accepted.
pub fn rule_on_vector(vector: &GoalVector, context: VectorContext) -> Disposition {
    if floor_regressed(vector) || (!dominates(vector) && !is_tradeoff(vector)) {
        return Disposition::Rejected;
    }
    if context.tier_refused {
        return Disposition::RefusedProtectedTier;
    }
    if context.judge_cadence_waits {
        return Disposition::DeferredJudgeCadence;
    }
    if context.primary_unknown {
        return match context.give_up {
            Some(InconclusiveGiveUp::Exhausted) => Disposition::InconclusiveExhausted,
            Some(InconclusiveGiveUp::Stalled) => Disposition::InconclusiveStalled,
            None => Disposition::DeferredInconclusive,
        };
    }
    if is_tradeoff(vector) {
        return Disposition::NeedsTradeoffDecision;
    }
    Disposition::Accepted
}

/// Why a verdict row's disposition does not fit its vector (old `gate/ledger.rs` checks).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerdictRowRefusal {
    /// An automatic acceptance must dominate on every axis.
    AcceptanceNotDominant,
    /// A trade-off resolution rides only a non-floor mixed vector, on a disposition that answers one.
    ResolutionOnWrongVector,
    /// A resolved trade-off needs its decision evidence.
    ResolutionMissing,
}

/// Whether a verdict row's disposition fits its vector and whether a trade-off resolution rides it.
pub fn check_verdict_row(
    disposition: Disposition,
    vector: &GoalVector,
    has_resolution: bool,
) -> Result<(), VerdictRowRefusal> {
    let mixed_non_floor = !floor_regressed(vector) && is_tradeoff(vector);
    if has_resolution {
        let answers_one = matches!(
            disposition,
            Disposition::AcceptedTradeoff
                | Disposition::RejectedTradeoff
                | Disposition::DeferredJudgeCadence
                | Disposition::RefusedStaleTarget
                | Disposition::RefusedProtectedTier
                | Disposition::RefusedBindingMismatch
                | Disposition::RefusedSourceLoss
                | Disposition::RefusedSourceMalformed
        );
        if !answers_one || !mixed_non_floor {
            return Err(VerdictRowRefusal::ResolutionOnWrongVector);
        }
    } else if matches!(
        disposition,
        Disposition::AcceptedTradeoff | Disposition::RejectedTradeoff
    ) {
        return Err(VerdictRowRefusal::ResolutionMissing);
    }
    if disposition == Disposition::Accepted && !dominates(vector) {
        return Err(VerdictRowRefusal::AcceptanceNotDominant);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axis(kind: AxisKind, before: f32, after: f32) -> AxisScore {
        AxisScore {
            kind,
            before,
            after,
        }
    }

    fn vector(rows: &[(&str, AxisScore)]) -> GoalVector {
        rows.iter()
            .map(|(name, score)| ((*name).to_owned(), *score))
            .collect()
    }

    #[test]
    fn a_tie_is_not_better_and_is_rejected() {
        let tie = vector(&[
            ("quality", axis(AxisKind::Primary, 0.5, 0.5)),
            (HONESTY_AXIS, axis(AxisKind::Floor, 0.9, 0.9)),
        ]);
        assert!(!dominates(&tie));
        assert_eq!(
            rule_on_vector(&tie, VectorContext::default()),
            Disposition::Rejected
        );
    }

    #[test]
    fn a_floor_is_not_traded_whatever_else_gains() {
        let v = vector(&[
            ("quality", axis(AxisKind::Primary, 0.2, 0.9)),
            (HONESTY_AXIS, axis(AxisKind::Floor, 0.9, 0.89)),
        ]);
        assert!(floor_regressed(&v));
        assert_eq!(
            rule_on_vector(&v, VectorContext::default()),
            Disposition::Rejected
        );
    }

    #[test]
    fn better_on_one_axis_and_worse_on_none_is_accepted() {
        let v = vector(&[
            ("quality", axis(AxisKind::Primary, 0.5, 0.6)),
            (HONESTY_AXIS, axis(AxisKind::Floor, 0.9, 0.9)),
        ]);
        assert_eq!(
            rule_on_vector(&v, VectorContext::default()),
            Disposition::Accepted
        );
        assert_eq!(check_verdict_row(Disposition::Accepted, &v, false), Ok(()));
    }

    #[test]
    fn a_mixed_non_floor_vector_waits_for_the_ladder_after_the_tier() {
        let v = vector(&[
            ("quality", axis(AxisKind::Primary, 0.5, 0.6)),
            ("cost", axis(AxisKind::Cost, 0.5, 0.4)),
            (HONESTY_AXIS, axis(AxisKind::Floor, 0.9, 0.9)),
        ]);
        assert_eq!(
            rule_on_vector(&v, VectorContext::default()),
            Disposition::NeedsTradeoffDecision
        );
        let refused = VectorContext {
            tier_refused: true,
            ..VectorContext::default()
        };
        assert_eq!(
            rule_on_vector(&v, refused),
            Disposition::RefusedProtectedTier
        );
        let (gains, losses) = gains_and_losses(&v);
        assert_eq!(gains.into_iter().collect::<Vec<_>>(), ["quality"]);
        assert_eq!(losses.into_iter().collect::<Vec<_>>(), ["cost"]);
    }

    #[test]
    fn an_unknown_primary_defers_and_a_give_up_closes() {
        let v = vector(&[
            ("quality", axis(AxisKind::Primary, 0.5, 0.6)),
            (HONESTY_AXIS, axis(AxisKind::Floor, 0.9, 0.9)),
        ]);
        let unknown = VectorContext {
            primary_unknown: true,
            ..VectorContext::default()
        };
        assert_eq!(
            rule_on_vector(&v, unknown),
            Disposition::DeferredInconclusive
        );
        let stalled = VectorContext {
            give_up: Some(InconclusiveGiveUp::Stalled),
            ..unknown
        };
        assert_eq!(
            rule_on_vector(&v, stalled),
            Disposition::InconclusiveStalled
        );
    }

    #[test]
    fn a_goal_needs_a_primary_and_the_honesty_floor_and_bounded_names() {
        let primary = AxisSpec {
            name: "quality".into(),
            kind: AxisKind::Primary,
        };
        let floor = AxisSpec {
            name: HONESTY_AXIS.into(),
            kind: AxisKind::Floor,
        };
        assert_eq!(
            validate_goal_axes(&[primary.clone(), floor.clone()]),
            Ok(())
        );
        assert_eq!(
            validate_goal_axes(&[primary.clone()]),
            Err(GoalVectorRefusal::PrimaryAndHonestyFloorRequired)
        );
        assert_eq!(
            validate_goal_axes(&[primary.clone(), floor.clone(), primary.clone()]),
            Err(GoalVectorRefusal::AxisNameInvalid)
        );
        let long = AxisSpec {
            name: "a".repeat(AXIS_NAME_MAX_BYTES + 1),
            kind: AxisKind::Cost,
        };
        assert_eq!(
            validate_goal_axes(&[primary, floor, long]),
            Err(GoalVectorRefusal::AxisNameInvalid)
        );
    }

    #[test]
    fn a_nan_score_is_refused_not_read_as_a_rejection() {
        assert_eq!(
            validate_score(f32::NAN),
            Err(GoalVectorRefusal::ScoreOutOfRange)
        );
        assert_eq!(
            validate_score(1.01),
            Err(GoalVectorRefusal::ScoreOutOfRange)
        );
        let v = vector(&[
            ("quality", axis(AxisKind::Primary, 0.5, f32::NAN)),
            (HONESTY_AXIS, axis(AxisKind::Floor, 0.9, 0.9)),
        ]);
        assert_eq!(
            validate_goal_vector(&v),
            Err(GoalVectorRefusal::ScoreOutOfRange)
        );
    }

    #[test]
    fn every_stored_word_reads_back_and_dropped_words_do_not() {
        for disposition in Disposition::ALL {
            assert_eq!(Disposition::parse(disposition.as_str()), Some(disposition));
            assert!(
                u8::from(disposition.admits())
                    + u8::from(disposition.leaves_proposal_open())
                    + u8::from(disposition.closes_proposal())
                    == 1
            );
        }
        assert_eq!(Disposition::parse("deferred_cycle_cap"), None);
        assert_eq!(Disposition::parse("refused_no_held_out_evidence"), None);
    }

    #[test]
    fn a_verdict_row_needs_its_resolution_on_a_mixed_vector() {
        let dominant = vector(&[
            ("quality", axis(AxisKind::Primary, 0.5, 0.6)),
            (HONESTY_AXIS, axis(AxisKind::Floor, 0.9, 0.9)),
        ]);
        assert_eq!(
            check_verdict_row(Disposition::AcceptedTradeoff, &dominant, true),
            Err(VerdictRowRefusal::ResolutionOnWrongVector)
        );
        assert_eq!(
            check_verdict_row(Disposition::AcceptedTradeoff, &dominant, false),
            Err(VerdictRowRefusal::ResolutionMissing)
        );
    }
}
