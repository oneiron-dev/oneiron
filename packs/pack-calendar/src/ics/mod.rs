// COPIED FROM crates/oneiron/src/calendar/ics/mod.rs @ fc850abbb26
//! ICS (RFC 5545) codec: feed parse half plus iMIP emit half.
//!
//! The parse half (CAL-02, ONE-1784) turns a complete `.ics` feed body into
//! calendar-owned Rust rows. Parsing runs through the already-landed
//! `icalendar` dependency, but no `icalendar` type crosses a public signature
//! here — the crate's parser types stay private to this module, exactly like
//! the IANA database stays private to [`crate::tz`].
//!
//! Three laws the parse half owns:
//!
//! * **Per-VEVENT hashing, never whole-feed.** [`ParsedVEvent::content_hash`]
//!   is SHA-256 over a deterministic canonical VEVENT representation, so one
//!   unchanged event in a changed feed still diffs as unchanged. `DTSTAMP` is
//!   excluded from the canonical form: it changes on every export and would
//!   make the same-SEQUENCE skip path unreachable.
//! * **Completeness before truth.** [`parse_ics_feed`] fails the whole feed
//!   unless the input is a complete `VCALENDAR` document (strict begin/end
//!   sentinel check plus a full parse). A truncated or malformed body is a
//!   typed [`crate::calendar_error::CalendarError::IcsParse`], never a partial event set the
//!   diff could mistake for source absence.
//! * **Transparency is validated to the wire tokens.** `TRANSP` maps through
//!   [`crate::claim_values::CalendarBusyTransparency::from_ics_transp`], which fails
//!   closed to busy for absent, opaque, or unknown values.
//!
//! Timezone handling: `DTSTART`/`DTEND` in UTC (`...Z`) form convert directly;
//! `TZID`-parametrized wall times cross the CAL-01 border
//! ([`crate::tz::wall_to_utc`]); floating times (no `Z`, no `TZID`) convert
//! to `None` — the adapter never guesses a zone for them, and the runner
//! treats a missing instant as "no usable time", not as an error.
//!
//! The emit half (CAL-04, ONE-1786) is the mirror: it turns our meeting state
//! into the exact `text/calendar` bytes an iMIP part carries. `METHOD` is
//! always explicit, UID is rendered once with a strictly increasing SEQUENCE,
//! and the event's own zone label rides beside the UTC instants, validated
//! against the IANA database first. See [`emit_imip_ics`] and
//! [`ImipEmitRequest`].

mod calendar_timezone;
mod emit;
mod parse;

pub use self::emit::{CalendarInviteMethod, IMIP_EVENT_TZID_PROPERTY, IMIP_PRODUCT_ID, ImipEmitRequest, emit_imip_ics};
pub use self::parse::{ParsedCalendarProperties, ParsedIcsFeed, ParsedVEvent, parse_ics_feed, parse_ics_feed_in_text_order};

pub use self::calendar_timezone::{ics_vtimezone_tzid, ics_with_calendar_timezone};
pub use self::emit::emit_imip_ics_with_organizer_zones;
pub use self::parse::{
    InviteIcsIdentity, ics_calendar_property_values, ics_calendar_timezone, invite_identity, plain_zone_name,
    push_collection_zone_line,
};
// The escaping and the UTC stamp of a rendered text, for the push's own renderer (`body/push.rs`).
pub(crate) use emit::{escape_ics_text, ics_utc_timestamp};
