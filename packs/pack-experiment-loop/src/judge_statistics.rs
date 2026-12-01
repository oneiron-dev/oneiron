// PORTED FROM crates/oneiron/src/skill_optimize/judge_swap.rs @ fc850abbb26
//! The statistics of a judge's swap and of the labels a person gave.
//!
//! A changed judge runs as a shadow and takes over only when the high end of its divergence interval, in every
//! source family, stays within what the incumbent allows (its own retest noise, or the owner's pinned rate). The
//! incumbent stays until then. Also carries `judge_swap/anchors.rs` (who a reference sides with, the counts),
//! `learning/judge.rs::judge_takeover_verdict` and the label states of `labels.rs` (in the anchor, a re-check due).

use std::collections::BTreeMap;

/// The one-sided 95% normal quantile the takeover ladder reads divergence by.
pub const WILSON_Z: f64 = 1.645;
/// Cases each source family needs before its divergence is known.
pub const MIN_CASES_PER_FAMILY: u32 = 8;
/// Two scores this close agree: today's default of the brief's Setting `experiment.judge_swap.score_agreement`.
pub const SCORE_AGREEMENT: f64 = 0.1;
/// Kept judgments one pass reads, newest first.
pub const KEPT_CASES: usize = 256;
/// Incumbent cases one pass retests; each is a paid call.
pub const RETESTS: usize = 8;
/// Incumbent cases one pass has a new judge score; each is a paid call.
pub const SHADOW_CASES: usize = 64;

/// A judge's answer, as far as these rules read it (old `model_decision::DecisionAnswer`).
#[derive(Debug, Clone, PartialEq)]
pub enum JudgeAnswer {
    YesNo(bool),
    Choice(String),
    Score(f64),
    Abstain,
}

/// One judge and its answer to a case.
#[derive(Debug, Clone, PartialEq)]
pub struct JudgeShadowAnswer {
    pub judge: String,
    pub answer: JudgeAnswer,
}

/// One case of a family: did the shadow judge diverge from the incumbent?
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DivergenceCase {
    pub source_family: String,
    pub diverged: bool,
}

/// Whether the shadow judge may govern.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakeoverVerdict {
    /// Divergence sits within the allowed rate in every family: the new judge governs.
    TakeOver,
    /// Divergence exceeds it somewhere: the incumbent holds.
    Hold,
    /// Too few cases, or nothing to compare with: the incumbent holds, no automatic takeover.
    Unknown,
}

/// The Wilson score interval's upper end for `successes` of `n` at [`WILSON_Z`]; 1 when `n` is 0.
pub fn wilson_upper(successes: u32, n: u32) -> f64 {
    if n == 0 {
        return 1.0;
    }
    let n = f64::from(n);
    let p = f64::from(successes) / n;
    let z2 = WILSON_Z * WILSON_Z;
    let centre = p + z2 / (2.0 * n);
    let margin = WILSON_Z * (p * (1.0 - p) / n + z2 / (4.0 * n * n)).sqrt();
    ((centre + margin) / (1.0 + z2 / n)).clamp(0.0, 1.0)
}

/// The takeover ladder. `allowed` is the incumbent's retest noise (its mean, when it has runs) or the owner's
/// pinned divergence rate; `None` is Unknown. A family with fewer than `min_cases_per_family` cases (at least 1) is
/// Unknown. The old judge never settles a disagreement.
pub fn takeover_verdict(
    cases: &[DivergenceCase],
    allowed: Option<f64>,
    min_cases_per_family: u32,
) -> TakeoverVerdict {
    let Some(allowed) = allowed.filter(|rate| rate.is_finite()) else {
        return TakeoverVerdict::Unknown;
    };
    let mut families: BTreeMap<&str, (u32, u32)> = BTreeMap::new();
    for case in cases {
        let entry = families
            .entry(case.source_family.as_str())
            .or_insert((0, 0));
        entry.0 = entry.0.saturating_add(1);
        entry.1 = entry.1.saturating_add(u32::from(case.diverged));
    }
    if families.is_empty()
        || families
            .values()
            .any(|(n, _)| *n < min_cases_per_family.max(1))
    {
        return TakeoverVerdict::Unknown;
    }
    let worst = families
        .values()
        .map(|(n, k)| wilson_upper(*k, *n))
        .fold(0.0_f64, f64::max);
    if worst <= allowed {
        TakeoverVerdict::TakeOver
    } else {
        TakeoverVerdict::Hold
    }
}

