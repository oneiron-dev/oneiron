// PORTED FROM crates/oneiron/src/gpu_job/step.rs @ fc850abbb26
//! What is due while a rented attempt runs: checkpoint signals at 50, 80 and 95 percent of its maximum, a warning
//! at 95, a stop at the maximum; and the moment the next paid attempt of a long session is placed.
//!
//! Ported from the old `crates/oneiron/src/gpu_job/step.rs` with the rule behind its signals, the old
//! `JobMaximum::record_usage` of `crates/oneiron-run-budget/src/run_budget/job_maximum.rs`: values in, values out.
//! Whether the warning reached the Owner, which checkpoint counts for the stop and whether an overrun was reported
//! already are the body's rows.

use core_pack_api::rows::scope::Moment;

/// The checkpoint percents, lowest first. Old: `CHECKPOINT_PERCENTS`.
const CHECKPOINT_PERCENTS: [u8; 3] = [50, 80, 95];

/// The percent of the maximum at which the warning is due.
const WARNING_PERCENT: u8 = 95;

/// One thing due at a step. Old: the chunk signals of `observe_gpu_chunk`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    /// A checkpoint signal at this percent of the maximum (50, 80, 95).
    Checkpoint(u8),
    /// The warning before the stop.
    Warning,
    /// The maximum is reached: stop.
    Stop,
}

/// Whether `used_ms` reached `percent` of `maximum_ms`, without overflow.
fn reached(used_ms: u64, maximum_ms: u64, percent: u8) -> bool {
    u128::from(used_ms) * 100 >= u128::from(maximum_ms) * u128::from(percent)
}

/// The highest checkpoint percent `used_ms` reached, 0 below the first. Old: `reached_checkpoint_percent`.
fn checkpoint_percent(used_ms: u64, maximum_ms: u64) -> u8 {
    CHECKPOINT_PERCENTS.into_iter().rev().find(|percent| reached(used_ms, maximum_ms, *percent)).unwrap_or(0)
}

/// What became due between `last_step` and `now` for an attempt started at `started_at` with the maximum
/// `maximum_ms`, in the old order: a checkpoint, the warning, the stop. As the old `record_usage`, a step that
/// passes several checkpoint percents gives the highest alone; the warning is due once, at the step that
/// crosses 95 percent; the stop is due at every step at or past the maximum, so a stop the body could not make
/// (no checkpoint yet) is asked again at the next step (old ruling L10-31-NO-CHECKPOINT = A).
/// Old: `gpu_job_step`, `observe_gpu_chunk`, `take_up_gpu_chunk`.
pub fn due(started_at: Moment, maximum_ms: u64, last_step: Moment, now: Moment) -> Vec<Due> {
    let before = last_step.0.saturating_sub(started_at.0);
    let used = now.0.saturating_sub(started_at.0).max(before);
    let mut due = Vec::new();
    let percent = checkpoint_percent(used, maximum_ms);
    if percent > checkpoint_percent(before, maximum_ms) {
        due.push(Due::Checkpoint(percent));
    }
    if reached(used, maximum_ms, WARNING_PERCENT) && !reached(before, maximum_ms, WARNING_PERCENT) {
        due.push(Due::Warning);
    }
    if used >= maximum_ms {
        due.push(Due::Stop);
    }
    due
}

/// How far past its maximum an attempt ran, when it ran more than 10 percent past it: the cost of the run, for
/// operations. Old: `report_overrun`.
pub fn overrun_ms(maximum_ms: u64, occupied_ms: u64) -> Option<u64> {
    let over = occupied_ms.checked_sub(maximum_ms)?;
    (u128::from(over) * 10 > u128::from(maximum_ms)).then_some(over)
}

/// True when the next paid attempt of a long session is due: the run time reached the maximum less
/// `renew_lead_ms` (`gpu.session.renew_lead_ms`), so it is quoted, paid and sent before this one's cutoff.
/// From the intent of the old open pull request 10521.
pub fn renew_due(started_at: Moment, maximum_ms: u64, renew_lead_ms: u64, now: Moment) -> bool {
    now.0.saturating_sub(started_at.0) >= maximum_ms.saturating_sub(renew_lead_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Moment = Moment(1_000);

    fn at(ms: u64) -> Moment {
        Moment(START.0 + ms)
    }

    /// Each percent once, as the run passes it; the warning with 95; the stop at the maximum.
    #[test]
    fn each_signal_is_due_once_as_the_run_passes_it() {
        assert_eq!(due(START, 1_000, at(0), at(499)), vec![]);
        assert_eq!(due(START, 1_000, at(499), at(500)), vec![Due::Checkpoint(50)]);
        assert_eq!(due(START, 1_000, at(500), at(700)), vec![]);
        assert_eq!(due(START, 1_000, at(700), at(800)), vec![Due::Checkpoint(80)]);
        assert_eq!(due(START, 1_000, at(800), at(950)), vec![Due::Checkpoint(95), Due::Warning]);
        assert_eq!(due(START, 1_000, at(950), at(999)), vec![]);
        assert_eq!(due(START, 1_000, at(999), at(1_000)), vec![Due::Stop]);
    }

    /// The old `record_usage`: a record that passes several percents returns the highest, then the warning and
    /// the stop, in that order.
    #[test]
    fn a_late_step_gives_the_highest_checkpoint_then_the_warning_then_the_stop() {
        assert_eq!(due(START, 1_000, at(0), at(5_000)), vec![Due::Checkpoint(95), Due::Warning, Due::Stop]);
    }

    /// Old ruling L10-31-NO-CHECKPOINT = A: no stop without a checkpoint, so the stop is asked again each step.
    #[test]
    fn the_stop_is_due_again_at_every_step_past_the_maximum() {
        assert_eq!(due(START, 1_000, at(1_000), at(1_200)), vec![Due::Stop]);
        assert_eq!(due(START, 1_000, at(1_200), at(1_300)), vec![Due::Stop]);
    }

    /// A step whose clock reads before the last one goes back on nothing, and a huge maximum does not overflow.
    #[test]
    fn a_clock_set_back_or_a_huge_maximum_gives_nothing_twice() {
        assert_eq!(due(START, 1_000, at(600), at(100)), vec![]);
        assert_eq!(due(START, u64::MAX, at(0), Moment(u64::MAX)), vec![Due::Checkpoint(95), Due::Warning], "no stop short of the maximum");
        assert_eq!(due(START, u64::MAX, at(0), Moment(u64::MAX / 2 + 1 + START.0)), vec![Due::Checkpoint(50)]);
    }

    /// The old `report_overrun`: only past 10 percent of the maximum.
    #[test]
    fn an_overrun_counts_past_ten_percent_of_the_maximum() {
        assert_eq!(overrun_ms(1_000, 900), None);
        assert_eq!(overrun_ms(1_000, 1_100), None);
        assert_eq!(overrun_ms(1_000, 1_101), Some(101));
        assert_eq!(overrun_ms(u64::MAX, u64::MAX), None);
    }

    #[test]
    fn the_next_paid_attempt_is_due_the_lead_before_the_maximum() {
        assert!(!renew_due(START, 10_000, 3_000, at(6_999)));
        assert!(renew_due(START, 10_000, 3_000, at(7_000)));
        assert!(renew_due(START, 1_000, 3_000, at(0)), "a lead longer than the maximum renews at once");
    }
}
