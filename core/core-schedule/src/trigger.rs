// PORTED FROM crates/oneiron-schedule-contract/src/trigger.rs @ fc850abbb26
//! When a job fires, and when it fires next. Pure arithmetic on moments of the recording clock
//! (milliseconds). Lifted from the engine's `crates/oneiron-schedule-contract/src/trigger.rs`
//! (`Trigger::first_due`, `Trigger::next_due`, `retry_after`, the wall-time shape). A wall time reads its zone's
//! rules as a value handed in ([`ZoneOffsets`]); the look-up of a zone stays outside.

use crate::civil::{CivilDate, KnownZones, ZoneOffsets};
use crate::words;
use core_base::register::Refusal;
use core_decls::schedule::Weekday;
use core_decls::setting::Value;
use core_rows::scope::Moment;

pub use core_decls::schedule::{RETRY_FIRST_MS, Trigger};
/// The longest wait between retries, by default, unless the cadence is shorter (one hour).
pub const RETRY_CAP_MS: u64 = 3_600_000;

/// The rules of a trigger: whether it can fire, when it is first due and due next, and how a cadence is read from
/// a Setting's value. The trigger itself is data and lives in `core_decls::schedule`. A wall time (`Trigger::Civil`)
/// takes its zone's rules as a value; a trigger of moments ignores them.
pub trait TriggerRules: Sized {
    /// Why this trigger can never fire, if it cannot. `zone_known`: the look-up's answer whether a wall time's zone
    /// is a zone it knows.
    fn refusal(&self, zone_known: bool) -> Option<Refusal>;
    /// When a job armed at `now` with this trigger is first due; `None` for a wall time with no rules of its zone.
    fn first_due(&self, now: Moment, zone: Option<&ZoneOffsets>) -> Option<Moment>;
    /// The catch-up rule: the next occurrence after the one that was `due` ran, or was dropped, at `now`.
    fn next_after(&self, due: Moment, now: Moment, zone: Option<&ZoneOffsets>) -> Option<Moment>;
    /// The first occurrence of this trigger after a run that ended at `last`.
    fn first_due_after_run(&self, last: Moment, zone: Option<&ZoneOffsets>) -> Option<Moment>;
    /// Reads a cadence from a Setting's value.
    fn from_value(value: &Value) -> Result<Self, Refusal>;
}

impl TriggerRules for Trigger {

    /// Why this trigger can never fire, if it cannot: an interval of zero; a wall time past 23:59, in a zone the
    /// look-up does not know, or with a day named twice.
    fn refusal(&self, zone_known: bool) -> Option<Refusal> {
        let why = match self {
            Trigger::Every { period_ms: 0, .. } => "an interval is at least one millisecond",
            Trigger::Civil { hour, minute, .. } if *hour > 23 || *minute > 59 => "a wall time is 00:00 to 23:59",
            Trigger::Civil { .. } if !zone_known => "the zone is no zone the zone rules know",
            Trigger::Civil { days, .. } if days.iter().enumerate().any(|(i, day)| days[..i].contains(day)) => {
                "a day is named twice"
            }
            _ => return None,
        };
        Some(Refusal::new(words::NEVER_FIRES, why))
    }

    /// When a job armed at `now` with this trigger is first due: a deadline at its moment (a passed
    /// one too, which then fires late: SC-3), an interval at `first` or at once.
    /// A wall time is due at its first occurrence at or after `now`.
    fn first_due(&self, now: Moment, zone: Option<&ZoneOffsets>) -> Option<Moment> {
        match self {
            Trigger::At(at) => Some(*at),
            Trigger::Every { first, .. } => Some(first.unwrap_or(now)),
            Trigger::Civil { .. } => civil_at_or_after(self, now, zone?),
        }
    }

    /// The catch-up rule (SC-2; ARCH-0086 1.3): the occurrence `due` ran, or was dropped, at `now`.
    /// However many occurrences were missed, it ran once; the next is the first occurrence of the
    /// trigger's own grid strictly after `now`. So "counts on from now" keeps the grid: it is not
    /// always `now` plus the interval. A deadline has no next. A wall time, however many days were missed, is next
    /// due at its first occurrence after `now`.
    fn next_after(&self, due: Moment, now: Moment, zone: Option<&ZoneOffsets>) -> Option<Moment> {
        match self {
            Trigger::At(_) => None,
            Trigger::Civil { .. } => civil_at_or_after(self, Moment(now.0.saturating_add(1)), zone?),
            Trigger::Every { period_ms, .. } => {
                let period = (*period_ms).max(1);
                let missed = now.0.saturating_sub(due.0) / period;
                Some(Moment(due.0.saturating_add(period.saturating_mul(missed.saturating_add(1)))))
            }
        }
    }

    /// The first occurrence of this trigger after a run that ended at `last`: where a job armed
    /// again with a new trigger is due. TRIAL[schedule-5]: the new cadence counts from the last run, not from the arming.
    fn first_due_after_run(&self, last: Moment, zone: Option<&ZoneOffsets>) -> Option<Moment> {
        match self {
            Trigger::At(at) => Some(*at),
            Trigger::Every { period_ms, first: None } => Some(Moment(last.0.saturating_add((*period_ms).max(1)))),
            Trigger::Every { first: Some(first), .. } if *first > last => Some(*first),
            Trigger::Every { first: Some(first), .. } => self.next_after(*first, last, zone).or(Some(*first)),
            Trigger::Civil { .. } => self.next_after(last, last, zone),
        }
    }

