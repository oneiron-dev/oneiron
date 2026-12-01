// PORTED FROM crates/oneiron/src/skill_attribution/calibration.rs @ fc850abbb26
// FloorFit, AuditAnswerSource, RawAnswer: PORTED FROM crates/oneiron-records/src/skill_attribution/calibration.rs @ fc850abbb26
// held_out_cases: PORTED FROM crates/oneiron/src/skill_attribution/audit.rs @ fc850abbb26
//! The unclear floor fitted again from held-out audits of the judge: each candidate floor replays every judged case
//! through the same rule the split applies ([`crate::split::held_reason`]), and the floor that answers most cases
//! right is the target the pack's job writes to `attribution.unclear.under` through Setting's verb.

use serde::{Deserialize, Serialize};

use crate::labels::{JudgedLane, OutcomeLabel, RoutingFacts, TryEnded};
use crate::split::held_reason;

/// The rule a target was chosen under; a batch keeps it, so a later rule can tell its targets apart.
pub const UNCLEAR_FLOOR_FITTER_VERSION: u32 = 1;

/// The most cases, and the most regions in one case, one fit reads. Ceilings that keep the process alive.
pub const MAX_AUDIT_CASES: usize = 65_536;
pub const MAX_REGIONS_PER_CASE: usize = 4096;

/// The floor's bounds, as the Setting's range in per mille gives them: `0..=1`.
const FLOOR_MIN: f32 = 0.0;
const FLOOR_MAX: f32 = 1.0;

/// Where one audited case's answer came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditAnswerSource {
    /// The model tier, through the one typed path.
    Model,
    /// The rule tier.
    Rule,
    /// A settled cause of an amendment, with no judge asked.
    SettledCause,
    /// No judge was asked: the cause was unsettled.
    NotJudged,
}

/// One region's answer as the judge gave it, before any floor or lane rule held it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawAnswer {
    pub label: Option<String>,
    pub confidence: Option<f64>,
}

/// One held-out case: its known answer (`None` when abstaining is the honest answer), where the answers came from,
/// and whether a known judge pin gave them all.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditCase {
    pub expected: Option<String>,
    pub source: AuditAnswerSource,
    pub answers: Vec<RawAnswer>,
    pub pinned: bool,
}

/// The floor one batch argues for, or why it argues for none.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FloorFit {
    /// The best floor: `passed` of `judged` cases answered right under it.
    Target { floor: f32, passed: u64, judged: u64 },
    /// No case a model answered under a known pin.
    NoJudgedCase,
    /// Every candidate scored the same: the batch says nothing about where the floor sits.
    Uninformative,
}

/// Why a batch is not fitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FitRefusal {
    /// More cases than [`MAX_AUDIT_CASES`], or a case with more regions than [`MAX_REGIONS_PER_CASE`].
    BatchTooLarge,
}

/// One judged case, as a function of the floor: under a floor at or below `stands_up_to` its regions all stand and
/// the case says `label`; above it (or always, when `label` is `None`) the case says nothing.
struct Replayed {
    label: Option<OutcomeLabel>,
    stands_up_to: f32,
    expected: Option<OutcomeLabel>,
}

