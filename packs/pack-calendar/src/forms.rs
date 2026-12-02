//! Every form of the pack: the inputs and outputs of its verbs, the requests and answers of the port
//! `calendar.wire`, and the rows of its own tables. All are postcard, fields in the order written here.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration carries them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("calendar.form.nothing");
    pub const EVENT_REF: Name = Name::new("calendar.form.event_ref");
    pub const EVENT_SEEN: Name = Name::new("calendar.form.event_seen");
    pub const PASSPORTS_SEEN: Name = Name::new("calendar.form.passports_seen");
    pub const EVENT_PUT: Name = Name::new("calendar.form.event_put");
    pub const EVENT_PUT_OUTPUT: Name = Name::new("calendar.form.event_put_output");
    pub const OCCURRENCES_QUERY: Name = Name::new("calendar.form.occurrences_query");
    pub const OCCURRENCES: Name = Name::new("calendar.form.occurrences");
    pub const TITLES: Name = Name::new("calendar.form.titles");
    pub const BUSY_QUERY: Name = Name::new("calendar.form.busy_query");
    pub const BUSY: Name = Name::new("calendar.form.busy");
    pub const IMPORT_ARGS: Name = Name::new("calendar.form.import_args");
    pub const IMPORT_OUTPUT: Name = Name::new("calendar.form.import_output");
    pub const SETTLE_ARGS: Name = Name::new("calendar.form.settle_args");
    pub const SETTLE_OUTPUT: Name = Name::new("calendar.form.settle_output");
    pub const REVIEW_REF: Name = Name::new("calendar.form.review_ref");
    pub const REVIEW_LIST: Name = Name::new("calendar.form.review_list");
    pub const ACCOUNT_ARGS: Name = Name::new("calendar.form.account_args");
    pub const ACCOUNT_REF: Name = Name::new("calendar.form.account_ref");
    pub const ACCOUNT_SEEN: Name = Name::new("calendar.form.account_seen");
    pub const PULL_OUTPUT: Name = Name::new("calendar.form.pull_output");
    pub const PUSH_ARGS: Name = Name::new("calendar.form.push_args");
    pub const PUSH_OUTPUT: Name = Name::new("calendar.form.push_output");
    pub const PUSH_REF: Name = Name::new("calendar.form.push_ref");
    /// The core's frame of one try of the pack's work (`core_pack_api::WorkTry`).
    pub const WORK_TRY: Name = Name::new("calendar.form.work_try");
    pub const INVITE_ARGS: Name = Name::new("calendar.form.invite_args");
    pub const INVITE_OUTPUT: Name = Name::new("calendar.form.invite_output");
    pub const WIRE_DISCOVER: Name = Name::new("calendar.form.wire_discover");
    pub const WIRE_CALENDARS: Name = Name::new("calendar.form.wire_calendars");
    pub const WIRE_LIST: Name = Name::new("calendar.form.wire_list");
    pub const WIRE_LISTING: Name = Name::new("calendar.form.wire_listing");
    pub const WIRE_FETCH: Name = Name::new("calendar.form.wire_fetch");
    pub const WIRE_FETCHED: Name = Name::new("calendar.form.wire_fetched");
    pub const WIRE_PUT: Name = Name::new("calendar.form.wire_put");
    pub const WIRE_PUT_ANSWER: Name = Name::new("calendar.form.wire_put_answer");
    pub const WIRE_REMOVE: Name = Name::new("calendar.form.wire_remove");
    pub const WIRE_REMOVED: Name = Name::new("calendar.form.wire_removed");
    pub const WIRE_LOOK_UP: Name = Name::new("calendar.form.wire_look_up");
    pub const WIRE_LOOKED_UP: Name = Name::new("calendar.form.wire_looked_up");
}

// ---------------------------------------------------------------------------------------------
// Shared values
// ---------------------------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------------------------
// The event
// ---------------------------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------------------------
// The reads over a window
// ---------------------------------------------------------------------------------------------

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

/// `calendar.passport.read`: input `EventRef`; the passports that stand on one event, admitted or waiting.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassportsSeen {
    pub event: Id,
    /// The event's revision at the read.
    pub revision: u32,
    pub passports: Vec<PassportSeen>,
}

