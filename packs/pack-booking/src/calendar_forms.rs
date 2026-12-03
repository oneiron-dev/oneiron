//! The forms of `calendar`'s verbs this pack calls, as its published names give them (field order matters:
//! postcard). The tests compare each with the real pack `calendar`'s own, byte for byte
//! (`tests/booking/real_calendar.rs`).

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

/// A civil date and time as it was said.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WallClock {
    pub y: i32,
    pub mo: u8,
    pub d: u8,
    pub h: u8,
    pub mi: u8,
    pub s: u8,
}

/// One instant of an answer: UNIX seconds, the same instant on the wall of the zone the caller named, and that
/// zone's offset from UTC at the instant, in minutes east.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstantSeen {
    pub utc: u64,
    pub wall: WallClock,
    pub offset_minutes: i16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttendeeSaid {
    pub who: String,
    pub role: String,
    pub partstat: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExceptionOf {
    pub master: Id,
    pub original_start_utc: u64,
}

/// The input of `calendar.event.put`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventPut {
    pub uid: Option<String>,
    pub origin: Option<OriginSaid>,
    pub summary: String,
    pub description: String,
    pub time_kind: TimeKindSaid,
    pub free: bool,
    pub start: WallClock,
    pub end: Option<WallClock>,
    pub zone: Option<String>,
    pub rrule: Option<String>,
    pub exception_of: Option<ExceptionOf>,
    pub attendees: Vec<AttendeeSaid>,
    pub meeting_link: Option<String>,
    pub evidence: Vec<Id>,
}

/// The output of `calendar.event.put` and `calendar.event.cancel`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventPutOutput {
    pub event: Id,
    pub revision: u32,
    pub created: bool,
}

/// The input of `calendar.event.cancel`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventRef {
    pub event: Id,
}

/// The input of `calendar.busy`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusyQuery {
    pub from_utc: u64,
    pub to_utc: u64,
    pub zone: String,
    pub accounts: Vec<Id>,
    pub cursor: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusySpan {
    pub start: InstantSeen,
    /// The last busy second of the span.
    pub end: InstantSeen,
}

/// The output of `calendar.busy`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Busy {
    pub zone: String,
    pub spans: Vec<BusySpan>,
    pub next: Option<Vec<u8>>,
}

/// The input of `calendar.invite.send`; the recipients are in the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteArgs {
    pub event: Id,
    pub version: Id,
    pub mail_account: Id,
    pub cancel: bool,
}

/// The output of `calendar.invite.send`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteOutput {
    pub event: Id,
    pub sequence: u32,
    pub outgoing: Id,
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
    /// The first and the last second of the event on the UTC clock.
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
    pub attendee_outside: Vec<bool>,
    pub status_said_at: Option<u64>,
}