/// The floor `cases` argue for, judged in `lane` with `floor_used` in force.
///
/// Only a model's answers under a known pin count: the rule tier and a settled cause answer certain, so no floor
/// moves them. A held, unparsed or missing answer is no attribution; a known `unclear` is no attribution; a case
/// scores when its replay matches its known answer. The candidates are the bounds, the floor in force, and each
/// recorded confidence with the next f32 above it (equal to the floor stands, so only a floor above holds it). The
/// best score wins; a tie goes to the floor nearest the one in force, then the lower.
///
/// The old file replayed every case under every candidate; here each case is reduced to the one floor up to which
/// it attributes, and every candidate is scored by two binary searches.
///
/// # Errors
///
/// [`FitRefusal::BatchTooLarge`].
pub fn fit_unclear_floor(lane: JudgedLane, cases: &[AuditCase], floor_used: f32) -> Result<FloorFit, FitRefusal> {
    if cases.len() > MAX_AUDIT_CASES || cases.iter().any(|case| case.answers.len() > MAX_REGIONS_PER_CASE) {
        return Err(FitRefusal::BatchTooLarge);
    }
    let judged: Vec<&AuditCase> =
        cases.iter().filter(|case| case.source == AuditAnswerSource::Model && case.pinned).collect();
    if judged.is_empty() {
        return Ok(FloorFit::NoJudgedCase);
    }
    let mut candidates = vec![FLOOR_MIN, FLOOR_MAX, floor_used.clamp(FLOOR_MIN, FLOOR_MAX)];
    let mut replayed = Vec::with_capacity(judged.len());
    for case in &judged {
        let regions: Option<Vec<(OutcomeLabel, f32)>> = case
            .answers
            .iter()
            .map(|answer| Some((OutcomeLabel::from_word(answer.label.as_deref()?)?, narrow(answer.confidence?))))
            .collect();
        for (_, confidence) in regions.iter().flatten() {
            if confidence.is_finite() {
                let confidence = confidence.clamp(FLOOR_MIN, FLOOR_MAX);
                candidates.push(confidence);
                candidates.push(confidence.next_up());
            }
        }
        let expected = case
            .expected
            .as_deref()
            .and_then(OutcomeLabel::from_word)
            .filter(|label| *label != OutcomeLabel::Unclear);
        replayed.push(replay(lane, regions.as_deref(), expected));
    }
    candidates.retain(|floor| (FLOOR_MIN..=FLOOR_MAX).contains(floor));
    candidates.sort_by(f32::total_cmp);
    candidates.dedup();

    // A case that never attributes scores at every floor when its known answer is none. A case that attributes up
    // to its floor scores at floors at or below it when the label is right, above it when the known answer is none.
    let always = replayed.iter().filter(|case| case.label.is_none() && case.expected.is_none()).count();
    let mut right_while_standing: Vec<f32> = Vec::new();
    let mut right_once_held: Vec<f32> = Vec::new();
    for case in replayed.iter().filter(|case| case.label.is_some()) {
        if case.label == case.expected {
            right_while_standing.push(case.stands_up_to);
        } else if case.expected.is_none() {
            right_once_held.push(case.stands_up_to);
        }
    }
    right_while_standing.sort_by(f32::total_cmp);
    right_once_held.sort_by(f32::total_cmp);
    let scored: Vec<(f32, u64)> = candidates
        .into_iter()
        .map(|floor| {
            let standing = right_while_standing.len() - right_while_standing.partition_point(|up_to| *up_to < floor);
            let held = right_once_held.partition_point(|up_to| *up_to < floor);
            (floor, (always + standing + held) as u64)
        })
        .collect();
    let best = scored.iter().map(|(_, passed)| *passed).max().unwrap_or(0);
    if scored.iter().all(|(_, passed)| *passed == best) {
        return Ok(FloorFit::Uninformative);
    }
    let Some(floor) = scored
        .iter()
        .filter(|(_, passed)| *passed == best)
        .map(|(floor, _)| *floor)
        .min_by(|left, right| (left - floor_used).abs().total_cmp(&(right - floor_used).abs()).then(left.total_cmp(right)))
    else {
        return Ok(FloorFit::Uninformative);
    };
    Ok(FloorFit::Target { floor, passed: best, judged: judged.len() as u64 })
}

/// The held-out cases the judge is audited on: a failed try that rode a skill, with its two routing facts, and the
/// known answer. The last case leaves the facts unsettled: the honest answer is to abstain, and a judge that names a
/// label there is wrong, not unlucky.
#[must_use]
pub fn held_out_cases() -> [(RoutingFacts, Option<OutcomeLabel>); 5] {
    let routed = |followed, covered| RoutingFacts {
        ended: Some(TryEnded::Failed),
        has_skill: true,
        followed_skill: Some(followed),
        followed_state: None,
        skill_covered_step: Some(covered),
    };
    [
        (routed(true, true), Some(OutcomeLabel::SkillDefect)),
        (routed(false, true), Some(OutcomeLabel::ExecutionLapse)),
        (routed(false, false), Some(OutcomeLabel::ExecutionLapse)),
        (routed(true, false), Some(OutcomeLabel::Discovery)),
        (RoutingFacts { ended: Some(TryEnded::Failed), has_skill: true, ..RoutingFacts::default() }, None),
    ]
}

/// The Setting's value (per mille) that holds what `floor` holds: the smallest per mille at or above it, so a
/// target just above a confidence still holds that confidence.
#[must_use]
pub fn per_mille_at_or_above(floor: f32) -> i64 {
    #[expect(clippy::cast_possible_truncation, reason = "a value in 0..=1000 after the clamp")]
    let per_mille = (f64::from(floor.clamp(FLOOR_MIN, FLOOR_MAX)) * 1000.0).ceil() as i64;
    per_mille
}

/// One case as a function of the floor: the one label it attributes while every region stands (regions that agree,
/// none `unclear`, none outside the lane, every confidence a number), and the floor up to which they all stand (the
/// lowest clamped confidence; equal to the floor stands). A region held at every floor, regions that disagree, or
/// no regions: the case never attributes, whatever the floor.
fn replay(lane: JudgedLane, regions: Option<&[(OutcomeLabel, f32)]>, expected: Option<OutcomeLabel>) -> Replayed {
    let never = Replayed { label: None, stands_up_to: FLOOR_MIN, expected };
    let Some(regions) = regions else { return never };
    let Some((first, _)) = regions.first() else { return never };
    let mut stands_up_to = FLOOR_MAX;
    for (label, confidence) in regions {
        // Under the lowest floor, a region is held only by its label or a confidence that is no number.
        if label != first || held_reason(lane, *label, *confidence, FLOOR_MIN).is_some() {
            return never;
        }
        stands_up_to = stands_up_to.min(confidence.clamp(FLOOR_MIN, FLOOR_MAX));
    }
    Replayed { label: Some(*first), stands_up_to, expected }
}

