// PORTED FROM crates/oneiron/src/calendar/claims/codec.rs @ fc850abbb26
//! The structural checks a `calendar.*` claim value passes before it is written (old `claims/codec.rs` lines 145
//! to 340 and 554 to 645, with the two bounds of `claims/predicates.rs` lines 81 to 85). The value forms are typed
//! (`claim_values`), so the old key-set and closed-token checks are the forms themselves and the contract's strict
//! reader; what stays are the bounds and the ranges a type does not hold.

use crate::calendar_error::CalendarError;
use crate::claim_values::{
    CalendarAttendeeValue, CalendarSeriesExceptionValue, CalendarSeriesMasterValue, CalendarWallTimeValue,
};

/// Upper bound for every bounded text field of the family (a zone, a UID, an attendee's address, role and
/// status, a meeting link). The description is the event's document and never passes here (brief section 9).
pub const MAX_TEXT_BYTES: usize = 512;

/// Upper bound for verbatim RFC 5545 recurrence text.
pub const MAX_RRULE_BYTES: usize = 2048;

/// Bounded, non-empty, control-character-free text.
pub fn check_bounded_text(value: &str) -> Result<(), CalendarError> {
    if value.is_empty() || value.len() > MAX_TEXT_BYTES {
        return Err(invalid_claim("calendar text field length invalid"));
    }
    if value.chars().any(char::is_control) {
        return Err(invalid_claim("calendar text field has control characters"));
    }
    Ok(())
}

/// Verbatim RFC 5545 text: bounded and non-empty, never parsed at this layer; CR and LF are allowed.
pub fn check_rrule_text(value: &str) -> Result<(), CalendarError> {
    if value.is_empty() || value.len() > MAX_RRULE_BYTES {
        return Err(invalid_claim("calendar rrule length invalid"));
    }
    if value.chars().any(|c| c.is_control() && c != '\r' && c != '\n') {
        return Err(invalid_claim("calendar rrule has control characters"));
    }
    Ok(())
}

/// The ranges of a `calendar.wall_time` start and its exclusive end. Storage, not a calendar computation: the
/// day of month is not checked against the month, and a second of 60 admits a leap second.
pub fn check_wall_time(
    start: &CalendarWallTimeValue,
    end: Option<&CalendarWallTimeValue>,
) -> Result<(), CalendarError> {
    for wall in std::iter::once(start).chain(end) {
        let in_range = (1..=12).contains(&wall.mo)
            && (1..=31).contains(&wall.d)
            && wall.h <= 23
            && wall.mi <= 59
            && wall.s <= 60;
        if !in_range {
            return Err(invalid_claim("calendar wall_time field out of range"));
        }
    }
    Ok(())
}

/// A `calendar.series_master` value: its rule text and its zone within their bounds.
pub fn check_series_master(value: &CalendarSeriesMasterValue) -> Result<(), CalendarError> {
    check_rrule_text(&value.rrule)?;
    check_bounded_text(&value.tz)?;
    // The value's text parts its fields with `;` and the zone stands before the rule: a zone's name holds none.
    if value.tz.contains(';') {
        return Err(invalid_claim("calendar series zone holds a field separator"));
    }
    Ok(())
}

/// A `calendar.series_exception` value: its UID within the bound.
pub fn check_series_exception(value: &CalendarSeriesExceptionValue) -> Result<(), CalendarError> {
    check_bounded_text(&value.uid)
}

/// A `calendar.attendee` value: vendor role and status kept verbatim, each bounded and non-empty.
pub fn check_attendee(value: &CalendarAttendeeValue) -> Result<(), CalendarError> {
    check_bounded_text(&value.who)?;
    check_bounded_text(&value.role)?;
    check_bounded_text(&value.partstat)
}

/// A `calendar.meeting_link`: structural only; tolerant extraction stays with the reader of the source.
pub fn check_meeting_link(value: &str) -> Result<(), CalendarError> {
    check_bounded_text(value)
}

fn invalid_claim(reason: &'static str) -> CalendarError {
    CalendarError::InvalidClaimValue { reason }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_text_refuses_empty_long_and_control_text() {
        assert!(check_bounded_text("Europe/London").is_ok());
        assert!(check_bounded_text("").is_err());
        assert!(check_bounded_text(&"x".repeat(MAX_TEXT_BYTES)).is_ok());
        assert!(check_bounded_text(&"x".repeat(MAX_TEXT_BYTES + 1)).is_err());
        assert!(check_bounded_text("a\u{7}b").is_err());
        assert!(check_rrule_text("FREQ=DAILY\r\n").is_ok(), "a rule may carry CR and LF");
        assert!(check_rrule_text("FREQ=DAILY\u{0}").is_err());
        assert!(check_rrule_text(&"x".repeat(MAX_RRULE_BYTES + 1)).is_err());
    }

    #[test]
    fn wall_time_ranges_hold_for_the_start_and_the_end() {
        let start = CalendarWallTimeValue { y: 2026, mo: 2, d: 31, h: 23, mi: 59, s: 60 };
        assert!(check_wall_time(&start, None).is_ok(), "storage: no day-of-month check, a leap second");
        let bad_end = CalendarWallTimeValue { h: 24, ..start };
        assert!(check_wall_time(&start, Some(&bad_end)).is_err());
        assert!(check_wall_time(&CalendarWallTimeValue { mo: 0, ..start }, None).is_err());
    }
}
