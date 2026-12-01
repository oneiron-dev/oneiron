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

    /// The same deadline with its waits capped at `wait_budget_secs` from `now` (old `caller_with_wait_cap`): waits
    /// end by the earlier of the budget and the deadline; the sends keep the caller's deadline. On a call with no
    /// deadline it is the old `waits_within`: the waits alone are bounded.
    pub fn with_wait_cap(self, now: Moment, wait_budget_secs: u64) -> CallDeadline {
        let budget = Moment(now.0.saturating_add(wait_budget_secs.saturating_mul(MS)));
        let waits_until = [self.waits_until, self.ends_at, Some(budget)].into_iter().flatten().min();
        CallDeadline { ends_at: self.ends_at, waits_until }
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

/// True when a wait that began at `since` counts as long at `now` (old `outbound_wait.rs`, `LONG_OUTBOUND_WAIT`;
/// `long_secs` is the value of `model.wait.long_secs`).
pub fn waited_long(since: Moment, now: Moment, long_secs: u64) -> bool {
    now.0.saturating_sub(since.0) >= long_secs.saturating_mul(MS)
}

/// True when the hours name hours of a day: a start equal to the end names none (old `GpuPodHours::new` refused it
/// rather than read it as all day or none), and each is an hour of the day (`to` may be 24). Added beside the
/// spine's names: hours that name none keep none.
pub fn hours_named(from: u8, to: u8) -> bool {
    from != to && from < HOURS_A_DAY && to <= HOURS_A_DAY
}

/// Whether `hour` is inside `from` to `to` (old `GpuPodHours::contains`).
fn inside(from: u8, to: u8, hour: u8) -> bool {
    if from < to { from <= hour && hour < to } else { hour >= from || hour < to }
}

/// True when an offer with these hours (`from` to `to`, hours of the day, `to` not included, wrapping past
/// midnight) is outside them at `hour` (old `rung_hours.rs`, `outside_hours`). Hours that name none keep none.
pub fn outside_hours(hours: Option<(u8, u8)>, hour: u8) -> bool {
    hours.is_some_and(|(from, to)| hours_named(from, to) && !inside(from, to, hour))
}

/// The hours from `hour` until an offer with these hours opens: 0 inside them; none when they name none (old
/// `next_open`, for the refusal of a walk that passed offers for their hours: when the first opens). Added beside
/// the spine's names.
pub fn hours_until_open(hours: Option<(u8, u8)>, hour: u8) -> Option<u8> {
    let (from, to) = hours.filter(|(from, to)| hours_named(*from, *to))?;
    (0..HOURS_A_DAY).find(|step| inside(from, to, (hour % HOURS_A_DAY + step) % HOURS_A_DAY))
}

/// The order a walk tries offers in when some have hours: the indexes of `hours`, those inside their hours first,
/// the order otherwise kept (old `rung_hours.rs`, `walk_order`). With no hour (a picked list) the order is kept.
pub fn walk_order(hours: &[Option<(u8, u8)>], hour: Option<u8>) -> Vec<usize> {
    let opened = |index: &usize| hour.is_some_and(|hour| hours[*index].is_some_and(|(from, to)| hours_named(from, to) && inside(from, to, hour)));
    let all = 0..hours.len();
    all.clone().filter(opened).chain(all.filter(|index| !opened(index))).collect()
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
    fn fix_7792_fix_8134_one_deadline_ends_every_attempt_wait_and_fallback_of_the_call() {
        // The walk, its waits and the fallback hold the same value: each asks it at its own moment.
        let deadline = CallDeadline::of_caller(Some(at(10)));
        for (moment, ended) in [(NOW, false), (at(9), false), (at(10), true), (at(11), true)] {
            assert_eq!(deadline.expired(moment), ended);
            assert_eq!(deadline.wait_for(moment, Some(at(5)), 60) == Wait::Expired, ended);
        }
    }

    #[test]
    fn a_wait_cap_bounds_the_waits_alone_and_never_ends_the_call() {
        let capped = CallDeadline::of_caller(Some(at(120))).with_wait_cap(NOW, 30);
        assert_eq!(capped, CallDeadline { ends_at: Some(at(120)), waits_until: Some(at(30)) });
        assert_eq!(capped.wait_for(NOW, Some(at(45)), 60), Wait::TryAgainAfterSecs(45));
        // The budget never reaches past the caller's own deadline.
        assert_eq!(CallDeadline::of_caller(Some(at(10))).with_wait_cap(NOW, 30).waits_until, Some(at(10)));
        let waits_only = CallDeadline::of_caller(None).with_wait_cap(NOW, 30);
        assert_eq!(waits_only, CallDeadline { ends_at: None, waits_until: Some(at(30)) });
        assert!(!waits_only.expired(at(31)));
        assert_eq!(waits_only.wait_for(at(31), Some(at(40)), 60), Wait::TryAgainAfterSecs(9));
    }

    #[test]
    fn every_offer_waiting_for_an_owner_tells_the_keys_wait_and_a_reset_already_past_is_now() {
        let open = CallDeadline::of_caller(None);
        assert_eq!(open.wait_for(NOW, None, 60), Wait::TryAgainAfterSecs(60));
        assert_eq!(open.wait_for(NOW, Some(Moment(NOW.0 - 1)), 60), Wait::Until(NOW));
        // Part of a second past the wait is told as one whole second.
        let capped = CallDeadline::of_caller(None).with_wait_cap(NOW, 0);
        assert_eq!(capped.wait_for(NOW, Some(Moment(NOW.0 + 1)), 60), Wait::TryAgainAfterSecs(1));
        // A value whose waits are unbounded still waits no further than the caller's deadline.
        let made = CallDeadline { ends_at: Some(at(10)), waits_until: None };
        assert_eq!(made.wait_for(NOW, Some(at(20)), 60), Wait::TryAgainAfterSecs(20));
    }

    #[test]
    fn a_wait_is_long_from_the_keys_seconds() {
        assert!(!waited_long(NOW, at(29), 30));
        assert!(waited_long(NOW, at(30), 30));
        assert!(waited_long(at(5), NOW, 0), "a clock that went back counts as no wait, and no wait is long at 0");
    }

    #[test]
    fn hours_wrap_past_midnight_and_a_start_equal_to_the_end_names_none() {
        // Property over every hour of the day: inside is from <= hour < to, or past midnight when from > to.
        for hour in 0..HOURS_A_DAY {
            assert_eq!(outside_hours(Some((9, 17)), hour), !(9..17).contains(&hour), "{hour}");
            assert_eq!(outside_hours(Some((22, 6)), hour), !(hour >= 22 || hour < 6), "{hour}");
            assert!(!outside_hours(Some((8, 8)), hour), "no hours named: never outside");
            assert!(!outside_hours(None, hour));
        }
        assert!(!hours_named(8, 8) && !hours_named(24, 3) && !hours_named(1, 25) && hours_named(0, 24));
    }

    #[test]
    fn the_hours_until_an_offer_opens() {
        assert_eq!(hours_until_open(Some((9, 17)), 10), Some(0));
        assert_eq!(hours_until_open(Some((9, 17)), 17), Some(16));
        assert_eq!(hours_until_open(Some((22, 6)), 7), Some(15));
        assert_eq!(hours_until_open(Some((3, 3)), 7), None);
        assert_eq!(hours_until_open(None, 7), None);
    }

    #[test]
    fn a_walk_tries_the_offers_inside_their_hours_first_the_order_otherwise_kept() {
        let hours = [None, Some((9, 17)), Some((18, 22)), None, Some((8, 12))];
        assert_eq!(walk_order(&hours, Some(10)), vec![1, 4, 0, 2, 3]);
        assert_eq!(walk_order(&hours, Some(19)), vec![2, 0, 1, 3, 4]);
        // A picked list (no hour) keeps its order; every index appears once.
        assert_eq!(walk_order(&hours, None), vec![0, 1, 2, 3, 4]);
        for hour in 0..HOURS_A_DAY {
            let mut order = walk_order(&hours, Some(hour));
            order.sort_unstable();
            assert_eq!(order, vec![0, 1, 2, 3, 4]);
        }
    }
}