/// One occurrence as `calendar.titles` tells it: what `OccurrenceSeen` says, and its event's title.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleSeen {
    pub event: Id,
    pub start: InstantSeen,
    /// The last second of the occurrence.
    pub end: InstantSeen,
    pub all_day: bool,
    pub title: String,
}

/// `calendar.titles`: input `OccurrencesQuery`; the occurrences of a window with their titles and times. No
/// description, no attendee and no link of any event.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Titles {
    pub zone: String,
    /// In order of start, then of event.
    pub items: Vec<TitleSeen>,
    /// `Some`: the window is not walked to its end; ask again with it.
    pub next: Option<Vec<u8>>,
    /// The civil time of each of `items` that is in civil time, as in `Occurrences::civil`.
    pub civil: Vec<CivilSeen>,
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

// ---------------------------------------------------------------------------------------------
// The import, the review, the accounts, the pull
// ---------------------------------------------------------------------------------------------

/// `calendar.import`: calendar text for the call's place, read under one system's name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportArgs {
    /// The file's name, of the caller's choosing. A file is a source of its own: its passports stand under
    /// `file:<name>` (a name that already begins with `file:` is kept), never under an attached account's system.
    pub system: String,
    pub text: Vec<u8>,
    /// Always false: a file is never the whole view of a calendar, and `true` is refused. What a calendar no longer
    /// carries is said only by the pull of its attached account.
    pub whole_view: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ImportOutput {
    pub landed: u32,
    pub proposed: u32,
    pub updated: u32,
    pub unchanged: u32,
    pub cancelled: u32,
    pub restored: u32,
    pub refused: u32,
}

/// The answer of `calendar.import`: the counts as they were first published, then what was added since (a reader
/// that holds the first form reads its prefix).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ImportAnswer {
    pub counts: ImportOutput,
    /// Events of the text that were not imported because they were erased here: an erased event stays erased,
    /// and the rest of the text is imported.
    pub erased_here: u32,
}

/// `calendar.review.settle`: one answer for every proposed fact of one system's events at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettleArgs {
    /// The source as its passports name it (an account's system, or `file:<name>`).
    pub system: String,
    pub accept: bool,
    /// The version of the list that was reviewed, as `calendar.review.list` gave it: a list that changed since is
    /// refused with `calendar.review_changed`.
    pub reviewed: Id,
}

/// `calendar.review.list`: the source whose waiting list is asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewRef {
    pub system: String,
}

/// What waits for the review of one source at the call's place: ids and a count, no content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewList {
    /// What a settle names as `reviewed`.
    pub version: Id,
    /// The events with a waiting revision of this source; each is read with `calendar.read`.
    pub events: Vec<Id>,
    pub claims: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SettleOutput {
    pub events: u32,
    pub claims: u32,
}

/// `calendar.account.attach`: one calendar at one service, at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountArgs {
    /// The connector pack that fills `calendar.wire` for this account.
    pub connector: Name,
    /// The system its events are imported under.
    pub system: String,
    /// The calendar at the service, as the connector's `discover` names it.
    pub calendar: String,
    pub read_only: bool,
    /// The address this calendar's person is invited by (`mailto:` or bare), when it is known: an attendee with it
    /// is the vault's own. Added at the end of the form.
    pub own_address: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRef {
    pub account: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSeen {
    pub account: Id,
    pub attached: bool,
    pub paused: bool,
}

/// What one pull of one account did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PullOutput {
    pub listed: u32,
    pub fetched: u32,
    pub import: ImportOutput,
    pub paused: bool,
    /// Listed events that were not imported because they were erased here (added at the end of the form).
    pub erased_here: u32,
}

/// `calendar.push` and `calendar.push.settle`: one event and the account whose calendar it is written to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushArgs {
    pub event: Id,
    pub account: Id,
    /// The version of the event's row that is approved (`EventSeen::version`): a push of an event that changed
    /// since sends nothing.
    pub version: Id,
    /// The SEQUENCE of the text the caller saw at the destination (the revision of the passport of the account's
    /// system, `calendar.passport.read`, or of the push before): `None` when the caller saw none there. A push
    /// over another revision sends nothing.
    pub destination_revision: Option<u32>,
}

