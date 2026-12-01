// PORTED FROM crates/oneiron/src/skill_attribution/split.rs @ fc850abbb26
// validate_share_vector: PORTED FROM crates/oneiron/src/edit_distance/attribution/taxonomy.rs @ fc850abbb26
//! The one split path both lanes judge through: one answer per changed region in, the shares over the six labels
//! out, with the lane's labels and the unclear floor applied here and nowhere else.

use crate::labels::{HunkAnswer, JudgedLane, LabelShare, LabelSplit, OutcomeLabel, UnclearNote, UnclearReason};

/// The most regions one outcome may be cut into. A ceiling that keeps the process alive, not a policy: the caller
/// chooses the count.
pub const MAX_REGIONS: usize = 4096;

/// Why a set of answers makes no split.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitRefusal {
    /// The masses do not line up with the regions shown.
    MassesMisaligned,
    /// The judge answered a different number of regions than it was shown.
    AnswerCountMismatch,
    /// A doubt (no label fits, or under the floor) came without a note saying why.
    DoubtWithoutNote,
    /// More regions than [`MAX_REGIONS`].
    TooManyRegions,
}

impl SplitRefusal {
    /// The refusal's word.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::MassesMisaligned => "attribution.masses_misaligned",
            Self::AnswerCountMismatch => "attribution.answer_count_mismatch",
            Self::DoubtWithoutNote => "attribution.doubt_without_note",
            Self::TooManyRegions => "attribution.too_many_regions",
        }
    }
}

/// The floor as the judge's confidence reads it, from the Setting `attribution.unclear.under` (per mille, clamped
/// to `0..=1000`).
#[must_use]
pub fn floor_from_per_mille(per_mille: i64) -> f32 {
    // The clamp keeps the value inside 0..=1000, which an f32 holds exactly.
    #[expect(clippy::cast_precision_loss, reason = "a value in 0..=1000 is exact in f32")]
    let value = per_mille.clamp(0, 1000) as f32;
    value / 1000.0
}

/// A settled cause's split: its one label, certain, on every region. `masses` holds one edit mass per changed
/// region; an outcome with no edit passes none and is one region.
///
/// # Errors
///
/// As [`split_from_answers`].
pub fn settled_split(
    lane: JudgedLane,
    label: OutcomeLabel,
    masses: &[f64],
    floor: f32,
) -> Result<LabelSplit, SplitRefusal> {
    let answers = vec![HunkAnswer::certain(label); masses.len().max(1)];
    split_from_answers(lane, masses, answers, floor)
}

/// Folds one answer per region into the shares over the six labels.
///
/// Each region weighs its share of the edit mass; with no edit, or an edit that measures nothing, the regions weigh
/// alike. A region lands `unclear` when the judge said so, held its label below `floor` (or gave no usable
/// confidence at all, whatever the floor), or named a label its lane does not admit. The first two are the judge's
/// own doubt and must carry a note; a label outside the lane is this pack's rule and holds with its reason and the
/// label the judge named. The same path takes a person's scripted labels: no share is ever stamped by a caller.
///
/// # Errors
///
/// [`SplitRefusal::AnswerCountMismatch`] when the answers cover another number of regions,
/// [`SplitRefusal::DoubtWithoutNote`] for a doubt with no note, [`SplitRefusal::TooManyRegions`] past the ceiling.
pub fn split_from_answers(
    lane: JudgedLane,
    masses: &[f64],
    answers: Vec<HunkAnswer>,
    floor: f32,
) -> Result<LabelSplit, SplitRefusal> {
    let regions = masses.len().max(1);
    if regions > MAX_REGIONS {
        return Err(SplitRefusal::TooManyRegions);
    }
    if answers.len() != regions {
        return Err(SplitRefusal::AnswerCountMismatch);
    }
    let total: f64 = masses.iter().sum();
    let weights: Vec<f64> = if total > 0.0 {
        masses.iter().map(|mass| mass / total).collect()
    } else {
        #[expect(clippy::cast_precision_loss, reason = "a region count under MAX_REGIONS is exact in f64")]
        let even = 1.0 / regions as f64;
        vec![even; regions]
    };

    let mut by_label = [0.0_f64; OutcomeLabel::ALL.len()];
    let mut unclear = Vec::new();
    let mut labels = Vec::with_capacity(regions);
    for (weight, answer) in weights.into_iter().zip(answers) {
        if weight <= 0.0 {
            // A region that weighs nothing holds no share; its label stands as answered, held by the same rule.
            labels.push(match held_reason(lane, answer.label, answer.confidence, floor) {
                Some(_) => OutcomeLabel::Unclear,
                None => answer.label,
            });
            continue;
        }
        let confidence = if answer.confidence.is_finite() { answer.confidence.clamp(0.0, 1.0) } else { 0.0 };
        let note = trimmed_note(answer.note);
        let reason = held_reason(lane, answer.label, answer.confidence, floor);
        if matches!(reason, Some(UnclearReason::NoLabelFits | UnclearReason::BelowFloor)) && note.is_none() {
            return Err(SplitRefusal::DoubtWithoutNote);
        }
        let label = if reason.is_some() { OutcomeLabel::Unclear } else { answer.label };
        by_label[label.slot()] += weight;
        labels.push(label);
        if let Some(reason) = reason {
            unclear.push(UnclearNote {
                reason,
                leaning: (answer.label != OutcomeLabel::Unclear).then_some(answer.label),
                confidence,
                share: narrow(weight),
                note,
            });
        }
    }
    let shares = OutcomeLabel::ALL
        .into_iter()
        .zip(by_label)
        .filter(|(_, share)| *share > 0.0)
        .map(|(label, share)| LabelShare { label, share: narrow(share) })
        .collect();
    Ok(LabelSplit { shares, unclear, regions: labels })
}

