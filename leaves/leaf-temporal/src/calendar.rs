// PORTED FROM crates/oneiron-contracts/src/temporal.rs @ fc850abbb26
//! Calendar arithmetic: lines 145 to 203 and 863 to 1001 of the old file. The old reader counted in UTC with weeks
//! from Monday; here the zone and the first day of the week are the reference's values.

use super::TemporalExpression::{
    Calendar, LastMonth, LastWeek, LastYear, Recent, Rolling, Weekday, Yesterday,
};
use super::{
    RECENT_DAYS, SECONDS_PER_DAY, TemporalExpression, TemporalReference, TemporalUnit, TimeRange,
    WeekdayRelation,
};

const DAY: i128 = SECONDS_PER_DAY as i128;

/// The reader's zone: a span is counted in local seconds and given back in Unix seconds.
#[derive(Clone, Copy)]
struct Zone {
    offset: i128,
}

impl Zone {
    /// `length` local seconds from local `start`, clamped to the representable range; `None` when the whole span
    /// is before 1970-01-01T00:00Z (the old reader clamped it to the one second `0..=0` and used it as a window).
    fn span(self, start: i128, length: i128) -> Option<TimeRange> {
        let clamp = |value: i128| value.clamp(0, i128::from(u64::MAX)) as u64;
        let end = start - self.offset + length - 1;
        (end >= 0).then(|| TimeRange {
            start: clamp(start - self.offset),
            end: clamp(end),
        })
    }
}

/// The range of `expression` against a checked `reference` (its moment at most year 9999, its zone in range);
/// `None` for a calendar range wholly before 1970.
pub(super) fn resolve(expression: TemporalExpression, reference: TemporalReference) -> Option<TimeRange> {
    let now = reference.now;
    let zone = Zone {
        offset: i128::from(reference.utc_offset_secs),
    };
    let local = i128::from(now) + zone.offset;
    let today = local.div_euclid(DAY);
    match expression {
        Recent => Some(TimeRange {
            start: now.saturating_sub(RECENT_DAYS * SECONDS_PER_DAY),
            end: now,
        }),
        Yesterday => zone.span((today - 1) * DAY, DAY),
        LastWeek => zone.span((today - 7) * DAY, 7 * DAY),
        LastMonth => month_span(zone, today, -1, 1),
        LastYear => month_span(zone, today, -12, 12),
        Calendar { unit, offset } => {
            let moved = i128::from(offset);
            let aligned =
                |length: i128| zone.span(local - local.rem_euclid(length) + moved * length, length);
            match unit {
                TemporalUnit::Second => aligned(1),
                TemporalUnit::Minute => aligned(60),
                TemporalUnit::Hour => aligned(3_600),
                TemporalUnit::Day => aligned(DAY),
                TemporalUnit::Week => {
                    let first = today
                        - (monday_weekday(today) - i128::from(reference.week_start)).rem_euclid(7);
                    zone.span((first + moved * 7) * DAY, 7 * DAY)
                }
                TemporalUnit::Weekend => {
                    let monday = today - monday_weekday(today) + moved * 7;
                    zone.span((monday + 5) * DAY, 2 * DAY)
                }
                TemporalUnit::Month => month_span(zone, today, moved, 1),
                TemporalUnit::Quarter => month_span(zone, today, moved * 3, 3),
                TemporalUnit::Year => month_span(zone, today, moved * 12, 12),
            }
        }
        Weekday { weekday, relation } => {
            let today_weekday = monday_weekday(today);
            let target = i128::from(weekday);
            let day = match relation {
                WeekdayRelation::This => {
                    let first = i128::from(reference.week_start);
                    today - (today_weekday - first).rem_euclid(7) + (target - first).rem_euclid(7)
                }
                WeekdayRelation::Last => today - (today_weekday - target - 1).rem_euclid(7) - 1,
                WeekdayRelation::Next => today + (target - today_weekday - 1).rem_euclid(7) + 1,
            };
            zone.span(day * DAY, DAY)
        }
        Rolling { unit, count, ahead } => {
            let length = u64::from(count).saturating_mul(unit.seconds());
            Some(if ahead {
                TimeRange {
                    start: now,
                    end: now.saturating_add(length),
                }
            } else {
                TimeRange {
                    start: now.saturating_sub(length),
                    end: now,
                }
            })
        }
    }
}

/// 0 = Monday. Unix day 0, 1970-01-01, was a Thursday.
fn monday_weekday(day: i128) -> i128 {
    (day + 3).rem_euclid(7)
}

/// `months` calendar months starting at the `months`-aligned month that holds local day `today`, moved by `shift`.
fn month_span(zone: Zone, today: i128, shift: i128, months: i128) -> Option<TimeRange> {
    let (year, month) = civil_from_unix_days(today);
    let index = year * 12 + month - 1;
    let first = index - index.rem_euclid(months) + shift;
    let month_start =
        |index: i128| unix_days_from_civil(index.div_euclid(12), index.rem_euclid(12) + 1) * DAY;
    let start = month_start(first);
    zone.span(start, month_start(first + months) - start)
}

/// Year and month (1 to 12) of a Unix day, proleptic Gregorian.
fn civil_from_unix_days(days: i128) -> (i128, i128) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = mp + if mp < 10 { 3 } else { -9 };
    (yoe + era * 400 + i128::from(month <= 2), month)
}

/// The Unix day of the first of `month` (1 to 12) of `year`.
fn unix_days_from_civil(year: i128, month: i128) -> i128 {
    let year = year - i128::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