/// `calendar.push.settle` by hand: the push of one event to one account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushRef {
    pub event: Id,
    pub account: Id,
}

/// Where one push stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PushState {
    /// The connector was asked to write the text; what the service holds is not known yet.
    Asked,
    /// A look-up found the pushed text at the service: the passport is stated.
    Settled,
    /// A look-up found nothing under the UID: the write did not land, or the event was removed there since.
    NotThere,
    /// A look-up found another text under the UID: the write did not land, or it was written over since.
    Differs,
    /// The event or the account changed after the push was approved and before its text was handed to the
    /// connector: nothing was handed over.
    Withdrawn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushOutput {
    pub event: Id,
    pub account: Id,
    /// The SEQUENCE of the text that was pushed.
    pub sequence: u32,
    pub state: PushState,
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

// ---------------------------------------------------------------------------------------------
// The port `calendar.wire`: the requests and the answers of its six members
// ---------------------------------------------------------------------------------------------

/// How a member of the port ended at the service.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WireEnd {
    Done,
    /// The service refused the kept login (CalDAV and the provider wires: a 401 or a 403).
    LoginRefused,
    /// The resource is not there (a 404, a 410).
    NotThere,
    /// The condition "unchanged since I read it" did not hold (a 412).
    Changed,
    /// The service answered an error of its own or too many requests: ask again later.
    Later,
}

