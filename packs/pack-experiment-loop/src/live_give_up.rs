// PORTED FROM crates/oneiron/src/skill_optimize/gate/live.rs @ fc850abbb26
//! The measured give-up of a live measurement whose primary axis stays inconclusive, and the cost axis as a score.
//!
//! The 5th re-measure pass, or an interval width that stopped shrinking over 2 passes, closes the proposal as
//! Inconclusive. The report, its binding to the basis and the judge are the spine's.

use std::collections::{BTreeMap, BTreeSet};

use crate::goal_vector::InconclusiveGiveUp;

/// Re-measure passes after which an inconclusive primary axis closes its proposal: today's default of the brief's
/// Setting `experiment.stall.ask_after`.
pub const INCONCLUSIVE_GIVE_UP_PASSES: u32 = 5;
/// Passes over which a width that does not shrink closes it early: today's default of `experiment.stall.rounds`.
pub const INCONCLUSIVE_STALL_PASSES: u32 = 2;
/// The cost axis the scorer reports in minutes on every case.
pub const HUMAN_MINUTES_AXIS: &str = "human_minutes";

/// One axis's interval widths in a pass: (incumbent, candidate).
pub type AxisWidths = BTreeMap<String, (f64, f64)>;

/// The previous pass as the stall rule reads it.
#[derive(Debug, Clone, Copy)]
pub struct PreviousPass<'a> {
    pub inconclusive: &'a BTreeSet<String>,
    pub widths: &'a AxisWidths,
    pub stall_streak: u32,
}

/// The stall streak after this pass. A changed inconclusive set is a new question (0); an axis stalled only when
/// NEITHER arm's interval strictly shrank, since separation needs the wider one to shrink.
pub fn next_stall_streak(
    previous: Option<PreviousPass<'_>>,
    inconclusive: &BTreeSet<String>,
    widths: &AxisWidths,
) -> u32 {
    match previous {
        Some(previous)
            if !inconclusive.is_empty()
                && previous.inconclusive == inconclusive
                && inconclusive.iter().all(|axis| {
                    previous.widths.get(axis).is_some_and(|(before, after)| {
                        widths.get(axis).is_some_and(|(now_before, now_after)| {
                            now_before >= before && now_after >= after
                        })
                    })
                }) =>
        {
            previous.stall_streak.saturating_add(1)
        }
        _ => 0,
    }
}

/// Whether the give-up fired for this pass: the pass limit wins when both fire; `None` while passes remain.
/// `prior_inconclusive_passes` counts the standing deferred-inconclusive verdicts of the proposal.
pub fn inconclusive_give_up(
    prior_inconclusive_passes: u32,
    stall_streak: u32,
    give_up_passes: u32,
    stall_passes: u32,
) -> Option<InconclusiveGiveUp> {
    if prior_inconclusive_passes.saturating_add(1) >= give_up_passes {
        Some(InconclusiveGiveUp::Exhausted)
    } else if stall_streak.saturating_add(1) >= stall_passes {
        Some(InconclusiveGiveUp::Stalled)
    } else {
        None
    }
}

/// Observed minutes as scores, larger better: the cheaper arm scores 1 and the other the share of its time the
/// cheaper arm took. No scale is assumed; zero minutes scores 1.
pub fn cost_scores(before_minutes: f64, after_minutes: f64) -> (f32, f32) {
    let least = before_minutes.min(after_minutes);
    let score = |spent: f64| {
        if spent > 0.0 {
            (least / spent) as f32
        } else {
            1.0
        }
    };
    (score(before_minutes), score(after_minutes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fifth_pass_exhausts_and_a_width_that_does_not_shrink_stalls() {
        assert_eq!(
            inconclusive_give_up(4, 0, INCONCLUSIVE_GIVE_UP_PASSES, INCONCLUSIVE_STALL_PASSES),
            Some(InconclusiveGiveUp::Exhausted)
        );
        assert_eq!(
            inconclusive_give_up(4, 1, INCONCLUSIVE_GIVE_UP_PASSES, INCONCLUSIVE_STALL_PASSES),
            Some(InconclusiveGiveUp::Exhausted),
            "the pass limit wins"
        );
        assert_eq!(
            inconclusive_give_up(1, 1, INCONCLUSIVE_GIVE_UP_PASSES, INCONCLUSIVE_STALL_PASSES),
            Some(InconclusiveGiveUp::Stalled)
        );
        assert_eq!(
            inconclusive_give_up(1, 0, INCONCLUSIVE_GIVE_UP_PASSES, INCONCLUSIVE_STALL_PASSES),
            None
        );
    }

    #[test]
    fn a_stall_needs_the_same_question_and_neither_arm_shrinking() {
        let unknown: BTreeSet<String> = ["quality".to_owned()].into();
        let widths: AxisWidths = [("quality".to_owned(), (0.2, 0.3))].into();
        let previous = PreviousPass {
            inconclusive: &unknown,
            widths: &widths,
            stall_streak: 0,
        };
        assert_eq!(next_stall_streak(Some(previous), &unknown, &widths), 1);
        let shrunk: AxisWidths = [("quality".to_owned(), (0.2, 0.29))].into();
        assert_eq!(next_stall_streak(Some(previous), &unknown, &shrunk), 0);
        let other: BTreeSet<String> = ["speed".to_owned()].into();
        assert_eq!(
            next_stall_streak(Some(previous), &other, &widths),
            0,
            "a changed set is a new question"
        );
        assert_eq!(next_stall_streak(None, &unknown, &widths), 0);
    }

    #[test]
    fn the_cheaper_arm_scores_one() {
        assert_eq!(cost_scores(10.0, 5.0), (0.5, 1.0));
        assert_eq!(cost_scores(0.0, 0.0), (1.0, 1.0));
    }
}
