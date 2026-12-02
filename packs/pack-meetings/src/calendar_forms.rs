//! The forms of `calendar`'s two reads this pack calls, as its published names give them (field order matters:
//! postcard). `calendar` has not landed: a test pack in its place answers these forms.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::RowKey;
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

/// One attendee as `calendar.read` says it. `claim`: the key of the attendee's own claim, the source a line of a
/// brief that copies its words cites (`// NAMES[calendar]`: ordered from calendar's next run, at the form's end;
/// `None` in a put's input and wherever calendar gives no key).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttendeeSaid {
    pub who: String,
    pub role: String,
    pub partstat: String,
    pub claim: Option<RowKey>,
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
