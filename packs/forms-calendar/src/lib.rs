//! The forms of the calendar, as `calendar` publishes them: a time as it is said and as it is seen, an event put,
//! read, listed and sent to its guests, and the spans that are busy; and the names of its kinds ([`kinds`]). Every
//! other crate that sends or reads one names this crate: `pack-calendar` is the publisher, and no other crate spells a
//! type of it. Postcard, the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use serde::{Deserialize, Serialize};

/// The names of the kinds `calendar` declares. A pack that hears or reads one names it here and spells it nowhere; a
/// name is no more than a name, so the pack that declares it need not be installed.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// An event: an Entity of Memory's with a text document (the summary, then the description).
    pub const EVENT: Name = Name::new("calendar.event");
    /// Where the event came from: `dreamer`, `native` or `imported`. Written in the commit that makes the event.
    pub const ORIGIN: Name = Name::new("calendar.origin");
    pub const TIME_KIND: Name = Name::new("calendar.time_kind");
    pub const WALL_TIME: Name = Name::new("calendar.wall_time");
    pub const TZ: Name = Name::new("calendar.tz");
    pub const RRULE: Name = Name::new("calendar.rrule");
    pub const SERIES_MASTER: Name = Name::new("calendar.series_master");
    pub const SERIES_EXCEPTION: Name = Name::new("calendar.series_exception");
    pub const SUCCESSOR: Name = Name::new("calendar.successor");
    pub const ATTENDEE: Name = Name::new("calendar.attendee");
    pub const MEETING_LINK: Name = Name::new("calendar.meeting_link");
    /// Confirmed or cancelled, with its basis: said by the organiser, absent from a whole view, or changed here.
    pub const STATUS: Name = Name::new("calendar.status");
    /// How one system knows the event: system, UID, revision, content hash, direction, when seen, present or not.
    pub const PASSPORT: Name = Name::new("calendar.passport");
    /// The calendar text of one event as it came or as it was sent, byte for byte: a row keyed by the event's
    /// stored id, then `/text/`, then the system; it goes with the event's erase.
    pub const SOURCE_TEXT: Name = Name::new("calendar.source_text");
    /// One calendar at one service: the connector pack that speaks to it, its mode, its cursor.
    pub const ACCOUNT: Name = Name::new("calendar.account");
    /// One push of one event to one account's calendar: ids, a state and moments, no word of the event. Keyed by
    /// the event's stored id, then the account's; written from the event, so it goes with the event's erase.
    pub const PUSH_STATE: Name = Name::new("calendar.push_state");
    /// One invitation of one event through one mail account: mail's outgoing message, the SEQUENCE and the content
    /// hash of the text, the version of the event it was written from, a moment. No word of the event. Keyed by
    /// the event's stored id, then the mail account's; written from the event, so it goes with the event's erase.
    pub const INVITE_STATE: Name = Name::new("calendar.invite_state");
}

/// A civil date and time as it was said: no zone, no offset, no instant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WallClock {
    pub y: i32,
    pub mo: u8,
    pub d: u8,
    pub h: u8,
    pub mi: u8,
    pub s: u8,
}

/// One instant of an answer: UNIX seconds, and the same instant on the wall of the zone the caller named, with
/// that zone's offset from UTC at the instant, in minutes east. A caller needs no zone data of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstantSeen {
    pub utc: u64,
    pub wall: WallClock,
    pub offset_minutes: i16,
}

/// Where an event came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OriginSaid {
    /// Found in talk: the put names its evidence.
    Dreamer,
    /// Made by hand, here.
    Native,
    /// Read from a calendar service or a calendar file.
    Imported,
}

/// How the time of an event was said.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimeKindSaid {
    /// A UTC instant.
    Absolute,
    /// A wall time in a named zone.
    Zoned,
    /// A wall time in no zone: the reader's.
    Floating,
    /// Whole days.
    AllDay,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttendeeSaid {
    /// The address as it was said (`mailto:` or bare).
    pub who: String,
    pub role: String,
    pub partstat: String,
}

/// One occurrence of a series that an event replaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExceptionOf {
    pub master: Id,
    pub original_start_utc: u64,
}

/// `calendar.event.put`: an event at the call's place. The same UID at the same place is the same event, written
/// again as its next revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventPut {
    /// The UID. `None`: one is made from the act.
    pub uid: Option<String>,
    /// Required: a put with `None` is refused (`calendar.origin_required`).
    pub origin: Option<OriginSaid>,
    pub summary: String,
    pub description: String,
    pub time_kind: TimeKindSaid,
    /// True: the event does not block time (iCalendar `TRANSP:TRANSPARENT`).
    pub free: bool,
    pub start: WallClock,
    pub end: Option<WallClock>,
    /// The IANA zone, for a zoned time and for a series.
    pub zone: Option<String>,
    /// The recurrence rule, word for word (`FREQ=WEEKLY;BYDAY=MO`).
    pub rrule: Option<String>,
    pub exception_of: Option<ExceptionOf>,
    pub attendees: Vec<AttendeeSaid>,
    pub meeting_link: Option<String>,
    /// For `Dreamer`: the records the event was found in.
    pub evidence: Vec<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventPutOutput {
    pub event: Id,
    pub revision: u32,
    pub created: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventRef {
    pub event: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StatusSaid {
    Confirmed,
    Cancelled,
}

/// Why an event has its status.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StatusBasis {
    /// Said by the organiser (a cancel in the calendar text).
    ImportedCancel,
    /// Absent from a whole view of its calendar.
    ImportedAbsence,
    /// Changed here, by a person.
    Owner,
    /// Changed here, by a booking.
    Booking,
}

/// One passport as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassportSeen {
    pub system: String,
    pub uid: String,
    pub revision: u32,
    pub content_hash: [u8; 32],
    /// True: this vault sent the revision; false: it was read from the system.
    pub outbound: bool,
    pub seen_at: u64,
    pub present: bool,
    /// False: the passport waits for approval and is ground for no effect.
    pub admitted: bool,
}