/// The same answer, or two scores within `agreement` ([`SCORE_AGREEMENT`] by default). Two retest answers that do not agree are a flip.
pub fn answers_agree(first: &JudgeAnswer, second: &JudgeAnswer, agreement: f64) -> bool {
    match (first, second) {
        (JudgeAnswer::Score(a), JudgeAnswer::Score(b)) => (a - b).abs() <= agreement,
        _ => first == second,
    }
}

/// A settled share as an answer to the case's question: the share for a score, whether it is at least half for a
/// yes-or-no.
pub fn share_as_answer(like: &JudgeAnswer, rate: f64) -> JudgeAnswer {
    match like {
        JudgeAnswer::YesNo(_) => JudgeAnswer::YesNo(rate >= 0.5),
        _ => JudgeAnswer::Score(rate),
    }
}

/// The judge whose answer `reference` bears out: the strictly nearer score when every answer is a score, else the
/// only answer that agrees with it. `None` for a tie.
pub fn sides_with(
    answers: &[JudgeShadowAnswer],
    reference: &JudgeAnswer,
    agreement: f64,
) -> Option<String> {
    if let JudgeAnswer::Score(truth) = reference {
        let mut near: Vec<(f64, &JudgeShadowAnswer)> = answers
            .iter()
            .filter_map(|answer| match answer.answer {
                JudgeAnswer::Score(score) => Some(((score - truth).abs(), answer)),
                _ => None,
            })
            .collect();
        if near.len() == answers.len() {
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            return match near.as_slice() {
                [(best, answer), (next, _), ..] if best < next => Some(answer.judge.clone()),
                [(_, answer)] => Some(answer.judge.clone()),
                _ => None,
            };
        }
    }
    let mut agreeing = answers
        .iter()
        .filter(|answer| answers_agree(&answer.answer, reference, agreement));
    match (agreeing.next(), agreeing.next()) {
        (Some(only), None) => Some(only.judge.clone()),
        _ => None,
    }
}

/// A tie-breaker's answer settles a disagreement only when it is not one of the two judges: the old judge would
/// side with itself.
pub fn tie_breaker_sides_with(
    answers: &[JudgeShadowAnswer],
    third: &JudgeShadowAnswer,
    agreement: f64,
) -> Option<String> {
    if answers.iter().any(|answer| answer.judge == third.judge) {
        return None;
    }
    sides_with(answers, &third.answer, agreement)
}

/// What settled a disagreement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettledBy {
    Open,
    /// The owner's pick.
    Pick,
    /// A settled outcome.
    Outcome,
    /// A third judge.
    TieBreaker,
}

/// Cases sided with `judge`; with `anchors_only`, only those a pick or a settled outcome sided.
pub fn count_sided<'a>(
    cases: impl IntoIterator<Item = (&'a Option<String>, SettledBy)>,
    judge: &str,
    anchors_only: bool,
) -> usize {
    cases
        .into_iter()
        .filter(|(_, settled_by)| {
            !anchors_only || matches!(settled_by, SettledBy::Pick | SettledBy::Outcome)
        })
        .filter(|(sided_with, _)| sided_with.as_deref() == Some(judge))
        .count()
}

/// Where an edit of the judge's rubric left a person's label (old `JudgeLabelRecheck`). A label is append-only: an
/// edit marks it for a re-check and never changes the pick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelRecheck {
    /// No edit pending since it was picked or last found fitting.
    None,
    /// Stamped by the edit: still in the anchor until the next pass checks it.
    Pending { rubric: [u8; 32] },
    /// Found conflicting or unclear: out of the anchor until its person answers.
    Waiting { rubric: [u8; 32] },
    /// Its person said it still fits: back in the anchor.
    Kept { rubric: [u8; 32] },
    /// Its person said it does not: out for good; the case is asked again.
    Replaced { rubric: [u8; 32] },
}

impl LabelRecheck {
    /// The pick is in its target's anchor: every label but one waiting for, or replaced by, its person's re-grade.
    pub const fn in_anchor(self) -> bool {
        !matches!(self, Self::Waiting { .. } | Self::Replaced { .. })
    }

    /// A check against the pinned `rubric` is owed: stamped under it, or kept by its person under an earlier one.
    pub fn recheck_due(self, rubric: [u8; 32]) -> bool {
        match self {
            Self::Pending { rubric: stamped } => stamped == rubric,
            Self::Kept { rubric: kept } => kept != rubric,
            Self::None | Self::Waiting { .. } | Self::Replaced { .. } => false,
        }
    }
}

