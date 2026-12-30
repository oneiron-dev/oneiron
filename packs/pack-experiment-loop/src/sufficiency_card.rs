// PORTED FROM crates/oneiron/src/skill_optimize/eval_set/sufficiency.rs @ fc850abbb26
//! The sufficiency card: is a candidate not worse, worse, or unknown, on a case set?
//!
//! A candidate is not worse when the family-grouped interval's low end exceeds minus the margin. The seat's retest
//! noise is the default margin and the owner may only make it stricter. It reads unknown when the interval spans the
//! margin, a floor slice has too few families, or the set, the rubric or the canary moved; an unknown card never
//! approves. A label is asked for only when a real decision waits on a set too small. The ask's row and its route
//! (`tasks.ask`) are the spine's.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The longest text of a label ask (its decision reference and each option), in bytes.
pub const LABEL_ASK_TEXT_MAX_BYTES: usize = 512;
/// Floor slices one card reads, at most. A ceiling of this port.
pub const FLOOR_SLICES_MAX: usize = 256;

/// The measurements a card is read from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SufficiencyInput {
    /// Independent source families in the set.
    pub families: u32,
    /// Families per floor slice.
    pub floor_slices: BTreeMap<String, u32>,
    /// The fewest families a floor slice needs: the target's or the owner's policy, never a default here.
    pub min_families_per_slice: u32,
    /// The seat's retest noise, the default margin.
    pub retest_noise: Option<f64>,
    /// The owner's margin; it can only be stricter than the noise.
    pub owner_margin: Option<f64>,
    /// Candidate minus incumbent on identical cases, grouped by family.
    pub paired_interval: Option<(f64, f64)>,
    pub detectable_effect: Option<f64>,
    /// The set or the rubric moved since the incumbent was measured.
    pub set_changed: bool,
    pub rubric_changed: bool,
    /// The seat's unrewarded canary moved apart from the measured axis; `None` when none was measured.
    pub canary_diverged: Option<bool>,
}

/// Why a card reads unknown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnknownReason {
    NoRetestNoise,
    NoInterval,
    IntervalSpansMargin,
    TooFewFamilies { slice: String, families: u32 },
    SetChanged,
    RubricChanged,
    CanaryDiverged,
    NoCanary,
}

impl UnknownReason {
    /// More labelled cases could settle it.
    pub const fn labels_help(&self) -> bool {
        matches!(
            self,
            Self::NoInterval | Self::IntervalSpansMargin | Self::TooFewFamilies { .. }
        )
    }
}

/// What the card says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SufficiencyVerdict {
    NotWorse,
    Worse,
    Unknown(Vec<UnknownReason>),
}

/// A card and the margin in force.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SufficiencyCard {
    pub input: SufficiencyInput,
    /// The noise, or the owner's stricter margin.
    pub margin: Option<f64>,
    pub verdict: SufficiencyVerdict,
}

impl SufficiencyCard {
    /// Only a not-worse card lets a decision go on without a person.
    pub fn approves(&self) -> bool {
        self.verdict == SufficiencyVerdict::NotWorse
    }
}

/// Why a card or an ask is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SufficiencyRefusal {
    /// A negative or non-finite noise, margin or effect.
    MeasurementNegative,
    /// A reversed or non-finite interval.
    IntervalInvalid,
    /// More than [`FLOOR_SLICES_MAX`] floor slices.
    TooManySlices,
    /// A blank or over-long text, or two identical options.
    AskTextInvalid,
}

fn non_negative(value: Option<f64>) -> Result<(), SufficiencyRefusal> {
    if value.is_some_and(|value| !value.is_finite() || value < 0.0) {
        return Err(SufficiencyRefusal::MeasurementNegative);
    }
    Ok(())
}

/// The interval step alone, also used for fixed paired scores with a strict zero margin. A live
/// seat additionally needs the independent retest and canary checks of the full card below.
pub(crate) fn interval_verdict((low, high): (f64, f64), margin: f64) -> SufficiencyVerdict {
    if high <= -margin {
        SufficiencyVerdict::Worse
    } else if low <= -margin {
        SufficiencyVerdict::Unknown(vec![UnknownReason::IntervalSpansMargin])
    } else {
        SufficiencyVerdict::NotWorse
    }
}