/// `calendar.read`: one event as it stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventSeen {
    pub event: Id,
    /// The version of the event's row: an invitation names it.
    pub version: Id,
    pub uid: String,
    pub revision: u32,
    pub origin: OriginSaid,
    pub summary: String,
    pub description: String,
    pub time_kind: TimeKindSaid,
    pub free: bool,
    /// The wall time as it was said. A time said as a UTC instant is given on the UTC wall.
    pub start: WallClock,
    /// The wall end as it was said; an imported time in a zone says none (its end is in `span_utc`).
    pub end: Option<WallClock>,
    /// The first and the last second of the event on the UTC clock; `None` for civil time (floating, all-day),
    /// which names no instant. For a series: of its first occurrence.
    pub span_utc: Option<(u64, u64)>,
    pub zone: Option<String>,
    pub rrule: Option<String>,
    pub exception_of: Option<ExceptionOf>,
    pub attendees: Vec<AttendeeSaid>,
    pub meeting_link: Option<String>,
    pub status: StatusSaid,
    pub status_basis: Option<StatusBasis>,
    /// True: at least one fact of the event waits for approval and is not built on. While an event or an attendee
    /// is proposed a reader builds NOTHING on it: no timer, no stored word, no message.
    pub proposed: bool,
    pub passports: Vec<PassportSeen>,
    // What follows was added at the END of the form after it was first published: a reader that holds the first
    // form reads its prefix, and no element of a list changed.
    /// One for each of `attendees`, in their order: true when the attendee is OUTSIDE the vault. An attendee is the
    /// vault's own when `who` is the hex id of an Owner, or when its address (`mailto:` or bare) is the own address
    /// of an attached account at the call's place (old `calendar/prep/home_node.rs`: an owner's entity, or an
    /// address the vault holds as its own). Everyone else is outside, also when nothing is known.
    pub attendee_outside: Vec<bool>,
    /// The moment the status in `status` was said, in UNIX seconds (the status claim's own moment); `None` when no
    /// status was ever said of the event.
    pub status_said_at: Option<u64>,
}

/// `calendar.occurrences`: what lies in a window, at the call's place. The window is in UNIX seconds, both ends
/// inside it. The answer is in the zone the caller names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OccurrencesQuery {
    /// One event; `None`: every event the caller is shown at the place.
    pub event: Option<Id>,
    pub from_utc: u64,
    pub to_utc: u64,
    /// The IANA zone of the answer's wall times, and of a floating event.
    pub zone: String,
    /// `Occurrences::next` of the page before; `None`: the first page.
    pub cursor: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OccurrenceSeen {
    pub event: Id,
    pub start: InstantSeen,
    /// The last second of the occurrence.
    pub end: InstantSeen,
    pub all_day: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Occurrences {
    pub zone: String,
    /// In order of start, then of event.
    pub items: Vec<OccurrenceSeen>,
    /// `Some`: the window is not walked to its end; ask again with it.
    pub next: Option<Vec<u8>>,
    /// AT THE END (added after the form was published): the civil time of each of `items` that is in civil time, as
    /// it was said. For such an occurrence the instants of its item are only the span it can cover.
    pub civil: Vec<CivilSeen>,
}

/// The civil time of one occurrence of `Occurrences::items` (the old read's rule: days or wall times, no instant).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CivilSeen {
    /// Which of `items` it tells: its place in that list.
    pub item: u32,
    /// `all_day` (days) or `floating` (wall times in any zone).
    pub time_kind: String,
    /// The first day (`2026-11-06`), or the wall time it starts (`2026-11-06T09:00:00`).
    pub start: String,
    /// The day, or the wall time, it ends before; the start itself for a floating occurrence that names no end.
    pub end: String,
}

/// `calendar.busy`: the merged busy spans in a window, at the call's place. No id and no title.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusyQuery {
    pub from_utc: u64,
    pub to_utc: u64,
    pub zone: String,
    /// Only events these accounts hold a passport of; empty: every event at the place.
    pub accounts: Vec<Id>,
    pub cursor: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusySpan {
    pub start: InstantSeen,
    /// The last busy second of the span.
    pub end: InstantSeen,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Busy {
    pub zone: String,
    /// Merged, in order; no two touch or overlap.
    pub spans: Vec<BusySpan>,
    pub next: Option<Vec<u8>>,
}

/// `calendar.invite.send`: one revision of one event to the recipients the frame names (`ActInput::recipients`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteArgs {
    pub event: Id,
    /// The version of the event's row that is approved (`EventSeen::version`).
    pub version: Id,
    /// The mail account the invitation leaves from.
    pub mail_account: Id,
    /// True: the invitation takes the event back (iTIP `CANCEL`).
    pub cancel: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteOutput {
    pub event: Id,
    /// The SEQUENCE of the text that was rendered.
    pub sequence: u32,
    /// Mail's outgoing message.
    pub outgoing: Id,
}
