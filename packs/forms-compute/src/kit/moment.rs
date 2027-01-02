//! Moments as the providers write them (RFC 3339, or seconds), and spans that never wrap.

use chrono::{DateTime, SecondsFormat};
use core_pack_api::rows::scope::Moment;

/// The moment the text says, cut to a millisecond. A time before 1970, or one without its offset, is none.
pub fn read(text: &str) -> Option<Moment> {
    let ms = DateTime::parse_from_rfc3339(text).ok()?.timestamp_millis();
    u64::try_from(ms).ok().map(Moment)
}

/// The moment in UTC with milliseconds: `2026-12-31T23:59:59.000Z`.
pub fn write(at: Moment) -> Option<String> {
    let at = DateTime::from_timestamp_millis(i64::try_from(at.0).ok()?)?;
    Some(at.to_rfc3339_opts(SecondsFormat::Millis, true))
}

pub fn from_seconds(seconds: u64) -> Option<Moment> {
    seconds.checked_mul(1000).map(Moment)
}

pub fn after(at: Moment, ms: u64) -> Option<Moment> {
    at.0.checked_add(ms).map(Moment)
}

pub fn before(at: Moment, ms: u64) -> Option<Moment> {
    at.0.checked_sub(ms).map(Moment)
}

/// From one moment to a later one; `None` when the later one is the earlier.
pub fn between(from: Moment, to: Moment) -> Option<u64> {
    to.0.checked_sub(from.0)
}

/// Whole seconds that cover the span.
pub fn seconds_up(ms: u64) -> u64 {
    ms.div_ceil(1000)
}
