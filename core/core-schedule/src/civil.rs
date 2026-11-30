// PORTED FROM crates/oneiron-schedule-contract/src/civil.rs @ fc850abbb26
//! Civil dates, and one zone's rules as values: what a wall-time trigger reads. The day of the week is data in
//! `core_decls::schedule`. The look-up of a zone's rules (the time-zone database) stays outside: the Gate hands its
//! answer in, as a value.

pub use core_decls::schedule::Weekday;
use std::collections::BTreeMap;

/// The zone rules this machine knows, by a zone's name: the one value the Gate hands to every move that computes a
/// wall time's occurrence (arming, finish, lapse, rebase, a changed key's hook). A zone not in it is not known here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KnownZones(pub BTreeMap<String, ZoneOffsets>);

impl KnownZones {
    /// No zone known.
    pub const NONE: KnownZones = KnownZones(BTreeMap::new());

    /// The rules of the zone named `zone`, when it is known here.
    pub fn offsets(&self, zone: &str) -> Option<&ZoneOffsets> {
        // A zone named with no offsets has no rules: it is not known, so a move refuses and leaves its row.
        self.0.get(zone).filter(|rules| !rules.offsets.is_empty())
    }
}

/// A date on the proleptic Gregorian calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CivilDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

impl CivilDate {
    /// Days since 1970-01-01 (the algorithm `days_from_civil` of the public page "chrono-Compatible Low-Level Date
    /// Algorithms").
    #[must_use]
    pub fn days_since_epoch(self) -> i64 {
        let month = i64::from(self.month);
        let year = i64::from(self.year) - i64::from(month <= 2);
        let era = year.div_euclid(400);
        let year_of_era = year - era * 400;
        let month_from_march = if month > 2 { month - 3 } else { month + 9 };
        let day_of_year = (153 * month_from_march + 2) / 5 + i64::from(self.day) - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        era * 146_097 + day_of_era - 719_468
    }

    /// The date `days` days after 1970-01-01 (the algorithm `civil_from_days` of the same page); `None` past the
    /// years an `i32` holds.
    #[must_use]
    pub fn from_days_since_epoch(days: i64) -> Option<Self> {
        let days = days.checked_add(719_468)?;
        let era = days.div_euclid(146_097);
        let day_of_era = days - era * 146_097;
        let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let month_from_march = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
        let month = if month_from_march < 10 { month_from_march + 3 } else { month_from_march - 9 };
        let year = year_of_era + era * 400 + i64::from(month <= 2);
        Some(Self { year: i32::try_from(year).ok()?, month: u8::try_from(month).ok()?, day: u8::try_from(day).ok()? })
    }

    /// The date `days` later; `None` out of range.
    #[must_use]
    pub fn plus_days(self, days: i64) -> Option<Self> {
        Self::from_days_since_epoch(self.days_since_epoch().checked_add(days)?)
    }

    /// Its day of the week (1970-01-01 was a Thursday).
    #[must_use]
    pub fn weekday(self) -> Weekday {
        let index = (self.days_since_epoch() + 3).rem_euclid(7);
        Weekday::ALL[usize::try_from(index).unwrap_or_default()]
    }
}

const SECS_PER_DAY: i64 = 86_400;

/// One zone's rules, as values: its offsets from UTC, each in force from its instant on. The old contract read them
/// through a handle (`ZoneRules`); here the Gate looks the zone up and hands this in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZoneOffsets {
    /// `(from, offset)`: from this Unix second on, the wall clock is UTC plus `offset` seconds. Ascending by `from`;
    /// the first offset also holds before its instant. Empty: no rules, and no wall time falls anywhere.
    pub offsets: Vec<(i64, i32)>,
}

impl ZoneOffsets {
    /// A zone at one offset from UTC at all times.
    pub fn fixed(offset_secs: i32) -> ZoneOffsets {
        ZoneOffsets { offsets: vec![(i64::MIN, offset_secs)] }
    }

    fn offset_at(&self, utc: i64) -> Option<i64> {
        let first = self.offsets.first()?;
        let at = self.offsets.iter().take_while(|(from, _)| *from <= utc).last().unwrap_or(first);
        Some(i64::from(at.1))
    }

    /// The date the Unix second `utc` falls on.
    pub fn date_of(&self, utc: u64) -> Option<CivilDate> {
        let utc = i64::try_from(utc).ok()?;
        CivilDate::from_days_since_epoch(utc.checked_add(self.offset_at(utc)?)?.div_euclid(SECS_PER_DAY))
    }

    /// The Unix second the wall time `hour:minute` on `date` falls on. A wall time a change of offset repeats takes
    /// the earlier instant; one a change skips takes the first instant after the gap. `None`: no rules, or out of range.
    pub fn wall_to_utc(&self, date: CivilDate, hour: u8, minute: u8) -> Option<u64> {
        let local = date
            .days_since_epoch()
            .checked_mul(SECS_PER_DAY)?
            .checked_add(i64::from(hour) * 3_600 + i64::from(minute) * 60)?;
        let fits = self
            .offsets
            .iter()
            .map(|(_, offset)| local - i64::from(*offset))
            .filter(|utc| self.offset_at(*utc) == Some(local - utc))
            .min();
        let gap_end = || {
            self.offsets.windows(2).find_map(|pair| {
                let ((_, before), (from, after)) = (pair[0], pair[1]);
                (local - i64::from(after) < from && from <= local - i64::from(before)).then_some(from)
            })
        };
        u64::try_from(fits.or_else(gap_end)?).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::{CivilDate, Weekday};

    #[test]
    fn dates_round_trip_through_their_day_count() {
        let epoch = CivilDate { year: 1970, month: 1, day: 1 };
        assert_eq!(epoch.days_since_epoch(), 0);
        assert_eq!(epoch.weekday(), Weekday::Thursday);
        let leap = CivilDate { year: 2028, month: 2, day: 29 };
        assert_eq!(CivilDate::from_days_since_epoch(leap.days_since_epoch()), Some(leap));
        assert_eq!(leap.plus_days(1), Some(CivilDate { year: 2028, month: 3, day: 1 }));
        for days in [-800_000_i64, -1, 0, 59, 365, 20_000, 2_000_000] {
            let date = CivilDate::from_days_since_epoch(days).expect("in range");
            assert_eq!(date.days_since_epoch(), days);
        }
        assert_eq!(CivilDate { year: 2026, month: 11, day: 15 }.weekday(), Weekday::Sunday);
    }
}

#[cfg(test)]
mod known_zones {
    use super::*;

    /// The door: a zone named with no rules is not a known zone, so a move refuses instead of ending the series.
    #[test]
    fn a_zone_named_with_no_offsets_is_not_known() {
        let mut zones = KnownZones(BTreeMap::new());
        zones.0.insert("Asia/Tokyo".to_string(), ZoneOffsets { offsets: Vec::new() });
        assert!(zones.offsets("Asia/Tokyo").is_none());
        zones.0.insert("Asia/Tokyo".to_string(), ZoneOffsets::fixed(9 * 3600));
        assert!(zones.offsets("Asia/Tokyo").is_some());
    }
}
