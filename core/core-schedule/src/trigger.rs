// PORTED FROM crates/oneiron-schedule-contract/src/trigger.rs @ fc850abbb26
//! When a job fires, and when it fires next. Pure arithmetic on moments of the recording clock
//! (milliseconds). Lifted from the engine's `crates/oneiron-schedule-contract/src/trigger.rs`
//! (`Trigger::first_due`, `Trigger::next_due`, `retry_after`), without the wall-clock trigger.

use crate::civil::{CivilDate, Weekday, ZoneRules};
use crate::words;
use core_base::register::Refusal;
use core_rows::scope::Moment;
use core_decls::setting::Value;

pub use core_decls::schedule::{RETRY_FIRST_MS, Trigger};
/// The longest wait between retries, by default, unless the cadence is shorter (one hour).
pub const RETRY_CAP_MS: u64 = 3_600_000;

/// The rules of a trigger: whether it can fire, when it is first due and due next, and how a cadence is read from
/// a Setting's value. The trigger itself is data and lives in `core_decls::schedule`.
pub trait TriggerRules: Sized {
    /// Why this trigger can never fire, if it cannot.
    fn refusal(&self) -> Option<Refusal>;
    /// When a job armed at `now` with this trigger is first due.
    fn first_due(&self, now: Moment) -> Moment;
    /// The catch-up rule: the next occurrence after the one that was `due` ran, or was dropped, at `now`.
    fn next_after(&self, due: Moment, now: Moment) -> Option<Moment>;
    /// The first occurrence of this trigger after a run that ended at `last`.
    fn first_due_after_run(&self, last: Moment) -> Moment;
    /// Reads a cadence from a Setting's value.
    fn from_value(value: &Value) -> Result<Self, Refusal>;
}

impl TriggerRules for Trigger {

    /// Why this trigger can never fire, if it cannot.
    fn refusal(&self) -> Option<Refusal> {
        match self {
            Trigger::Every { period_ms: 0, .. } => {
                Some(Refusal::new(words::NEVER_FIRES, "an interval is at least one millisecond"))
            }
            _ => None,
        }
    }

    /// When a job armed at `now` with this trigger is first due: a deadline at its moment (a passed
    /// one too, which then fires late: SC-3), an interval at `first` or at once.
    fn first_due(&self, now: Moment) -> Moment {
        match self {
            Trigger::At(at) => *at,
            Trigger::Every { first, .. } => first.unwrap_or(now),
        }
    }

    /// The catch-up rule (SC-2; ARCH-0086 1.3): the occurrence `due` ran, or was dropped, at `now`.
    /// However many occurrences were missed, it ran once; the next is the first occurrence of the
    /// trigger's own grid strictly after `now`. So "counts on from now" keeps the grid: it is not
    /// always `now` plus the interval. A deadline has no next.
    fn next_after(&self, due: Moment, now: Moment) -> Option<Moment> {
        match self {
            Trigger::At(_) => None,
            Trigger::Every { period_ms, .. } => {
                let period = (*period_ms).max(1);
                let missed = now.0.saturating_sub(due.0) / period;
                Some(Moment(due.0.saturating_add(period.saturating_mul(missed.saturating_add(1)))))
            }
        }
    }

    /// The first occurrence of this trigger after a run that ended at `last`: where a job armed
    /// again with a new trigger is due. TRIAL[schedule-5]: the new cadence counts from the last run, not from the arming.
    fn first_due_after_run(&self, last: Moment) -> Moment {
        match self {
            Trigger::At(at) => *at,
            Trigger::Every { period_ms, first: None } => Moment(last.0.saturating_add((*period_ms).max(1))),
            Trigger::Every { first: Some(first), .. } if *first > last => *first,
            Trigger::Every { first: Some(first), .. } => self.next_after(*first, last).unwrap_or(*first),
        }
    }

