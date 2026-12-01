// PORTED FROM crates/oneiron/src/mail_pack/gmail.rs @ fc850abbb26
//! The moment of an RFC 5322 `Date` value, and the `Date` value of a moment. The old engine read the date with
//! `chrono`'s RFC 2822 parser after dropping a trailing comment; no outside crate may be added, so the reader here is
//! the pack's own and keeps chrono's rules: an optional day name, a two-digit year read as RFC 5322 section 4.3 says,
//! the obsolete zone names, seconds optional. It reads no clock: the moment is a value.

use core_pack_api::rows::scope::Moment;

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];

/// The moment of an RFC 2822 date (`Tue, 01 Dec 2026 13:59:00 +0900`), on the recording clock's scale. A trailing
/// comment (`(JST)`) is dropped. `None`: it does not read as a date, or it is before 1970.
pub fn moment_of(value: &str) -> Option<Moment> {
    let bare = value.split_once('(').map_or(value, |(head, _)| head).trim();
    let text = bare.split_once(',').map_or(bare, |(_, rest)| rest);
    let mut parts = text.split_whitespace();
    let day: i64 = parts.next()?.parse().ok()?;
    let month_name = parts.next()?.get(..3)?;
    let month = MONTHS.iter().position(|m| m.eq_ignore_ascii_case(month_name))? as i64 + 1;
    let year_text = parts.next()?;
    let year: i64 = year_text.parse().ok()?;
    let year = match year_text.len() {
        2 if year < 50 => year + 2000,
        2 | 3 => year + 1900,
        _ => year,
    };
    let mut clock = parts.next()?.split(':');
    let (hour, minute): (i64, i64) = (clock.next()?.parse().ok()?, clock.next()?.parse().ok()?);
    let second: i64 = clock.next().map_or(Some(0), |s| s.parse().ok())?;
    let offset = zone_seconds(parts.next()?)?;
    if parts.next().is_some() || clock.next().is_some() || !(1..=days_in_month(year, month)).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let seconds = days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second - offset;
    u64::try_from(seconds).ok().map(|s| Moment(s * 1_000))
}

/// A zone's offset east of UTC in seconds: `+hhmm`, `-hhmm`, or a name RFC 5322 section 4.3 keeps (military letters
/// and `-0000` read as UTC, as the RFC says they carry no offset).
fn zone_seconds(zone: &str) -> Option<i64> {
    if let [sign @ (b'+' | b'-'), digits @ ..] = zone.as_bytes()
        && digits.len() == 4
        && digits.iter().all(u8::is_ascii_digit)
    {
        let n: i64 = zone[1..].parse().ok()?;
        if n % 100 > 59 {
            return None;
        }
        return Some((n / 100 * 3_600 + n % 100 * 60) * if *sign == b'-' { -1 } else { 1 });
    }
    let hours = match zone.to_ascii_uppercase().as_str() {
        "UT" | "GMT" | "Z" => 0,
        "EDT" => -4,
        "EST" | "CDT" => -5,
        "CST" | "MDT" => -6,
        "MST" | "PDT" => -7,
        "PST" => -8,
        one if one.len() == 1 && one.bytes().all(|b| b.is_ascii_alphabetic() && b != b'J') => 0,
        _ => return None,
    };
    Some(hours * 3_600)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// A civil date to days since 1970-01-01 (H. Hinnant's algorithm).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let (era, yoe) = (year.div_euclid(400), year.rem_euclid(400));
    let mp = if month > 2 { month - 3 } else { month + 9 };
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * mp + 2) / 5 + day - 1 - 719_468
}

/// Days since 1970-01-01 to a civil date (H. Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

/// The RFC 5322 `Date` value of a moment, in UTC: `Tue, 01 Dec 2026 04:59:00 +0000`.
pub fn date_text(at: Moment) -> String {
    let seconds = i64::try_from(at.0 / 1_000).unwrap_or(i64::MAX / 2);
    let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let (year, month, day) = civil_from_days(days);
    let name = DAYS[days.rem_euclid(7) as usize];
    let month = MONTHS[(month - 1) as usize];
    let month = format!("{}{}", month[..1].to_ascii_uppercase(), &month[1..]);
    format!("{name}, {day:02} {month} {year} {:02}:{:02}:{:02} +0000", rest / 3_600, rest % 3_600 / 60, rest % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn the_forms_mail_writes_read_as_one_moment() {
        let at = moment_of("Tue, 01 Dec 2026 13:59:00 +0900").unwrap();
        assert_eq!(moment_of("1 Dec 2026 04:59 GMT"), Some(at));
        assert_eq!(moment_of("Mon, 30 Nov 2026 23:59:00 EST (Eastern)"), Some(at));
        assert_eq!(moment_of("Tue, 01 Dec 26 04:59:00 +0000"), Some(at));
        assert_eq!(moment_of("31 Feb 2026 00:00 +0000"), None);
        assert_eq!(moment_of("01 Dec 2026 04:59 +0000 trailing"), None);
    }

    proptest! {
        /// The `Date` written for any moment reads back as that moment, to the second.
        #[test]
        fn a_written_date_reads_back_as_its_moment(seconds in 0u64..8_000_000_000) {
            let at = Moment(seconds * 1_000);
            prop_assert_eq!(moment_of(&date_text(at)), Some(at));
        }
    }
}