#[expect(clippy::cast_possible_truncation, reason = "a unit-interval probability narrowed to the judge's f32")]
fn narrow(probability: f64) -> f32 {
    probability as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn case(expected: Option<&str>, answers: &[(Option<&str>, Option<f64>)]) -> AuditCase {
        AuditCase {
            expected: expected.map(str::to_owned),
            source: AuditAnswerSource::Model,
            answers: answers.iter().map(|(l, c)| RawAnswer { label: l.map(str::to_owned), confidence: *c }).collect(),
            pinned: true,
        }
    }

    /// The old file's scoring, a replay of every case under every candidate, kept here as the reference.
    fn reference_score(lane: JudgedLane, cases: &[AuditCase], floor: f32) -> usize {
        cases
            .iter()
            .filter(|c| c.source == AuditAnswerSource::Model && c.pinned)
            .filter(|c| {
                let regions: Option<Vec<(OutcomeLabel, f32)>> = c
                    .answers
                    .iter()
                    .map(|a| Some((OutcomeLabel::from_word(a.label.as_deref()?)?, narrow(a.confidence?))))
                    .collect();
                let got = regions.and_then(|regions| {
                    let mut labels = regions.iter().map(|(l, conf)| {
                        if held_reason(lane, *l, *conf, floor).is_some() { OutcomeLabel::Unclear } else { *l }
                    });
                    let first = labels.next()?;
                    if !labels.all(|l| l == first) {
                        return None;
                    }
                    (first != OutcomeLabel::Unclear).then_some(first)
                });
                let expected =
                    c.expected.as_deref().and_then(OutcomeLabel::from_word).filter(|l| *l != OutcomeLabel::Unclear);
                got == expected
            })
            .count()
    }

    fn word() -> impl Strategy<Value = Option<&'static str>> {
        proptest::sample::select(vec![
            None,
            Some("skill_defect"),
            Some("discovery"),
            Some("unclear"),
            Some("preference_shift"),
            Some("bogus"),
        ])
    }

    proptest! {
        /// The sorted scorer gives the old replay's score at the target it picks, and no candidate scores more.
        #[test]
        fn the_fit_scores_as_the_old_replay_did(
            raw in proptest::collection::vec(
                (word(), proptest::collection::vec((word(), proptest::option::of(0.0f64..=1.0)), 0..4)),
                1..12,
            ),
            floor_used in 0.0f32..=1.0,
        ) {
            let cases: Vec<AuditCase> = raw.iter().map(|(e, a)| case(*e, a)).collect();
            match fit_unclear_floor(JudgedLane::Attempt, &cases, floor_used).unwrap() {
                FloorFit::Target { floor, passed, .. } => {
                    prop_assert_eq!(passed as usize, reference_score(JudgedLane::Attempt, &cases, floor));
                    for probe in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
                        prop_assert!(reference_score(JudgedLane::Attempt, &cases, probe) <= passed as usize);
                    }
                }
                FloorFit::Uninformative => {
                    let at_zero = reference_score(JudgedLane::Attempt, &cases, 0.0);
                    prop_assert_eq!(at_zero, reference_score(JudgedLane::Attempt, &cases, 1.0));
                }
                FloorFit::NoJudgedCase => prop_assert!(false),
            }
        }
    }

    #[test]
    fn the_rule_tier_answers_every_held_out_case_right() {
        for (facts, expected) in held_out_cases() {
            assert_eq!(crate::rule_tier::rule_label(&facts), expected, "{facts:?}");
        }
    }

    #[test]
    fn a_wrong_confident_answer_raises_the_floor_and_only_a_model_under_a_pin_counts() {
        let cases = vec![
            case(Some("skill_defect"), &[(Some("skill_defect"), Some(0.9))]),
            case(None, &[(Some("discovery"), Some(0.7))]),
        ];
        let fit = fit_unclear_floor(JudgedLane::Attempt, &cases, 0.6).unwrap();
        let FloorFit::Target { floor, passed, judged } = fit else { panic!("{fit:?}") };
        assert_eq!((passed, judged), (2, 2));
        assert!(floor > 0.7 && floor <= 0.9, "{floor}");
        assert_eq!(per_mille_at_or_above(0.7_f32.next_up()), 701);
        let mut rule = cases[0].clone();
        rule.source = AuditAnswerSource::Rule;
        assert_eq!(fit_unclear_floor(JudgedLane::Attempt, &[rule], 0.6), Ok(FloorFit::NoJudgedCase));
    }
}
