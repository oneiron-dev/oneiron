// PORTED FROM crates/oneiron/src/calendar/mod.rs @ fc850abbb26
//! The one error of the calendar's pure modules (old `CalendarError`, lines 91 to 193): only the variants a pure
//! module answers. The fetch, custody, ingest and identity variants belong to the body and are left for the spine.

use crate::tz::WallTime;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CalendarError {
    /// The named zone is not in the IANA database. Never a silent UTC fallback.
    UnknownTimeZone { tz: String },
    /// The civil fields are not a real date and time, or their instant is outside the supported range.
    InvalidWallTime,
    /// The civil time falls in a spring-forward gap and has no instant; the caller decides skip or shift.
    NonexistentWallTime { wall: WallTime, tz: String },
    /// The timestamp is past the supported conversion range.
    TimestampOutOfRange { utc: u64 },
    /// The recurrence text is not RFC 5545 the pack can expand; never answered with a short or empty series.
    InvalidRecurrenceRule { rule: String },
    /// The expansion window runs backwards: a caller's mistake, not an empty answer.
    InvalidRecurrenceWindow,
    /// The calendar text is not a complete, parseable `VCALENDAR`; never read as content or as removal.
    IcsParse { reason: String },
    /// The iMIP text could not be rendered; never a partial or method-less text.
    ImipEmit { reason: String },
    /// The invitation breaks the UID/SEQUENCE law: refusing to send is the right outcome, not a fault.
    InviteRefused { reason: String },
    /// A calendar selector names a blank system (old `crate::Error::InvalidKey`).
    InvalidSelector,
    /// A claim value is out of its bounds (old `crate::Error::InvalidClaimBody`).
    InvalidClaimValue { reason: &'static str },
}

impl std::fmt::Display for CalendarError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownTimeZone { tz } => write!(f, "unknown IANA time zone: {tz}"),
            Self::InvalidWallTime => f.write_str("invalid wall time"),
            Self::NonexistentWallTime { tz, .. } => write!(f, "wall time does not exist in time zone {tz}"),
            Self::TimestampOutOfRange { utc } => {
                write!(f, "UTC timestamp is outside the supported calendar range: {utc}")
            }
            Self::InvalidRecurrenceRule { rule } => write!(f, "invalid or unsupported recurrence rule: {rule}"),
            Self::InvalidRecurrenceWindow => f.write_str("invalid recurrence window"),
            Self::IcsParse { reason } => write!(f, "ICS feed parse failure: {reason}"),
            Self::ImipEmit { reason } => write!(f, "iMIP emit failure: {reason}"),
            Self::InviteRefused { reason } => write!(f, "calendar invite refused: {reason}"),
            Self::InvalidSelector => f.write_str("a calendar selector names a blank system"),
            Self::InvalidClaimValue { reason } => write!(f, "invalid calendar claim value: {reason}"),
        }
    }
}

impl std::error::Error for CalendarError {}
