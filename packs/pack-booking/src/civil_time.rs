// PORTED FROM crates/oneiron/src/booking/solver/civil_date.rs @ fc850abbb26
//! The zone border the solver is handed, in day numbers.
//!
//! The old code called the engine's one time-zone border directly and did its own civil-date arithmetic. Here the
//! border is an argument and speaks in DAY NUMBERS on a zone's wall (days since 1970-01-01 and the second of the
//! day): this crate holds no zone data, reads no clock and does no year, month and day arithmetic. Zone data is
//! `calendar`'s alone until the contract shows civil time (BOOK-N1): the body serves `UTC`, whose wall is the
//! timeline itself ([`UtcWall`]); a civil date for display comes from a [`CivilWall`], which nothing fills yet.

use crate::refusal::BookingRefusal;
use crate::span::Span;

pub const MINUTES_PER_DAY: u16 = 1_440;
pub const DAYS_PER_WEEK: u8 = 7;
const SECONDS_PER_DAY: u64 = 86_400;

/// Days from the epoch to Monday of the epoch week: `1970-01-01` was a Thursday.
const EPOCH_WEEKDAY_OFFSET: i64 = 3;

/// A moment on a zone's wall: the day since `1970-01-01` on that wall, and the second of that day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WallMoment {
    pub day: i64,
    pub second_of_day: u32,
}

/// A civil date and time on a zone's wall, for display.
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
/// `utc_to_wall` is total for every instant its tables cover.
pub trait ZoneRules {
    /// # Errors
    /// `NonexistentWallTime` in a gap; `Unresolvable` for an unknown zone.
    fn wall_to_utc(&self, wall: WallMoment, zone: &str) -> Result<u64, ZoneFault>;
    /// # Errors
    /// `Unresolvable` for an unknown zone or an instant outside the tables.
    fn utc_to_wall(&self, utc: u64, zone: &str) -> Result<WallMoment, ZoneFault>;
}

/// The civil date and time of an instant on a zone's wall, for what a person is shown (a link's text, a label).
/// Nothing in a vault fills it yet (BOOK-N1): `calendar` answers a wall time only for the instants of its own
/// answers.
pub trait CivilWall {
    /// # Errors
    /// `Unresolvable` for an unknown zone or an instant outside the tables.
    fn civil(&self, utc: u64, zone: &str) -> Result<WallTime, ZoneFault>;
}

/// The one wall that needs no zone data: `UTC`, where a day is 86,400 seconds of the timeline. Every other zone is
/// `Unresolvable` here (BOOK-N1).
pub struct UtcWall;

/// The zone name [`UtcWall`] serves.
pub const UTC: &str = "UTC";

impl ZoneRules for UtcWall {
    fn wall_to_utc(&self, wall: WallMoment, zone: &str) -> Result<u64, ZoneFault> {
        let day = u64::try_from(wall.day).map_err(|_| ZoneFault::Unresolvable("before the epoch".to_owned()))?;
        if zone != UTC {
            return Err(ZoneFault::Unresolvable(zone.to_owned()));
        }
        day.checked_mul(SECONDS_PER_DAY).and_then(|s| s.checked_add(u64::from(wall.second_of_day))).ok_or_else(|| ZoneFault::Unresolvable("past the tables".to_owned()))
    }