/// Why one answer lands `unclear`, or `None` when its label stands: the judge said so, named a label its lane does
/// not admit, or gave no usable confidence or one below `floor`. Equal to the floor stands. A confidence that is not
/// a number is no confidence: it holds even under a floor the owner set at zero.
#[must_use]
pub fn held_reason(lane: JudgedLane, label: OutcomeLabel, confidence: f32, floor: f32) -> Option<UnclearReason> {
    if label == OutcomeLabel::Unclear {
        Some(UnclearReason::NoLabelFits)
    } else if !label.admitted_in(lane) {
        Some(UnclearReason::OutsideLane)
    } else if !confidence.is_finite() || confidence.clamp(0.0, 1.0) < floor {
        Some(UnclearReason::BelowFloor)
    } else {
        None
    }
}

/// Validates a share vector a person supplied before any judgment is written: at least one label, every share a
/// finite fraction in `0..=1`, no label named twice, and the shares summing to one within a thousandth. A malformed
/// vector is refused, never renormalized into a charge nobody stated.
///
/// # Errors
///
/// The word of the broken rule.
pub fn validate_share_vector(shares: &[(OutcomeLabel, f32)]) -> Result<(), &'static str> {
    if shares.is_empty() {
        return Err("attribution.shares_empty");
    }
    let mut seen = [false; OutcomeLabel::ALL.len()];
    let mut total = 0.0_f64;
    for (label, share) in shares {
        if !share.is_finite() || !(0.0..=1.0).contains(share) {
            return Err("attribution.share_not_a_fraction");
        }
        if std::mem::replace(&mut seen[label.slot()], true) {
            return Err("attribution.share_label_twice");
        }
        total += f64::from(*share);
    }
    if (total - 1.0).abs() > 0.001 {
        return Err("attribution.shares_not_one");
    }
    Ok(())
}

#[expect(clippy::cast_possible_truncation, reason = "a unit-interval share narrowed to the stored f32")]
fn narrow(share: f64) -> f32 {
    share.clamp(0.0, 1.0) as f32
}

