// PORTED FROM crates/oneiron/src/gpu_job/write_off.rs @ fc850abbb26
//! The write-off of a try whose end cannot be confirmed: an Owner may write it off after the bound.
//!
//! Ported from the old `crates/oneiron/src/gpu_job/write_off.rs`: values in, values out. The old door's other
//! steps (the backend closes its dispatch first, the try ends `unconfirmed`, settles zero, and a later receipt is
//! evidence only) are the body's.

use crate::forms::AttemptPhase;
use core_pack_api::rows::scope::Moment;

/// `Ok` when an attempt in `phase`, unconfirmed since `since`, may be written off at `now` under the wait
/// `wait_ms` (`gpu.write_off.wait_ms`); `Err` with the moment from which it may. An attempt with no end whose
/// scope told the end and whose output is owed since `output_owed_since` is written off under the same wait,
/// counted from that moment. Any other attempt is never written off (`Err(None)`): the old door refused a job that
/// had ended (`Ended`), and a running one is the backend's to confirm. Old: `write_off_gpu_job`'s checks.
pub fn may_write_off(phase: AttemptPhase, since: Moment, output_owed_since: Option<Moment>, wait_ms: u64, now: Moment) -> Result<(), Option<Moment>> {
    let since = match (phase, output_owed_since) {
        (AttemptPhase::Ended, _) => return Err(None),
        // Owed first and unconfirmed later (the placing side wrote it so while its machine was away): the wait
        // counts from the earlier moment.
        (AttemptPhase::Unconfirmed, owed_since) => owed_since.map_or(since, |owed_since| owed_since.min(since)),
        (_, Some(owed_since)) => owed_since,
        (_, None) => return Err(None),
    };
    let from = Moment(since.0.saturating_add(wait_ms));
    if now < from { Err(Some(from)) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The old `Ended` refusal: a try that is not unconfirmed is never written off, whatever the time.
    #[test]
    fn only_an_unconfirmed_attempt_is_written_off() {
        for phase in [AttemptPhase::Asked, AttemptPhase::Running, AttemptPhase::Stopping, AttemptPhase::Ended] {
            assert_eq!(may_write_off(phase, Moment(0), None, 0, Moment(u64::MAX)), Err(None), "{phase:?}");
        }
    }

    /// The bound: from the moment it became unconfirmed plus the wait, and not a millisecond before.
    #[test]
    fn an_unconfirmed_attempt_is_written_off_from_the_end_of_its_wait() {
        assert_eq!(may_write_off(AttemptPhase::Unconfirmed, Moment(100), None, 50, Moment(149)), Err(Some(Moment(150))));
        assert_eq!(may_write_off(AttemptPhase::Unconfirmed, Moment(100), None, 50, Moment(150)), Ok(()));
        assert_eq!(may_write_off(AttemptPhase::Unconfirmed, Moment(100), None, u64::MAX, Moment(7)), Err(Some(Moment(u64::MAX))), "the sum saturates");
    }

    /// An attempt that ended at its scope and whose output is owed: written off from the moment it was first owed
    /// plus the wait; an attempt that has an end in the vault never, whatever was owed.
    #[test]
    fn an_attempt_whose_output_is_owed_is_written_off_from_the_end_of_the_wait_counted_from_the_moment_it_was_owed() {
        assert_eq!(may_write_off(AttemptPhase::Running, Moment(0), Some(Moment(100)), 50, Moment(149)), Err(Some(Moment(150))));
        assert_eq!(may_write_off(AttemptPhase::Running, Moment(0), Some(Moment(100)), 50, Moment(150)), Ok(()));
        assert_eq!(may_write_off(AttemptPhase::Ended, Moment(0), Some(Moment(100)), 50, Moment(u64::MAX)), Err(None));
        assert_eq!(may_write_off(AttemptPhase::Unconfirmed, Moment(900), Some(Moment(100)), 50, Moment(150)), Ok(()), "owed first, unconfirmed later: from the earlier moment");
    }
}