/// The card read from its measurements. A comparison that is not like for like (the set or rubric moved, or the
/// canary diverged) reads unknown even when the interval falls below the margin (FIX 4732).
pub fn sufficiency_card(input: SufficiencyInput) -> Result<SufficiencyCard, SufficiencyRefusal> {
    non_negative(input.retest_noise)?;
    non_negative(input.owner_margin)?;
    non_negative(input.detectable_effect)?;
    if input
        .paired_interval
        .is_some_and(|(low, high)| !low.is_finite() || !high.is_finite() || low > high)
    {
        return Err(SufficiencyRefusal::IntervalInvalid);
    }
    if input.floor_slices.len() > FLOOR_SLICES_MAX {
        return Err(SufficiencyRefusal::TooManySlices);
    }
    let margin = input
        .retest_noise
        .map(|noise| input.owner_margin.map_or(noise, |owner| owner.min(noise)));
    let mut unknown = Vec::new();
    if input.set_changed {
        unknown.push(UnknownReason::SetChanged);
    }
    if input.rubric_changed {
        unknown.push(UnknownReason::RubricChanged);
    }
    match input.canary_diverged {
        Some(true) => unknown.push(UnknownReason::CanaryDiverged),
        Some(false) => {}
        None => unknown.push(UnknownReason::NoCanary),
    }
    for (slice, families) in &input.floor_slices {
        if *families < input.min_families_per_slice.max(1) {
            unknown.push(UnknownReason::TooFewFamilies {
                slice: slice.clone(),
                families: *families,
            });
        }
    }
    let mut worse = false;
    match (margin, input.paired_interval) {
        (None, _) => unknown.push(UnknownReason::NoRetestNoise),
        (_, None) => unknown.push(UnknownReason::NoInterval),
        (Some(margin), Some(interval)) => match interval_verdict(interval, margin) {
            SufficiencyVerdict::Worse => worse = true,
            SufficiencyVerdict::Unknown(reasons) => unknown.extend(reasons),
            SufficiencyVerdict::NotWorse => {}
        },
    }
    let like_for_like =
        !input.set_changed && !input.rubric_changed && input.canary_diverged != Some(true);
    let verdict = if worse && like_for_like {
        SufficiencyVerdict::Worse
    } else if unknown.is_empty() {
        SufficiencyVerdict::NotWorse
    } else {
        SufficiencyVerdict::Unknown(unknown)
    };
    Ok(SufficiencyCard {
        input,
        margin,
        verdict,
    })
}

/// Ask for labels only if they could settle every reason a waiting decision is unknown.
/// A wanted ask needs a bounded decision reference and two bounded, distinct options.
pub fn label_ask_wanted(
    card: &SufficiencyCard,
    decision_reference: &str,
    option_a: &str,
    option_b: &str,
) -> Result<bool, SufficiencyRefusal> {
    let SufficiencyVerdict::Unknown(reasons) = &card.verdict else {
        return Ok(false);
    };
    if reasons.is_empty() || !reasons.iter().all(UnknownReason::labels_help) {
        return Ok(false);
    }
    let bounded =
        |text: &str| crate::judge_statistics::label_text_valid(text, LABEL_ASK_TEXT_MAX_BYTES);
    if !bounded(decision_reference)
        || !bounded(option_a)
        || !bounded(option_b)
        || option_a == option_b
    {
        return Err(SufficiencyRefusal::AskTextInvalid);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(interval: (f64, f64)) -> SufficiencyInput {
        SufficiencyInput {
            families: 12,
            floor_slices: [("short".to_owned(), 6)].into(),
            min_families_per_slice: 5,
            retest_noise: Some(0.05),
            owner_margin: None,
            paired_interval: Some(interval),
            detectable_effect: Some(0.02),
            set_changed: false,
            rubric_changed: false,
            canary_diverged: Some(false),
        }
    }

    #[test]
    fn not_worse_worse_and_spanning_the_margin() {
        assert!(sufficiency_card(input((-0.04, 0.1))).unwrap().approves());
        assert_eq!(
            sufficiency_card(input((-0.2, -0.06))).unwrap().verdict,
            SufficiencyVerdict::Worse
        );
        assert_eq!(
            sufficiency_card(input((-0.1, 0.1))).unwrap().verdict,
            SufficiencyVerdict::Unknown(vec![UnknownReason::IntervalSpansMargin])
        );
    }

    #[test]
    fn a_moved_set_reads_unknown_even_below_the_margin() {
        let moved = SufficiencyInput {
            set_changed: true,
            ..input((-0.2, -0.06))
        };
        let card = sufficiency_card(moved).unwrap();
        assert_eq!(
            card.verdict,
            SufficiencyVerdict::Unknown(vec![UnknownReason::SetChanged]),
            "FIX 4732"
        );
        let no_canary = SufficiencyInput {
            canary_diverged: None,
            ..input((-0.04, 0.1))
        };
        assert!(!sufficiency_card(no_canary).unwrap().approves());
    }

    #[test]
    fn label_ask_not_wanted_when_rubric_or_case_set_also_moved() {
        for (rubric_changed, set_changed) in [(true, false), (false, true)] {
            let card = sufficiency_card(SufficiencyInput {
                rubric_changed,
                set_changed,
                ..input((-0.1, 0.1))
            })
            .unwrap();
            assert_eq!(label_ask_wanted(&card, "proposal-1", "A", "B"), Ok(false));
        }
    }

    #[test]
    fn a_label_is_asked_only_when_labels_could_settle_a_waiting_decision() {
        let thin = SufficiencyInput {
            floor_slices: [("short".to_owned(), 2)].into(),
            ..input((-0.04, 0.1))
        };
        let card = sufficiency_card(thin).unwrap();
        assert_eq!(label_ask_wanted(&card, "proposal-1", "A", "B"), Ok(true));
        assert_eq!(
            label_ask_wanted(&card, "proposal-1", "A", "A"),
            Err(SufficiencyRefusal::AskTextInvalid)
        );
        let moved = sufficiency_card(SufficiencyInput {
            rubric_changed: true,
            ..input((-0.04, 0.1))
        })
        .unwrap();
        assert_eq!(
            label_ask_wanted(&moved, "proposal-1", "A", "B"),
            Ok(false),
            "no label fixes a moved rubric"
        );
        assert_eq!(
            sufficiency_card(input((0.1, -0.1))).unwrap_err(),
            SufficiencyRefusal::IntervalInvalid
        );
    }
}
