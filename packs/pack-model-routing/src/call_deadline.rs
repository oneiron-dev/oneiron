// PORTED FROM crates/oneiron-server/src/models/ladder/call_deadline.rs (with ladder/rung_hours.rs, outbound_wait.rs) @ fc850abbb26
//! The one deadline of a call, shared by every attempt, every wait and the fallback: values in, values out.
//!
//! PORT of old `crates/oneiron-server/src/models/ladder/call_deadline.rs`, `ladder/rung_hours.rs` and
//! `outbound_wait.rs`. Kept: one deadline shared by rungs, waits and fallback; a wait ends at the caller's
//! deadline; a call with no deadline parks on the reset time. Replaced: the clock and the timer (the moment is
//! handed in).

use core_pack_api::rows::scope::Moment;

/// Milliseconds in a second: a `Moment` is milliseconds, the keys are seconds.
const MS: u64 = 1_000;

/// The hours of a day: an offer's hours are hours of the day.
const HOURS_A_DAY: u8 = 24;

/// The deadline of one call (old `CallDeadline`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallDeadline {
    /// The caller's deadline; none when the caller set none.
    pub ends_at: Option<Moment>,
    /// The moment after which the call waits for no resting offer; none: it parks on the reset time.
    pub waits_until: Option<Moment>,
}

/// What a call does about an offer that is back at `reset`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// The reset falls inside the call's wait: the call is parked until then.
    Until(Moment),
    /// The call's wait ends first: it is told to try again after so many seconds.
    TryAgainAfterSecs(u64),
    /// The deadline has passed.
    Expired,
}

impl CallDeadline {
    /// A call with the caller's deadline (old `caller_in`): sends, waits and the fallback all end by it. A caller
    /// that names none has none but its presence: it waits for offers back until one is back (old `Open`).
    pub fn of_caller(deadline: Option<Moment>) -> CallDeadline {
        CallDeadline { ends_at: deadline, waits_until: deadline }
    }

    /// True when the deadline has passed at `now` (old `expired`): only the caller's own deadline ends a call; a
    /// bound on the waits alone never does.
    pub fn expired(&self, now: Moment) -> bool {
        self.ends_at.is_some_and(|at| now >= at)
    }

    /// What the call does about a reset at `reset` (old `wait_secs`, `ended`). `retry_after_secs` is the value of
    /// `model.unavailable.retry_after_secs`.
    ///
    /// Past the caller's deadline the call ends (a timeout). A reset inside the wait parks the call until then; an
    /// open call parks on the reset time, however far. A reset past the wait leaves the offer's own wait as the
    /// call's refusal (old `unanswered`, census L9-23: a rest past the deadline is a rate refusal, not a timeout);
    /// with no reset (every offer waits for an Owner) the caller is told the key's wait.
    pub fn wait_for(&self, now: Moment, reset: Option<Moment>, retry_after_secs: u64) -> Wait {
        if self.expired(now) {
            return Wait::Expired;
        }
        let Some(reset) = reset else { return Wait::TryAgainAfterSecs(retry_after_secs) };
        // No wait reaches past the caller's own deadline, however the value was made.
        match self.waits_until.into_iter().chain(self.ends_at).min() {
            Some(waits_until) if reset > waits_until => Wait::TryAgainAfterSecs(reset.0.saturating_sub(now.0).div_ceil(MS).max(1)),
            _ => Wait::Until(reset.max(now)),
        }
    }
}

/// True when the hours name hours of a day: a start equal to the end names none (old `GpuPodHours::new` refused it
/// rather than read it as all day or none), and each is an hour of the day (`to` may be 24). Added beside the
/// spine's names: hours that name none keep none.
pub fn hours_named(from: u8, to: u8) -> bool {
    from != to && from < HOURS_A_DAY && to <= HOURS_A_DAY
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Moment = Moment(1_700_000_000_000);

    fn at(secs: u64) -> Moment {
        Moment(NOW.0 + secs * MS)
    }

    #[test]
    fn fix_8213_a_callers_deadline_bounds_every_wait_and_an_open_call_parks_on_the_reset() {
        let bounded = CallDeadline::of_caller(Some(at(30)));
        assert_eq!(bounded.wait_for(NOW, Some(at(20)), 60), Wait::Until(at(20)));
        assert_eq!(bounded.wait_for(NOW, Some(at(31)), 60), Wait::TryAgainAfterSecs(31));
        assert_eq!(bounded.wait_for(at(30), Some(at(31)), 60), Wait::Expired);
        let open = CallDeadline::of_caller(None);
        assert_eq!(open.wait_for(NOW, Some(at(7 * 86_400)), 60), Wait::Until(at(7 * 86_400)));
        assert!(!open.expired(Moment(u64::MAX)));
    }

    #[test]
    fn a_wait_cap_bounds_the_waits_alone_and_never_ends_the_call() {
        let capped = CallDeadline { ends_at: Some(at(120)), waits_until: Some(at(30)) };
        assert_eq!(capped.wait_for(NOW, Some(at(45)), 60), Wait::TryAgainAfterSecs(45));
        let waits_only = CallDeadline { ends_at: None, waits_until: Some(at(30)) };
        assert!(!waits_only.expired(at(31)));
        assert_eq!(waits_only.wait_for(at(31), Some(at(40)), 60), Wait::TryAgainAfterSecs(9));
    }

    #[test]
    fn a_start_equal_to_the_end_names_no_hours() {
        assert!(!hours_named(8, 8) && !hours_named(24, 3) && !hours_named(1, 25) && hours_named(0, 24));
    }
}
