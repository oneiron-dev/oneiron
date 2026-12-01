// PORTED FROM crates/oneiron/src/mail_pack/gmail.rs @ fc850abbb26
//! The moment of an RFC 5322 `Date` value, and the `Date` value of a moment, both through `chrono`'s RFC 2822 reader
//! and writer, as the old engine read and wrote them: a year, a clock or a zone out of range is no date, and a leap
//! second is the second before it. It reads no clock: the moment is a value.

use chrono::{DateTime, Datelike};
use core_pack_api::rows::scope::Moment;

/// The moment of an RFC 2822 date (`Tue, 01 Dec 2026 13:59:00 +0900`), on the recording clock's scale. A trailing
/// comment (` (JST)`) is dropped. `None`: it does not read as a date, or it is before 1970 or past the scale.
pub fn moment_of(value: &str) -> Option<Moment> {
    let bare = value.split_once(" (").map_or(value, |(head, _)| head).trim();
    let seconds = DateTime::parse_from_rfc2822(bare).ok()?.timestamp();
    u64::try_from(seconds).ok()?.checked_mul(1_000).map(Moment)
}

/// The RFC 5322 `Date` value of a moment, in UTC: `Tue, 1 Dec 2026 04:59:00 +0000`. `None`: a moment past the year
/// 9999, which the form cannot write.
pub fn date_text(at: Moment) -> Option<String> {
    let date = DateTime::from_timestamp(i64::try_from(at.0 / 1_000).ok()?, 0)?;
    (date.year() <= 9_999).then(|| date.to_rfc2822())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn the_forms_mail_writes_read_as_one_moment() {
        let at = Some(Moment(1_796_101_140_000));
        assert_eq!(moment_of("Tue, 01 Dec 2026 13:59:00 +0900"), at);
        assert_eq!(moment_of("1 Dec 2026 04:59 GMT"), at);
        assert_eq!(moment_of("Mon, 30 Nov 2026 23:59:00 EST (Eastern)"), at);
        assert_eq!(moment_of("Tue, 01 Dec 26 04:59:00 +0000"), at);
        assert_eq!(moment_of("31 Feb 2026 00:00 +0000"), None);
        assert_eq!(moment_of("01 Dec 2026 04:59 +0000 trailing"), None);
    }

    /// A year or a clock out of range is no date: never a panic, never a moment that wrapped.
    #[test]
    fn a_date_out_of_range_is_no_date() {
        for value in [
            "01 Jan 600000000 00:00:00 +0000",
            "01 Jan 99999999999999999 00:00:00 +0000",
            "01 Jan 2026 -1:00:00 +0000",
            "01 Jan 2026 24:00:00 +0000",
            "01 Jan 2026 00:00:00 +2500",
            "01 Jan 2026 00:00:00 -2400",
        ] {
            assert_eq!(moment_of(value), None, "{value}");
        }
        assert_eq!(date_text(Moment(u64::MAX)), None);
        assert_eq!(date_text(Moment(400_000_000_000_000)), None);
    }

    /// A leap second is read as the second before it, as the old reader's Unix seconds were.
    #[test]
    fn a_leap_second_is_the_second_before_it() {
        assert_eq!(moment_of("31 Dec 2016 23:59:60 +0000"), Some(Moment(1_483_228_799_000)));
    }

    proptest! {
        /// The `Date` written for any moment reads back as that moment, to the second.
        #[test]
        fn a_written_date_reads_back_as_its_moment(seconds in 0u64..8_000_000_000) {
            let at = Moment(seconds * 1_000);
            prop_assert_eq!(moment_of(&date_text(at).unwrap()), Some(at));
        }
    }
}