    fn utc_to_wall(&self, utc: u64, zone: &str) -> Result<WallMoment, ZoneFault> {
        if zone != UTC {
            return Err(ZoneFault::Unresolvable(zone.to_owned()));
        }
        // Lossless: a u64 of seconds divided by 86,400 fits an i64, and the remainder a u32.
        Ok(WallMoment { day: (utc / SECONDS_PER_DAY) as i64, second_of_day: (utc % SECONDS_PER_DAY) as u32 })
    }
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

/// The instant of a date and time said ON THE UTC WALL, in UNIX seconds: `None` for a date or a time that does not
/// exist (a 30th of February, a 25th hour) or lies before the epoch. The one wall a date is turned into an instant
/// on with no zone data (a press's wall times are checked against its slot before anything is written).
#[must_use]
pub fn utc_wall_instant(year: i32, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Option<u64> {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let month_days = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if !(1..=12).contains(&month) || day == 0 || day > month_days[usize::from(month) - 1] || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    // Hinnant's `days_from_civil`.
    let shifted_year = i64::from(year) - i64::from(month <= 2);
    let era = shifted_year.div_euclid(400);
    let year_of_era = shifted_year - era * 400;
    let shifted_month = (i64::from(month) + 9) % 12;
    let day_of_year = (153 * shifted_month + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = u64::try_from(era * 146_097 + day_of_era - 719_468).ok()?;
    days.checked_mul(SECONDS_PER_DAY)?.checked_add(u64::from(hour) * 3_600 + u64::from(minute) * 60 + u64::from(second))
}

/// The day `utc` falls on in `zone`, as days since `1970-01-01` on that zone's wall.
///
/// # Errors
/// The zone's fault.
pub fn local_day(zones: &dyn ZoneRules, utc: u64, zone: &str) -> Result<i64, ZoneFault> {
    Ok(zones.utc_to_wall(utc, zone)?.day)
}

/// The weekday and minute of the day `utc` falls on in `zone`.
///
/// # Errors
/// The zone's fault.
pub fn local_weekday_minute(zones: &dyn ZoneRules, utc: u64, zone: &str) -> Result<(u8, u16), ZoneFault> {
    let wall = zones.utc_to_wall(utc, zone)?;
    // Lossless: a second of the day is under 86,400, its minute under 1,440.
    Ok((weekday_of(wall.day), (wall.second_of_day / 60) as u16))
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
    let wall = WallMoment { day: day + carry, second_of_day: u32::from(minute) * 60 };
    match zones.wall_to_utc(wall, zone) {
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

/// Zones for the tests: fixed offsets, and one zone with a spring-forward gap. The civil dates of the tests' walls
/// are made here, for the tests alone: in a vault they are `calendar`'s to say.
#[cfg(test)]
pub(crate) mod test_zones {
    use super::{CivilWall, WallMoment, WallTime, ZoneFault, ZoneRules};

    /// `UTC`; `Test/Plus9` (+9 h); `Test/Gap`: UTC until 2026-03-08 02:00 wall, then +1 h, so 02:00 to 03:00 wall
    /// on that day never happens.
    pub(crate) struct TestZones;

    pub(crate) const GAP_DAY: i64 = 20_520; // 2026-03-08
    const GAP_AT: u64 = GAP_DAY as u64 * 86_400 + 2 * 3_600;

    /// The inverse of Hinnant's `days_from_civil`, for the tests' civil walls.
    pub(crate) fn civil_from_days(days: i64) -> (i32, u8, u8) {
        let shifted = days + 719_468;
        let era = shifted.div_euclid(146_097);
        let day_of_era = shifted - era * 146_097;
        let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let year = year_of_era + era * 400;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let shifted_month = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
        let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
        ((year + i64::from(month <= 2)) as i32, month as u8, day as u8)
    }

    fn wall_seconds(wall: WallMoment) -> i64 {
        wall.day * 86_400 + i64::from(wall.second_of_day)
    }

    fn offset_wall(utc: u64, zone: &str) -> Result<i64, ZoneFault> {
        let utc = i64::try_from(utc).map_err(|_| ZoneFault::Unresolvable("past the tables".to_owned()))?;
        Ok(match zone {
            "UTC" => utc,
            "Test/Plus9" => utc + 9 * 3_600,
            "Test/Gap" if utc < GAP_AT as i64 => utc,
            "Test/Gap" => utc + 3_600,
            other => return Err(ZoneFault::Unresolvable(other.to_owned())),
        })
    }

    impl ZoneRules for TestZones {
        fn wall_to_utc(&self, wall: WallMoment, zone: &str) -> Result<u64, ZoneFault> {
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

        fn utc_to_wall(&self, utc: u64, zone: &str) -> Result<WallMoment, ZoneFault> {
            let seconds = offset_wall(utc, zone)?;
            Ok(WallMoment { day: seconds.div_euclid(86_400), second_of_day: seconds.rem_euclid(86_400) as u32 })
        }
    }

    impl CivilWall for TestZones {
        fn civil(&self, utc: u64, zone: &str) -> Result<WallTime, ZoneFault> {
            let seconds = offset_wall(utc, zone)?;
            let (year, month, day) = civil_from_days(seconds.div_euclid(86_400));
            let rest = seconds.rem_euclid(86_400);
            Ok(WallTime { year, month, day, hour: (rest / 3_600) as u8, minute: (rest % 3_600 / 60) as u8, second: (rest % 60) as u8 })
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::test_zones::{GAP_DAY, TestZones, civil_from_days};
    use super::*;

    proptest! {
        /// The wall of `UTC` is the timeline: every instant reads back as itself, and no other zone is served.
        #[test]
        fn the_utc_wall_reads_every_instant_back_and_serves_no_other_zone(utc in 0u64..4_000_000_000) {
            let wall = UtcWall.utc_to_wall(utc, UTC).unwrap();
            prop_assert_eq!(UtcWall.wall_to_utc(wall, UTC), Ok(utc));
            prop_assert_eq!(TestZones.utc_to_wall(utc, UTC), Ok(wall));
            prop_assert!(matches!(UtcWall.utc_to_wall(utc, "Europe/Berlin"), Err(ZoneFault::Unresolvable(_))));
            prop_assert!(matches!(UtcWall.wall_to_utc(wall, "Europe/Berlin"), Err(ZoneFault::Unresolvable(_))));
        }
    }

    #[test]
    fn the_epoch_is_a_thursday_and_weeks_start_on_monday() {
        assert_eq!(weekday_of(0), 3);
        assert_eq!(week_of(-3), 0);
        assert_eq!(week_of(-4), -1);
        assert_eq!(super::test_zones::civil_from_days(GAP_DAY), (2026, 3, 8));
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

    /// The UTC wall's instant of a date is the inverse of the civil date of a day, over every day of 400 years
    /// from the epoch; a date or a time that does not exist, and a day before the epoch, have none.
    #[test]
    fn the_utc_walls_instant_of_a_date_is_its_day_and_second_and_a_date_that_does_not_exist_has_none() {
        for day in (0..146_097_i64).step_by(13).chain([58, 59, 60, 365, 366, 789, 11_016, 20_520]) {
            let (year, month, of_month) = civil_from_days(day);
            assert_eq!(utc_wall_instant(year, month, of_month, 13, 30, 59), Some(day as u64 * 86_400 + 13 * 3_600 + 30 * 60 + 59), "day {day}: {year}-{month}-{of_month}");
        }
        assert_eq!(utc_wall_instant(1970, 1, 1, 0, 0, 0), Some(0));
        assert_eq!(utc_wall_instant(2024, 2, 29, 0, 0, 0), Some(19_782 * 86_400), "a leap day");
        for never in [(2026, 2, 30, 9, 0, 0), (2025, 2, 29, 9, 0, 0), (2026, 13, 1, 9, 0, 0), (2026, 0, 1, 9, 0, 0), (2026, 4, 31, 9, 0, 0), (2026, 4, 0, 9, 0, 0), (2026, 4, 1, 24, 0, 0), (2026, 4, 1, 9, 60, 0), (2026, 4, 1, 9, 0, 60), (1969, 12, 31, 23, 59, 59)] {
            assert_eq!(utc_wall_instant(never.0, never.1, never.2, never.3, never.4, never.5), None, "{never:?}");
        }
    }
}
