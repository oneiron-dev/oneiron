//! When a job fires, and when it fires next. Pure arithmetic on moments of the recording clock
//! (milliseconds). Lifted from the engine's `crates/oneiron-schedule-contract/src/trigger.rs`
//! (`Trigger::first_due`, `Trigger::next_due`, `retry_after`), without the wall-clock trigger.

use crate::words;
use core_base::register::Refusal;
use core_rows::scope::Moment;
use core_setting::Value;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The first retry after a failure, by default (ARCH-0086 1.3, "Backoff": 60 s).
pub const RETRY_FIRST_MS: u64 = 60_000;
/// The longest wait between retries, by default, unless the cadence is shorter (one hour).
pub const RETRY_CAP_MS: u64 = 3_600_000;

/// When a job fires. A due row keeps a copy of the trigger it was armed with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trigger {
    /// Once, at this moment.
    At(Moment),
    /// Every `period_ms`, the first time at `first`, or at the arming when it is absent.
    Every { period_ms: u64, first: Option<Moment> },
}

impl Trigger {
    pub fn is_once(&self) -> bool {
        matches!(self, Trigger::At(_))
    }

    /// Its interval, for the back-off cap; none for a deadline.
    pub fn period_ms(&self) -> Option<u64> {
        match self {
            Trigger::At(_) => None,
            Trigger::Every { period_ms, .. } => Some(*period_ms),
        }
    }

    /// Why this trigger can never fire, if it cannot.
    pub fn refusal(&self) -> Option<Refusal> {
        match self {
            Trigger::Every { period_ms: 0, .. } => {
                Some(Refusal::new(words::NEVER_FIRES, "an interval is at least one millisecond"))
            }
            _ => None,
        }
    }

    /// When a job armed at `now` with this trigger is first due: a deadline at its moment (a passed
    /// one too, which then fires late: SC-3), an interval at `first` or at once.
    pub fn first_due(&self, now: Moment) -> Moment {
        match self {
            Trigger::At(at) => *at,
            Trigger::Every { first, .. } => first.unwrap_or(now),
        }
    }

    /// The catch-up rule (SC-2; ARCH-0086 1.3): the occurrence `due` ran, or was dropped, at `now`.
    /// However many occurrences were missed, it ran once; the next is the first occurrence of the
    /// trigger's own grid strictly after `now`. So "counts on from now" keeps the grid: it is not
    /// always `now` plus the interval. A deadline has no next.
    pub fn next_after(&self, due: Moment, now: Moment) -> Option<Moment> {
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
    pub fn first_due_after_run(&self, last: Moment) -> Moment {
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
    pub fn from_value(value: &Value) -> Result<Trigger, Refusal> {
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

    /// The Setting value of this trigger, in the form [`Trigger::from_value`] reads (for a key's default).
    pub fn to_value(&self) -> Value {
        let mut map = BTreeMap::new();
        let int = |m: u64| Value::Int(i64::try_from(m).unwrap_or(i64::MAX));
        match self {
            Trigger::At(at) => {
                map.insert("at_ms".to_string(), int(at.0));
            }
            Trigger::Every { period_ms, first } => {
                map.insert("every_ms".to_string(), int(*period_ms));
                if let Some(first) = first {
                    map.insert("first_at_ms".to_string(), int(first.0));
                }
            }
        }
        Value::Map(map)
    }
}

/// How long after its `failures`-th failure in a row a job is due again: `first`, doubling with
/// each failure after the first, never past `cap` (ARCH-0086 1.3, "Backoff"). Lifted unchanged.
pub fn retry_after(failures: u32, first: u64, cap: u64) -> u64 {
    let factor = 1u64.checked_shl(failures.saturating_sub(1)).unwrap_or(u64::MAX);
    first.saturating_mul(factor).min(cap)
}