/// The judge's note, trimmed; an empty note is no note. The note is kept whole: its size is the spine's to measure
/// against `attribution.lesson.note_bytes` and the row's limits.
fn trimmed_note(note: Option<String>) -> Option<String> {
    let note = note?;
    let trimmed = note.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn label_strategy() -> impl Strategy<Value = OutcomeLabel> {
        proptest::sample::select(OutcomeLabel::ALL.to_vec())
    }

    proptest! {
        /// The shares of one outcome sum to one, whatever the masses, labels and confidences.
        #[test]
        fn shares_of_one_outcome_sum_to_one(
            regions in proptest::collection::vec((0.0f64..50.0, label_strategy(), 0.0f32..=1.0), 1..12),
            floor in 0.0f32..=1.0,
            amendment in any::<bool>(),
        ) {
            let lane = if amendment { JudgedLane::Amendment } else { JudgedLane::Attempt };
            let masses: Vec<f64> = regions.iter().map(|r| r.0).collect();
            let answers = regions.iter().map(|r| HunkAnswer::with_confidence(r.1, r.2).with_note("why")).collect();
            let split = split_from_answers(lane, &masses, answers, floor).unwrap();
            let total: f32 = split.shares.iter().map(|s| s.share).sum();
            prop_assert!((total - 1.0).abs() < 1e-4, "total {total}");
            prop_assert_eq!(split.regions.len(), masses.len());
        }
    }

    #[test]
    fn a_doubt_without_a_note_is_refused_and_a_note_of_spaces_is_no_note() {
        let answers = vec![HunkAnswer::with_confidence(OutcomeLabel::SkillDefect, 0.2).with_note("   ")];
        assert_eq!(
            split_from_answers(JudgedLane::Attempt, &[], answers, 0.6),
            Err(SplitRefusal::DoubtWithoutNote)
        );
    }

    #[test]
    fn a_preference_in_the_attempt_lane_holds_as_outside_the_lane_without_a_note() {
        let split =
            settled_split(JudgedLane::Attempt, OutcomeLabel::PreferenceShift, &[], 0.6).unwrap();
        assert_eq!(split.sole(), Some(OutcomeLabel::Unclear));
        assert_eq!(split.unclear[0].reason, UnclearReason::OutsideLane);
        assert_eq!(split.unclear[0].leaning, Some(OutcomeLabel::PreferenceShift));
    }

    #[test]
    fn a_confidence_that_is_no_number_holds_even_under_a_floor_of_zero_and_equal_to_the_floor_stands() {
        assert_eq!(
            held_reason(JudgedLane::Amendment, OutcomeLabel::Discovery, f32::NAN, 0.0),
            Some(UnclearReason::BelowFloor)
        );
        assert_eq!(held_reason(JudgedLane::Amendment, OutcomeLabel::Discovery, 0.6, 0.6), None);
    }

    #[test]
    fn regions_weigh_by_mass_and_a_weightless_region_holds_no_share() {
        let answers = vec![
            HunkAnswer::certain(OutcomeLabel::SkillDefect),
            HunkAnswer::certain(OutcomeLabel::ExecutionLapse),
            HunkAnswer::with_confidence(OutcomeLabel::Discovery, 0.1),
        ];
        let split = split_from_answers(JudgedLane::Amendment, &[3.0, 1.0, 0.0], answers, 0.5).unwrap();
        assert!((split.share_of(OutcomeLabel::SkillDefect) - 0.75).abs() < 1e-6);
        assert!((split.share_of(OutcomeLabel::ExecutionLapse) - 0.25).abs() < 1e-6);
        assert_eq!(split.regions[2], OutcomeLabel::Unclear);
        assert!(split.unclear.is_empty());
        assert_eq!(
            split_from_answers(JudgedLane::Amendment, &[1.0], vec![], 0.5),
            Err(SplitRefusal::AnswerCountMismatch)
        );
    }

    #[test]
    fn a_share_vector_is_refused_not_renormalized() {
        assert_eq!(validate_share_vector(&[]), Err("attribution.shares_empty"));
        assert_eq!(
            validate_share_vector(&[(OutcomeLabel::SkillDefect, 0.5), (OutcomeLabel::SkillDefect, 0.5)]),
            Err("attribution.share_label_twice")
        );
        assert_eq!(validate_share_vector(&[(OutcomeLabel::Discovery, 0.9)]), Err("attribution.shares_not_one"));
        assert_eq!(validate_share_vector(&[(OutcomeLabel::Discovery, f32::NAN)]), Err("attribution.share_not_a_fraction"));
        assert_eq!(
            validate_share_vector(&[(OutcomeLabel::Discovery, 0.4), (OutcomeLabel::Environment, 0.6)]),
            Ok(())
        );
        assert!((floor_from_per_mille(600) - 0.6).abs() < f32::EPSILON);
        assert!((floor_from_per_mille(5000) - 1.0).abs() < f32::EPSILON);
    }
}
