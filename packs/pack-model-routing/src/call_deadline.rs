//! The one deadline of a call, shared by every attempt, every wait and the fallback: values in, values out.
//!
//! PORT of old `crates/oneiron-server/src/models/ladder/call_deadline.rs`, `ladder/rung_hours.rs` and
//! `outbound_wait.rs`. Kept: one deadline shared by rungs, waits and fallback; a wait ends at the caller's
//! deadline; a call with no deadline parks on the reset time. Replaced: the clock and the timer (the moment is
//! handed in).

use core_pack_api::rows::scope::Moment;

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
    /// A call with the caller's deadline (old `caller_in`).
    pub fn of_caller(deadline: Option<Moment>) -> CallDeadline {
        let _ = deadline;
        todo!("port of old models/ladder/call_deadline.rs: caller_in, waits_within")
    }

    /// The same deadline with its waits capped at `wait_budget_secs` from `now` (old `caller_with_wait_cap`).
    pub fn with_wait_cap(self, now: Moment, wait_budget_secs: u64) -> CallDeadline {
        let _ = (now, wait_budget_secs);
        todo!("port of old models/ladder/call_deadline.rs: caller_with_wait_cap, cooling_wait_budget")
    }

    /// True when the deadline has passed at `now` (old `expired`).
    pub fn expired(&self, now: Moment) -> bool {
        let _ = now;
        todo!("port of old models/ladder/call_deadline.rs: expired")
    }

    /// What the call does about a reset at `reset` (old `wait_secs`, `ended`). `retry_after_secs` is the value of
    /// `model.unavailable.retry_after_secs`.
    pub fn wait_for(&self, now: Moment, reset: Option<Moment>, retry_after_secs: u64) -> Wait {
        let _ = (now, reset, retry_after_secs);
        todo!("port of old models/ladder/call_deadline.rs: wait_secs, ended")
    }
}

/// True when a wait that began at `since` counts as long at `now` (old `outbound_wait.rs`, `LONG_OUTBOUND_WAIT`;
/// `long_secs` is the value of `model.wait.long_secs`).
pub fn waited_long(since: Moment, now: Moment, long_secs: u64) -> bool {
    let _ = (since, now, long_secs);
    todo!("port of old models/outbound_wait.rs")
}

/// True when an offer with these hours (`from` to `to`, hours of the day, `to` not included, wrapping past
/// midnight) is outside them at `hour` (old `rung_hours.rs`, `outside_hours`).
pub fn outside_hours(hours: Option<(u8, u8)>, hour: u8) -> bool {
    let _ = (hours, hour);
    todo!("port of old models/ladder/rung_hours.rs: outside_hours")
}

/// The order a walk tries offers in when some have hours: the indexes of `hours`, those inside their hours first,
/// the order otherwise kept (old `rung_hours.rs`, `walk_order`).
pub fn walk_order(hours: &[Option<(u8, u8)>], hour: Option<u8>) -> Vec<usize> {
    let _ = (hours, hour);
    todo!("port of old models/ladder/rung_hours.rs: walk_order")
}
