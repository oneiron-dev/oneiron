//! The forms of `calendar`'s two reads this pack calls, as its published names give them (field order matters:
//! postcard). The tests compare each with the real pack `calendar`'s own, byte for byte (`tests/meetings/real_calendar.rs`).

use core_pack_api::base::fingerprint::Id;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OriginSaid {
    Dreamer,
    Native,
    Imported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimeKindSaid {
    Absolute,
    Zoned,
    Floating,
    AllDay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StatusSaid {
    Confirmed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StatusBasis {
    ImportedCancel,
    ImportedAbsence,
    Owner,
    Booking,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WallClock {
    pub y: i32,
    pub mo: u8,
    pub d: u8,
    pub h: u8,
    pub mi: u8,
    pub s: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExceptionOf {
    pub master: Id,
    pub original_start_utc: u64,
}

/// One attendee as `calendar.read` says it: calendar's published form, three fields (an element of a list: postcard
/// is not self-describing, so one field more misreads every answer). The key of the attendee's own claim is read
/// through Memory ([`crate::body`]), never from this form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttendeeSaid {
    pub who: String,
    pub role: String,
    pub partstat: String,
}

impl AttendeeSaid {
    /// The value of the attendee's `calendar.attendee` claim in calendar's COUNTED form,
    /// `<n>:<role><m>:<partstat><address as said>` (`n`, `m`: the lengths in bytes; no character ends a field).
    pub fn claim_value(&self) -> String {
        format!("{}:{}{}:{}{}", self.role.len(), self.role, self.partstat.len(), self.partstat, self.who)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassportSeen {
    pub system: String,
    pub uid: String,
    pub revision: u32,
    pub content_hash: [u8; 32],
    pub outbound: bool,
    pub seen_at: u64,
    pub present: bool,
    pub admitted: bool,
}

/// The output of `calendar.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventSeen {
    pub event: Id,
    pub version: Id,
    pub uid: String,
    pub revision: u32,
    pub origin: OriginSaid,
    pub summary: String,
    pub description: String,
    pub time_kind: TimeKindSaid,
    pub free: bool,
    pub start: WallClock,
    pub end: Option<WallClock>,
    pub span_utc: Option<(u64, u64)>,
    pub zone: Option<String>,
    pub rrule: Option<String>,
    pub exception_of: Option<ExceptionOf>,
    pub attendees: Vec<AttendeeSaid>,
    pub meeting_link: Option<String>,
    pub status: StatusSaid,
    pub status_basis: Option<StatusBasis>,
    pub proposed: bool,
    pub passports: Vec<PassportSeen>,
    /// One for each of `attendees`, in their order: `true` when calendar shows the attendee OUTSIDE the vault.
    pub attendee_outside: Vec<bool>,
    /// The moment the status was said, UNIX seconds; `None` when no status was ever said.
    pub status_said_at: Option<u64>,
}

/// The input of `calendar.occurrences`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OccurrencesQuery {
    pub event: Option<Id>,
    pub from_utc: u64,
    pub to_utc: u64,
    pub zone: String,
    pub cursor: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstantSeen {
    pub utc: u64,
    pub wall: WallClock,
    pub offset_minutes: i16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OccurrenceSeen {
    pub event: Id,
    pub start: InstantSeen,
    pub end: InstantSeen,
    pub all_day: bool,
}

/// The output of `calendar.occurrences`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Occurrences {
    pub zone: String,
    pub items: Vec<OccurrenceSeen>,
    pub next: Option<Vec<u8>>,
}
