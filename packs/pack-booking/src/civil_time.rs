// PORTED FROM crates/oneiron/src/booking/solver/civil_date.rs @ fc850abbb26
//! Civil-date arithmetic, and the zone rules the solver is handed.
//!
//! The old code called the engine's one time-zone border directly. Here the border is an argument, [`ZoneRules`]: the
//! spine hands in the zone tables `calendar` uses, so this crate holds no zone data and reads no clock.

use crate::refusal::BookingRefusal;
use crate::span::Span;

pub const MINUTES_PER_DAY: u16 = 1_440;
pub const DAYS_PER_WEEK: u8 = 7;

/// Days from the epoch to Monday of the epoch week: `1970-01-01` was a Thursday.
const EPOCH_WEEKDAY_OFFSET: i64 = 3;

/// A wall time in a zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WallTime {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

/// Why a zone could not convert a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZoneFault {
    /// The wall time falls in a spring-forward gap: it never happens in that zone.
    NonexistentWallTime,
    /// The zone is unknown, or the instant is outside its tables; the text says which.
    Unresolvable(String),
}

/// The time-zone border the solver is handed.
///
/// `wall_to_utc` resolves a fall-back fold to the EARLIER offset and answers `NonexistentWallTime` in a gap;
/// `utc_to_wall` is total for every instant its tables cover. // NAMES[calendar]: the spine fills it from the zone tables
/// the core hands in (`core_schedule::civil::ZoneOffsets`, keeping the gap rule by a round trip; PORTED.md).
pub trait ZoneRules {
    /// # Errors
    /// `NonexistentWallTime` in a gap; `Unresolvable` for an unknown zone.
    fn wall_to_utc(&self, wall: &WallTime, zone: &str) -> Result<u64, ZoneFault>;
    /// # Errors
    /// `Unresolvable` for an unknown zone or an instant outside the tables.
    fn utc_to_wall(&self, utc: u64, zone: &str) -> Result<WallTime, ZoneFault>;
}

/// Days since `1970-01-01` for a proleptic Gregorian date (Hinnant's `days_from_civil`).
#[must_use]
pub fn days_from_civil(year: i32, month: u8, day: u8) -> i64 {
    let month = i64::from(month);
    let day = i64::from(day);
    let year = i64::from(year) - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let shifted_month = (month + 9) % 12;
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The inverse of [`days_from_civil`].
#[must_use]
pub fn civil_from_days(days: i64) -> (i32, u8, u8) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
    // Lossless: the month is 1..=12, the day 1..=31, the year within the zone tables' range.
    ((year + i64::from(month <= 2)) as i32, month as u8, day as u8)
}