/// `calendar.wire.discover`: which calendars the account's login reaches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireDiscover {
    pub account: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireCalendar {
    /// The calendar at the service: a collection's path or the provider's calendar id.
    pub calendar: String,
    pub read_only: bool,
    /// The calendar's own zone, when the service names one.
    pub zone: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireCalendars {
    pub end: WireEnd,
    pub calendars: Vec<WireCalendar>,
}

/// `calendar.wire.list`: the resources of one calendar from a cursor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireList {
    pub account: Id,
    pub calendar: String,
    /// `WireListing::cursor` of the listing before (a sync token); `None`: a whole view.
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireListed {
    /// One resource for each UID: its path or id at the service.
    pub resource: String,
    /// The service's revision of the resource (an ETag).
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireListing {
    pub end: WireEnd,
    /// True: `resources` is every resource of the calendar, so one that is absent is gone at the service.
    pub whole_view: bool,
    pub resources: Vec<WireListed>,
    /// Resources the service says are gone since the cursor.
    pub gone: Vec<String>,
    pub cursor: Option<String>,
}

/// `calendar.wire.fetch`: the calendar text of named resources.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireFetch {
    pub account: Id,
    pub calendar: String,
    pub resources: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireResource {
    pub resource: String,
    pub revision: String,
    /// The calendar text, byte for byte: one VCALENDAR with the VEVENTs of one UID.
    pub text: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireFetched {
    pub end: WireEnd,
    pub resources: Vec<WireResource>,
}

/// `calendar.wire.put`: the calendar text of one UID, with a condition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WirePut {
    pub account: Id,
    pub calendar: String,
    pub uid: String,
    /// The resource as a listing named it; `None`: the UID has none yet, and the put makes it only if none is there.
    pub resource: Option<String>,
    /// The revision the text was read at: the put lands only if the resource is unchanged since.
    pub unchanged_since: Option<String>,
    pub text: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WirePutAnswer {
    pub end: WireEnd,
    pub resource: Option<String>,
    /// The service's revision after the put. `None` with `Done`: the service named none; look it up.
    pub revision: Option<String>,
}

/// `calendar.wire.remove`: one resource, with a condition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireRemove {
    pub account: Id,
    pub calendar: String,
    pub resource: String,
    pub unchanged_since: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireRemoved {
    pub end: WireEnd,
}

/// `calendar.wire.look_up`: what the service holds under one UID, asked after a put whose outcome is unknown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireLookUp {
    pub account: Id,
    pub calendar: String,
    pub uid: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireLookedUp {
    /// `Done`: `found` says what is there (`None`: the service holds nothing under the UID). Any other end: the
    /// service could not tell.
    pub end: WireEnd,
    pub found: Option<WireResource>,
}

// ---------------------------------------------------------------------------------------------
// Rows of the pack's own tables. None holds a word of an event.
// ---------------------------------------------------------------------------------------------

/// `calendar.account`: keyed by the account's id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRow {
    pub connector: Name,
    pub system: String,
    pub calendar: String,
    pub read_only: bool,
    pub attached: bool,
    pub paused: bool,
    /// The word the last pull ended in, when it was refused.
    pub paused_by: Option<Name>,
    /// The connector's cursor after the last listing.
    pub cursor: Option<String>,
    /// A mark of the address this calendar's person is invited by: a fingerprint (purpose `calendar.own_address`)
    /// of the bare address in lower case. Never the address: no erase reaches this row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_address: Option<Id>,
}

/// `calendar.push_state`: keyed by the event's stored id, then the account's. Written from the event (its readers
/// are the event's, and the event's erase takes it). The SEQUENCE and the content hash are those of the text that
/// was pushed, as the pack's own parser reads it: a text that comes back with both is the echo of this push.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushRow {
    pub event: Id,
    pub account: Id,
    pub sequence: u32,
    pub content_hash: [u8; 32],
    pub state: PushState,
    /// The moment of the act that committed the push, and of the look-up that settled it (milliseconds).
    pub asked_at: u64,
    pub settled_at: Option<u64>,
    /// The version of the event's row the push was approved for: the text is handed over only while the row
    /// stands at it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_version: Option<Id>,
    /// The condition of the write, as the push's own look-up found it: the resource that holds the UID at the
    /// service and the revision it was read at. None: the service held none, and the write says "only if none".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<(String, String)>,
    /// The one piece of work that hands this push's text to the connector: made from the push's key and the act
    /// that committed it, so one approved act is one write.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<Id>,
    /// The moment a try of that work asked the connector (milliseconds). None: nothing was handed over yet, and
    /// the look-up waits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handed_at: Option<u64>,
    /// The SEQUENCE and the content hash of each earlier write of this push's row that was handed over and did
    /// not settle: evidence that a late copy of one of them is the pack's own text (the old pull request 10364).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub earlier: Vec<(u32, [u8; 32])>,
    /// True when the text of this push says the event is cancelled: a service that keeps a cancelled event as a
    /// deleted one reports that write back as a tombstone, which is then the pack's own word and no delete of
    /// the host's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub says_cancelled: bool,
}

/// `calendar.invite_state`: keyed by the event's stored id, then the mail account's. Written from the event. It
/// says what was last handed to mail for this event through this account; the event's row with another version
/// than `event_version` has changed since, and the invitation is out of date against it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteRow {
    pub event: Id,
    pub mail_account: Id,
    /// Mail's outgoing message that carries the invitation.
    pub outgoing: Id,
    pub sequence: u32,
    pub content_hash: [u8; 32],
    pub cancel: bool,
    /// The version of the event's row the text was written from.
    pub event_version: Id,
    /// The moment mail was asked to send (milliseconds).
    pub asked_at: u64,
    /// The exact envelope this invitation was handed to mail for: a fingerprint of every recipient's role and
    /// address, normalized, in one order. Another envelope is another invitation, never a replay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envelope: Option<Id>,
    /// A mark of each address an invitation (a REQUEST) of this event was handed to mail for through this
    /// account: a cancel goes to these and to no other. Marks, no address.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub invited: Vec<Id>,
    /// A mark of each address the REQUEST that `outgoing` carries was handed to mail for while mail's send of it
    /// was HELD: not invited yet. The next invitation reads mail's own state of that outgoing and moves these to
    /// `invited` only where mail admitted the send; one that was declined, dropped or set aside marks nobody.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub handed: Vec<Id>,
}

