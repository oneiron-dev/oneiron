//! When a timer is due: the core's own rule (`core_schedule::TriggerRules`), for the one case the core leaves to a
//! pack. A body arms ONE moment at a time, so the occurrence after a firing is this pack's to reckon, and a pack may
//! not call that crate. Pure: the moment and the trigger are handed in. `src/tests.rs` holds the two to be one rule.

use core_pack_api::decls::schedule::{Trigger, Weekday};
use core_pack_api::rows::scope::Moment;
use tz::datetime::FoundDateTimeKind;
use tz::{DateTime, TimeZone, UtcDateTime};

const DAY_SECS: i64 = 86_400;

/// Why `when` can never come, if it cannot.
pub(crate) fn refusal(when: &Trigger) -> Option<&'static str> {
    match when {
        Trigger::Every { period_ms: 0, .. } => Some("a period is at least one millisecond"),
        Trigger::Civil { hour, minute, .. } if *hour > 23 || *minute > 59 => {
            Some("a wall time is 00:00 to 23:59")
        }
        Trigger::Civil { zone, .. } if zone_of(zone).is_none() => {
            Some("the zone is no zone of the IANA list, spelled as it stands there")
        }
        Trigger::Civil { days, .. } if (1..days.len()).any(|n| days[..n].contains(&days[n])) => {
            Some("a day is named twice")
        }
        _ => None,
    }
}

/// `when` as it is kept: an interval with no first moment counts from `now`.
pub(crate) fn counted_from(when: Trigger, now: Moment) -> Trigger {
    match when {
        Trigger::Every {
            period_ms,
            first: None,
        } => Trigger::Every {
            period_ms,
            first: Some(now),
        },
        when => when,
    }
}

/// When a timer set to `when` at `now` is due: at its next occurrence. A one-time moment that has come already is due
/// at once (the core's rule: a deadline fires late), unless the timer has `rung` since that moment.
pub(crate) fn due(when: &Trigger, now: Moment, rung: Option<Moment>) -> Option<Moment> {
    let missed =
        || matches!(when, Trigger::At(at) if rung.is_none_or(|rung| rung < *at)).then_some(now);
    next_after(when, now).or_else(missed)
}

/// The first occurrence of `when` after `now`. However many were missed, the next one keeps the trigger's own times.
pub(crate) fn next_after(when: &Trigger, now: Moment) -> Option<Moment> {
    match when {
        Trigger::At(at) => Some(*at).filter(|at| *at > now),
        Trigger::Every { period_ms, first } => {
            let first = first.unwrap_or(now);
            if first > now {
                return Some(first);
            }
            let period = (*period_ms).max(1);
            let passed = (now.0 - first.0) / period;
            let ahead = period.saturating_mul(passed.saturating_add(1));
            Some(Moment(first.0.saturating_add(ahead)))
        }
        Trigger::Civil {
            hour,
            minute,
            zone,
            days,
        } => {
            let zone = zone_of(zone)?;
            let from = i64::try_from(now.0 / 1_000 + 1).ok()?;
            let today = DateTime::from_timespec(from, 0, zone.as_ref()).ok()?;
            let (year, month, day) = (today.year(), today.month(), today.month_day());
            let midnight = UtcDateTime::new(year, month, day, 0, 0, 0, 0).ok()?;
            let at = (0..=7)
                .filter_map(|n| {
                    UtcDateTime::from_timespec(midnight.unix_time() + n * DAY_SECS, 0).ok()
                })
                .filter(|day| days.is_empty() || days.contains(&weekday(day)))
                .filter_map(|day| shown_at(&zone, &day, *hour, *minute))
                .find(|at| *at >= from)?;
            Some(Moment(u64::try_from(at).ok()?.saturating_mul(1_000)))
        }
    }
}

/// The rules of the zone `name`, spelled as the zone list spells it (the look-up alone would take any case).
pub(crate) fn zone_of(name: &str) -> Option<TimeZone> {
    let (_, rules) = jiff_tzdb::get(name).filter(|(spelled, _)| *spelled == name)?;
    TimeZone::from_tz_data(rules).ok()
}

/// The library counts the days of a week from Sunday.
fn weekday(day: &UtcDateTime) -> Weekday {
    Weekday::ALL[usize::from(day.week_day() + 6) % 7]
}

/// The Unix second at which `zone` shows `hour:minute` on `day`: the earlier one where a change of the clocks shows it
/// twice, the first after the gap where a change skips it.
fn shown_at(zone: &TimeZone, day: &UtcDateTime, hour: u8, minute: u8) -> Option<i64> {
    let (year, month, day) = (day.year(), day.month(), day.month_day());
    let shown = DateTime::find(year, month, day, hour, minute, 0, 0, zone.as_ref()).ok()?;
    Some(match shown.into_inner().into_iter().next()? {
        FoundDateTimeKind::Normal(at) => at.unix_time(),
        FoundDateTimeKind::Skipped {
            after_transition, ..
        } => after_transition.unix_time(),
    })
}