/// A day since the epoch as `YYYY-MM-DD`.
#[must_use]
pub fn civil_date_text(days: i64) -> String {
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// `0 = Monday ..= 6 = Sunday`.
#[must_use]
pub const fn weekday_of(days: i64) -> u8 {
    (days + EPOCH_WEEKDAY_OFFSET).rem_euclid(DAYS_PER_WEEK as i64) as u8
}

/// The Monday-anchored week a day falls in.
#[must_use]
pub const fn week_of(days: i64) -> i64 {
    (days + EPOCH_WEEKDAY_OFFSET).div_euclid(DAYS_PER_WEEK as i64)
}

/// The civil day `utc` falls on in `zone`.
///
/// # Errors
/// The zone's fault.
pub fn local_day(zones: &dyn ZoneRules, utc: u64, zone: &str) -> Result<i64, ZoneFault> {
    let wall = zones.utc_to_wall(utc, zone)?;
    Ok(days_from_civil(wall.year, wall.month, wall.day))
}

/// The weekday and minute of the day `utc` falls on in `zone`.
///
/// # Errors
/// The zone's fault.
pub fn local_weekday_minute(zones: &dyn ZoneRules, utc: u64, zone: &str) -> Result<(u8, u16), ZoneFault> {
    let wall = zones.utc_to_wall(utc, zone)?;
    let weekday = weekday_of(days_from_civil(wall.year, wall.month, wall.day));
    Ok((weekday, u16::from(wall.hour) * 60 + u16::from(wall.minute)))
}

/// One occurrence of a wall window on `day`, as a half-open UTC span.
///
/// `None` when a boundary falls in a spring-forward gap, or the zone maps the window to nothing: that occurrence
/// does not exist and is skipped, never shifted into the next hour.
///
/// # Errors
/// `InvalidConfig` naming the host zone when the zone cannot be resolved.
pub fn wall_window_to_utc(
    zones: &dyn ZoneRules,
    day: i64,
    start_minute: u16,
    end_minute: u16,
    zone: &str,
) -> Result<Option<Span>, BookingRefusal> {
    let (Some(start), Some(end)) =
        (wall_minute_to_utc(zones, day, start_minute, zone)?, wall_minute_to_utc(zones, day, end_minute, zone)?)
    else {
        return Ok(None);
    };
    Ok((start < end).then_some(Span { start, end }))
}

/// A minute of the day in a zone as a UTC instant; minute 1440 is the next midnight.
fn wall_minute_to_utc(zones: &dyn ZoneRules, day: i64, minute: u16, zone: &str) -> Result<Option<u64>, BookingRefusal> {
    let carry = i64::from(minute / MINUTES_PER_DAY);
    let minute = minute % MINUTES_PER_DAY;
    let (year, month, civil_day) = civil_from_days(day + carry);
    let wall = WallTime { year, month, day: civil_day, hour: (minute / 60) as u8, minute: (minute % 60) as u8, second: 0 };
    match zones.wall_to_utc(&wall, zone) {
        Ok(utc) => Ok(Some(utc)),
        Err(ZoneFault::NonexistentWallTime) => Ok(None),
        Err(fault) => Err(host_zone_refusal(&fault)),
    }
}

/// A HOST zone's fault: the owner's row is wrong.
#[must_use]
pub fn host_zone_refusal(fault: &ZoneFault) -> BookingRefusal {
    BookingRefusal::InvalidConfig(format!("host time zone: {fault:?}"))
}

/// The VISITOR zone's fault: the request is wrong.
#[must_use]
pub fn visitor_zone_refusal(fault: &ZoneFault) -> BookingRefusal {
    BookingRefusal::InvalidConstraint(format!("visitor time zone: {fault:?}"))
}

/// Zones for the tests: fixed offsets, and one zone with a spring-forward gap.
#[cfg(test)]
pub(crate) mod test_zones {
    use super::{WallTime, ZoneFault, ZoneRules, civil_from_days, days_from_civil};

    /// `UTC`; `Test/Plus9` (+9 h); `Test/Gap`: UTC until 2026-03-08 02:00 wall, then +1 h, so 02:00 to 03:00 wall
    /// on that day never happens.
    pub(crate) struct TestZones;

    pub(crate) const GAP_DAY: i64 = 20_520; // 2026-03-08
    const GAP_AT: u64 = GAP_DAY as u64 * 86_400 + 2 * 3_600;

    fn wall_seconds(wall: &WallTime) -> i64 {
        days_from_civil(wall.year, wall.month, wall.day) * 86_400
            + i64::from(wall.hour) * 3_600
            + i64::from(wall.minute) * 60
            + i64::from(wall.second)
    }

    fn wall_of(seconds: i64) -> WallTime {
        let (year, month, day) = civil_from_days(seconds.div_euclid(86_400));
        let rest = seconds.rem_euclid(86_400);
        WallTime { year, month, day, hour: (rest / 3_600) as u8, minute: (rest % 3_600 / 60) as u8, second: (rest % 60) as u8 }
    }

    impl ZoneRules for TestZones {
        fn wall_to_utc(&self, wall: &WallTime, zone: &str) -> Result<u64, ZoneFault> {
            let seconds = wall_seconds(wall);
            let utc = match zone {
                "UTC" => seconds,
                "Test/Plus9" => seconds - 9 * 3_600,
                "Test/Gap" if seconds < GAP_AT as i64 => seconds,
                "Test/Gap" if seconds < GAP_AT as i64 + 3_600 => return Err(ZoneFault::NonexistentWallTime),
                "Test/Gap" => seconds - 3_600,
                other => return Err(ZoneFault::Unresolvable(other.to_owned())),
            };
            u64::try_from(utc).map_err(|_| ZoneFault::Unresolvable("before the epoch".to_owned()))
        }

        fn utc_to_wall(&self, utc: u64, zone: &str) -> Result<WallTime, ZoneFault> {
            let utc = i64::try_from(utc).map_err(|_| ZoneFault::Unresolvable("past the tables".to_owned()))?;
            Ok(wall_of(match zone {
                "UTC" => utc,
                "Test/Plus9" => utc + 9 * 3_600,
                "Test/Gap" if utc < GAP_AT as i64 => utc,
                "Test/Gap" => utc + 3_600,
                other => return Err(ZoneFault::Unresolvable(other.to_owned())),
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::test_zones::{GAP_DAY, TestZones};
    use super::*;

    proptest! {
        #[test]
        fn civil_from_days_inverts_days_from_civil(days in -1_000_000i64..1_000_000) {
            let (year, month, day) = civil_from_days(days);
            prop_assert_eq!(days_from_civil(year, month, day), days);
        }
    }

    #[test]
    fn the_epoch_is_a_thursday_and_weeks_start_on_monday() {
        assert_eq!(weekday_of(0), 3);
        assert_eq!(week_of(-3), 0);
        assert_eq!(week_of(-4), -1);
        assert_eq!(civil_date_text(0), "1970-01-01");
        assert_eq!(civil_date_text(GAP_DAY), "2026-03-08");
    }

    #[test]
    fn a_window_whose_boundary_falls_in_a_gap_is_skipped_not_shifted() {
        assert_eq!(wall_window_to_utc(&TestZones, GAP_DAY, 120, 240, "Test/Gap"), Ok(None));
        let after = wall_window_to_utc(&TestZones, GAP_DAY, 180, 240, "Test/Gap").unwrap().unwrap();
        assert_eq!(after.end - after.start, 3_600);
    }

    #[test]
    fn minute_1440_is_the_next_midnight() {
        let span = wall_window_to_utc(&TestZones, 0, 0, 1_440, "UTC").unwrap().unwrap();
        assert_eq!(span, Span::new(0, 86_400));
    }

    #[test]
    fn an_unknown_host_zone_is_the_owners_row_at_fault() {
        assert!(matches!(
            wall_window_to_utc(&TestZones, 0, 0, 60, "Nowhere/Else"),
            Err(BookingRefusal::InvalidConfig(_))
        ));
    }
}