/// Mail's verbs and forms that an invitation uses, as the pack `mail` publishes them (`// NAMES[mail]`): this
/// crate cannot name mail's. Each form here is compared byte for byte with mail's own in the pack's tests.
pub mod mail {
    use core_pack_api::Recipient;
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::store::RowKey;
    use serde::{Deserialize, Serialize};

    pub const ACCOUNT_LIST: Name = Name::new("mail.account.list");
    pub const DRAFT_PUT: Name = Name::new("mail.draft.put");
    pub const DRAFT_PUT_PARTS: Name = Name::new("mail.draft.put_parts");
    pub const DRAFT_READ: Name = Name::new("mail.draft.read");
    pub const MESSAGE_SEND: Name = Name::new("mail.message.send");
    /// Sets a draft that has not left aside: mail's send then refuses it, also one that was held before.
    pub const DRAFT_DISCARD: Name = Name::new("mail.draft.discard");

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct AccountSeen {
        pub account: Id,
        pub address: String,
        pub service: Name,
        pub connected: bool,
        pub refused_with: Option<Name>,
        pub landed: u64,
        pub copy_minutes_left: Option<u64>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct DraftArgs {
        pub outgoing: Option<Id>,
        pub account: Id,
        pub recipients: Vec<Recipient>,
        pub subject: String,
        pub text: String,
        pub answers: Option<Id>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct DraftOutput {
        pub outgoing: Id,
        pub revision: u32,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum CalendarMethod {
        Request,
        Cancel,
        Reply,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct CalendarPart {
        pub method: CalendarMethod,
        pub text: Vec<u8>,
        /// The rows the text was made from: the erase of one takes the part, and a send approved with it does not leave.
        pub written_from: Vec<RowKey>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct AttachedFile {
        pub name: String,
        pub media_type: String,
        pub bytes: Vec<u8>,
        pub written_from: Vec<RowKey>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct DraftParts {
        pub outgoing: Id,
        pub revision: u32,
        pub calendar: Option<CalendarPart>,
        pub attachments: Vec<AttachedFile>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct OutgoingRef {
        pub outgoing: Id,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum OutgoingState {
        Drafted,
        Sending,
        Sent,
        Failed,
        NotConfirmed,
        Discarded,
    }

    /// The first fields of mail's `DraftView`, in its order: what a send names. The view's later fields (the
    /// recipients, the words) are not read here.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct DraftViewHead {
        pub outgoing: Id,
        pub version: Id,
        pub revision: u32,
        pub draft: Id,
        pub draft_version: Id,
        pub state: OutgoingState,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct SendArgs {
        pub outgoing: Id,
        pub version: Id,
        pub draft_version: Id,
    }
}

/// `calendar.source_text`: keyed by the event's stored id, then `/text/`, then a fingerprint of the system: the calendar
/// text of the ADMITTED revision from that system. The same key with `/waiting` after it: the revision of that system
/// that waits for the review, apart from the admitted one until the decision. Both are written FROM the event (their
/// readers are the event's) and go with the event's erase, their large bytes with them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceTextRow {
    pub system: String,
    /// The event's span on the UTC clock as the whole text gave it (`0, 0`: civil time).
    pub start_utc: u64,
    pub end_utc: u64,
    /// The words the parser decoded from this revision's text: what an approval writes to the event.
    pub summary: String,
    pub description: String,
    /// The event's own lines of the calendar text, byte for byte as they came: the large bytes this row uses, and
    /// their length. None on the row of an absence, which has no text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<(core_pack_api::rows::store::BlobHash, u64)>,
    /// On the row of a revision that waits: the claims that revision stated. The review answers for exactly
    /// these, and a newer revision of the same system replaces exactly these.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub claims: Vec<core_pack_api::rows::memory::ClaimId>,
    /// On a text that came by a pull, and on the text a push's look-up found: the resource it came as at its service
    /// and the service's revision of that resource (an ETag), as the fetch or the look-up named them. A later
    /// listing that names the resource at the same revision is not fetched again; a listing that says the resource
    /// is gone ends the event by absence. None for a file, an absence and a row written before these were kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_as: Option<(String, String)>,
}