    /// Reads a cadence from a Setting's value.
    ///
    /// TRIAL[schedule-7]: `Value` has no trigger; a cadence is a map `{every_ms, first_at_ms?}` or `{at_ms}`.
    fn from_value(value: &Value) -> Result<Trigger, Refusal> {
        let bad = |why: &str| Refusal::new(words::NOT_A_CADENCE, why.to_string());
        let map = value.as_map().ok_or_else(|| bad("a cadence is a map with `every_ms` or `at_ms`"))?;
        if map.keys().any(|k| !matches!(k.as_str(), "every_ms" | "first_at_ms" | "at_ms")) {
            return Err(bad("a cadence has only the fields `every_ms`, `first_at_ms` and `at_ms`"));
        }
        let field = |name: &str| -> Result<Option<u64>, Refusal> {
            match map.get(name) {
                None => Ok(None),
                Some(v) => v
                    .as_int()
                    .and_then(|i| u64::try_from(i).ok())
                    .map(Some)
                    .ok_or_else(|| bad("a field of a cadence is a whole number of milliseconds, zero or more")),
            }
        };
        let trigger = match (field("every_ms")?, field("first_at_ms")?, field("at_ms")?) {
            (Some(period_ms), first, None) => Trigger::Every { period_ms, first: first.map(Moment) },
            (None, None, Some(at)) => Trigger::At(Moment(at)),
            _ => return Err(bad("a cadence has `every_ms` (with an optional `first_at_ms`) or `at_ms` alone")),
        };
        match trigger.refusal() {
            Some(refusal) => Err(refusal),
            None => Ok(trigger),
        }
    }

}

/// How long after its `failures`-th failure in a row a job is due again: `first`, doubling with
/// each failure after the first, never past `cap` (ARCH-0086 1.3, "Backoff"). Lifted unchanged.
pub fn retry_after(failures: u32, first: u64, cap: u64) -> u64 {
    let factor = 1u64.checked_shl(failures.saturating_sub(1)).unwrap_or(u64::MAX);
    first.saturating_mul(factor).min(cap)
}

/// Milliseconds in a second: moments here are milliseconds, the zone rules count seconds.
const MS_PER_SECOND: u64 = 1_000;

// TRIAL[seam-civil]: `core_decls::schedule::Trigger` has no wall-time shape; this stands in for `Trigger::Civil` until the seam adds it (LEAD.md SEAM-1).
/// A wall-time trigger: at `hour:minute` in the IANA zone `zone`, on `days` (every day when empty). Ported from
/// the `Civil` shape of `crates/oneiron-schedule-contract/src/trigger.rs`; its moments are milliseconds of the
/// recording clock, and the zone rules are handed in (no clock and no zone table in this crate).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WallTime {
    pub hour: u8,
    pub minute: u8,
    pub zone: String,
    pub days: Vec<Weekday>,
}

impl WallTime {
    /// Its cadence, for the back-off's cap: a day.
    pub const PERIOD_MS: u64 = 24 * 60 * 60 * MS_PER_SECOND;

    /// Why it can never fire, if it cannot: a wall time past 23:59, a zone the rules do not know, a day named twice.
    pub fn refusal(&self, zones: &dyn ZoneRules) -> Option<Refusal> {
        let why = if self.hour > 23 || self.minute > 59 {
            "a wall time is 00:00 to 23:59"
        } else if !zones.knows(&self.zone) {
            "the zone is no IANA zone the zone rules know"
        } else if self.days.iter().enumerate().any(|(i, day)| self.days[..i].contains(day)) {
            "a day is named twice"
        } else {
            return None;
        };
        Some(Refusal::new(words::NEVER_FIRES, why))
    }

    /// When a job armed at `now` is first due: its first occurrence at or after now.
    pub fn first_due(&self, now: Moment, zones: &dyn ZoneRules) -> Option<Moment> {
        self.at_or_after(now, zones)
    }

    /// The catch-up rule: after a run at `now`, however many days were missed, the first occurrence after now.
    pub fn next_after(&self, now: Moment, zones: &dyn ZoneRules) -> Option<Moment> {
        self.at_or_after(Moment(now.0.saturating_add(1)), zones)
    }

    /// The first occurrence at or after `at`, within the week ahead.
    fn at_or_after(&self, at: Moment, zones: &dyn ZoneRules) -> Option<Moment> {
        let at_secs = at.0.div_ceil(MS_PER_SECOND);
        let today = zones.date_of(&self.zone, at_secs)?;
        (0..=7)
            .filter_map(|offset| today.plus_days(offset))
            .filter(|date: &CivilDate| self.days.is_empty() || self.days.contains(&date.weekday()))
            .filter_map(|date| zones.wall_to_utc(&self.zone, date, self.hour, self.minute))
            .find(|utc| *utc >= at_secs)
            .map(|utc| Moment(utc.saturating_mul(MS_PER_SECOND)))
    }
}