    /// Reads a cadence from a Setting's value.
    ///
    /// TRIAL[schedule-7]: `Value` has no trigger; a cadence is a map `{every_ms, first_at_ms?}`, `{at_ms}` or `{hour, minute, zone, days}`.
    /// An Int is a period in milliseconds, one or more (a pack's key of a period: `Every { period_ms, first: None }`).
    fn from_value(value: &Value) -> Result<Trigger, Refusal> {
        let bad = |why: &str| Refusal::new(words::NOT_A_CADENCE, why.to_string());
        if let Some(ms) = value.as_int() {
            let period_ms = u64::try_from(ms).ok().filter(|ms| *ms > 0).ok_or_else(|| bad("a period is a whole number of milliseconds, one or more"))?;
            return Ok(Trigger::Every { period_ms, first: None });
        }
        let map = value.as_map().ok_or_else(|| bad("a cadence is a map with `every_ms`, `at_ms` or `zone`"))?;
        let civil = map.contains_key("zone");
        let fields: &[&str] = if civil { &["hour", "minute", "zone", "days"] } else { &["every_ms", "first_at_ms", "at_ms"] };
        if map.keys().any(|k| !fields.contains(&k.as_str())) {
            return Err(bad("a cadence has the fields `every_ms`, `first_at_ms` and `at_ms`, or `hour`, `minute`, `zone` and `days`"));
        }
        let field = |name: &str| -> Result<Option<u64>, Refusal> {
            match map.get(name) {
                None => Ok(None),
                Some(v) => v
                    .as_int()
                    .and_then(|i| u64::try_from(i).ok())
                    .map(Some)
                    .ok_or_else(|| bad("a field of a cadence is a whole number, zero or more")),
            }
        };
        let trigger = if civil {
            let small = |name: &str| field(name)?.and_then(|n| u8::try_from(n).ok()).ok_or_else(|| bad("a wall time has an `hour` and a `minute`"));
            let day = |v: &Value| v.as_text().and_then(|t| Weekday::ALL.into_iter().find(|d| d.word() == t));
            let days = match map.get("days") {
                None => Vec::new(),
                Some(list) => list.as_list().and_then(|l| l.iter().map(day).collect()).ok_or_else(|| bad("`days` is a list of `monday` to `sunday`"))?,
            };
            let zone = map.get("zone").and_then(Value::as_text).ok_or_else(|| bad("a wall time's `zone` is a text"))?;
            Trigger::Civil { hour: small("hour")?, minute: small("minute")?, zone: zone.to_string(), days }
        } else {
            match (field("every_ms")?, field("first_at_ms")?, field("at_ms")?) {
                (Some(period_ms), first, None) => Trigger::Every { period_ms, first: first.map(Moment) },
                (None, None, Some(at)) => Trigger::At(Moment(at)),
                _ => return Err(bad("a cadence has `every_ms` (with an optional `first_at_ms`) or `at_ms` alone")),
            }
        };
        // The zone of a wall time is judged where the look-up's answer is handed in: at arming.
        match trigger.refusal(true) {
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

// TRIAL[join-civil]: the Gate looks no zone up yet, so its present argument is this table with no zone; the moves under their old signatures hand it in (LEAD b15-3-1). A wall time is then refused at arming, and a stored one is refused unchanged by finish, lapse and rebase.
/// The zone rules the Gate hands in today: none.
pub static NO_ZONE: KnownZones = KnownZones::NONE;

/// The rules of `trigger`'s zone among `zones`: none for a trigger of moments, which needs none. A wall time whose
/// zone is not known here is refused, so that a move leaves its row as it is.
pub(crate) fn zone_of<'z>(trigger: &Trigger, zones: &'z KnownZones) -> Result<Option<&'z ZoneOffsets>, Refusal> {
    let Trigger::Civil { zone, .. } = trigger else { return Ok(None) };
    let offsets = zones.offsets(zone);
    offsets.map(Some).ok_or_else(|| Refusal::new(words::ZONE_NOT_KNOWN, format!("the rules of the zone {zone} are not known here")))
}

/// Milliseconds in a second: moments here are milliseconds, the zone's rules count seconds.
const MS_PER_SECOND: u64 = 1_000;

/// The first occurrence of the wall time `civil` at or after `at`, within the week ahead.
fn civil_at_or_after(civil: &Trigger, at: Moment, zone: &ZoneOffsets) -> Option<Moment> {
    let Trigger::Civil { hour, minute, days, .. } = civil else { return None };
    let at_secs = at.0.div_ceil(MS_PER_SECOND);
    let today = zone.date_of(at_secs)?;
    (0..=7)
        .filter_map(|offset| today.plus_days(offset))
        .filter(|date: &CivilDate| days.is_empty() || days.contains(&date.weekday()))
        .filter_map(|date| zone.wall_to_utc(date, *hour, *minute))
        .find(|utc| *utc >= at_secs)
        .map(|utc| Moment(utc.saturating_mul(MS_PER_SECOND)))
}