/// A text of an ask or a pick: not blank, at most `limit_bytes` long.
pub fn label_text_valid(value: &str, limit_bytes: usize) -> bool {
    !value.trim().is_empty() && value.len() <= limit_bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn family(name: &str, n: u32, diverged: u32) -> Vec<DivergenceCase> {
        (0..n)
            .map(|i| DivergenceCase {
                source_family: name.into(),
                diverged: i < diverged,
            })
            .collect()
    }

    #[test]
    fn the_wilson_quantile_stays_one_point_six_four_five() {
        assert_eq!(WILSON_Z, 1.645);
        let upper = wilson_upper(0, 10);
        assert!((upper - 0.2129).abs() < 1e-3, "{upper}");
        assert_eq!(wilson_upper(0, 0), 1.0);
    }

    #[test]
    fn a_new_judge_takes_over_only_within_the_noise_in_every_family() {
        let quiet: Vec<_> = family("mail", 40, 0)
            .into_iter()
            .chain(family("notes", 40, 0))
            .collect();
        assert_eq!(
            takeover_verdict(&quiet, Some(0.1), MIN_CASES_PER_FAMILY),
            TakeoverVerdict::TakeOver
        );
        let loud: Vec<_> = family("mail", 40, 0)
            .into_iter()
            .chain(family("notes", 40, 10))
            .collect();
        assert_eq!(
            takeover_verdict(&loud, Some(0.1), MIN_CASES_PER_FAMILY),
            TakeoverVerdict::Hold
        );
        let thin: Vec<_> = family("mail", 40, 0)
            .into_iter()
            .chain(family("notes", 7, 0))
            .collect();
        assert_eq!(
            takeover_verdict(&thin, Some(0.1), MIN_CASES_PER_FAMILY),
            TakeoverVerdict::Unknown
        );
        assert_eq!(
            takeover_verdict(&quiet, None, MIN_CASES_PER_FAMILY),
            TakeoverVerdict::Unknown
        );
    }

    #[test]
    fn the_nearer_score_or_the_only_agreeing_answer_sides_and_a_tie_does_not() {
        let answers = [
            JudgeShadowAnswer {
                judge: "old@1".into(),
                answer: JudgeAnswer::Score(0.25),
            },
            JudgeShadowAnswer {
                judge: "new@2".into(),
                answer: JudgeAnswer::Score(0.75),
            },
        ];
        assert_eq!(
            sides_with(&answers, &JudgeAnswer::Score(0.7), SCORE_AGREEMENT),
            Some("new@2".into())
        );
        assert_eq!(
            sides_with(&answers, &JudgeAnswer::Score(0.5), SCORE_AGREEMENT),
            None
        );
        let yes_no = [
            JudgeShadowAnswer {
                judge: "old@1".into(),
                answer: JudgeAnswer::YesNo(true),
            },
            JudgeShadowAnswer {
                judge: "new@2".into(),
                answer: JudgeAnswer::YesNo(false),
            },
        ];
        assert_eq!(
            sides_with(&yes_no, &JudgeAnswer::YesNo(false), SCORE_AGREEMENT),
            Some("new@2".into())
        );
        let third = JudgeShadowAnswer {
            judge: "old@1".into(),
            answer: JudgeAnswer::YesNo(true),
        };
        assert_eq!(
            tie_breaker_sides_with(&yes_no, &third, SCORE_AGREEMENT),
            None,
            "the old judge never settles"
        );
        assert!(answers_agree(
            &JudgeAnswer::Score(0.5),
            &JudgeAnswer::Score(0.6),
            SCORE_AGREEMENT
        ));
        assert_eq!(
            share_as_answer(&JudgeAnswer::YesNo(false), 0.5),
            JudgeAnswer::YesNo(true)
        );
    }

    #[test]
    fn only_anchors_count_when_asked_for() {
        let new = Some("new@2".to_owned());
        let cases = [
            (&new, SettledBy::Pick),
            (&new, SettledBy::TieBreaker),
            (&None, SettledBy::Open),
        ];
        assert_eq!(count_sided(cases, "new@2", false), 2);
        assert_eq!(count_sided(cases, "new@2", true), 1);
    }

    #[test]
    fn a_rubric_edit_marks_a_label_and_never_drops_a_kept_one() {
        let (old, new) = ([1; 32], [2; 32]);
        assert!(LabelRecheck::Pending { rubric: new }.in_anchor());
        assert!(LabelRecheck::Pending { rubric: new }.recheck_due(new));
        assert!(!LabelRecheck::Waiting { rubric: new }.in_anchor());
        assert!(LabelRecheck::Kept { rubric: old }.recheck_due(new));
        assert!(!LabelRecheck::Kept { rubric: new }.recheck_due(new));
        assert!(!LabelRecheck::Replaced { rubric: old }.in_anchor());
        assert!(
            label_text_valid("a pick", 8)
                && !label_text_valid("  ", 8)
                && !label_text_valid("too long", 4)
        );
    }
}
