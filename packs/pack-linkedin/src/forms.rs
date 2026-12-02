//! Every form the pack reads or writes. Three groups:
//! - the forms of the port `channels.platform` it fills, spelled again from the channels pack's published names
//!   (`// NAMES[channels]`; a test compares them byte for byte with that pack's own);
//! - the forms of the verbs of the box it calls, spelled again from the browser-automation pack's published names
//!   (`// NAMES[browser-automation]`; that pack has not landed: a later run compares them);
//! - its own: the seat a LinkedIn address is signed in at, and the journal of one send.
//!
//! Every form is postcard, fields in the order written; an enum by the index of its variant.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration lists them.
pub mod names {
    use core_pack_api::base::register::Name;
    // NAMES[channels]: the port's forms.
    pub const NOTHING: Name = Name::new("channels.form.nothing");
    pub const DESCRIBED: Name = Name::new("channels.form.described");
    pub const ENCODE_REQUEST: Name = Name::new("channels.form.encode_request");
    pub const ENCODED: Name = Name::new("channels.form.encoded");
    pub const DECODE_REQUEST: Name = Name::new("channels.form.decode_request");
    pub const DECODED: Name = Name::new("channels.form.decoded");
    pub const PULL_REQUEST: Name = Name::new("channels.form.pull_request");
    pub const PULLED: Name = Name::new("channels.form.pulled");
    pub const LOOKUP_REQUEST: Name = Name::new("channels.form.lookup_request");
    pub const LOOKED_UP: Name = Name::new("channels.form.looked_up");
    /// The pack's own: the input and the answer of `linkedin.seat.set`.
    pub const SEAT_ARGS: Name = Name::new("linkedin.form.seat_args");
    pub const SEAT_SET: Name = Name::new("linkedin.form.seat_set");
    pub const SEAT_UNSET_ARGS: Name = Name::new("linkedin.form.seat_unset_args");
    pub const SEAT_UNSET: Name = Name::new("linkedin.form.seat_unset");
}

// ---------------------------------------------------------------------------------------------
// The port `channels.platform` (NAMES[channels], the names file of the channels pack, fifth mend run)
// ---------------------------------------------------------------------------------------------

/// The answer of `describe`: what the platform carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Described {
    pub platform: Name,
    pub pushes: bool,
    pub words: Vec<WordCarried>,
}

/// One word the platform carries, with what it carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordCarried {
    pub word: String,
    pub platform_call: String,
    pub interrupts: bool,
    pub after: AfterSend,
    pub repeat: Repeat,
    pub carries_text: bool,
    pub about_a_message: bool,
    pub creates_a_message: bool,
    pub terms: Option<String>,
    pub metered: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AfterSend {
    FireAndForget,
    Editable,
    Retractable,
    Replaceable,
    ReactionTarget,
    Ephemeral,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeat {
    IdempotentNative,
    IdempotentEmulated,
    ReplaceIdempotent,
    NonIdempotentInterrupt,
}

/// The request of `encode`: one word of one send.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncodeRequest {
    pub word: String,
    /// The act id of `channels.send`: one send under it.
    pub key: Id,
    pub identity: Id,
    pub from: String,
    /// The platform's own id of the conversation (for `connect`: the profile's own key).
    pub thread: String,
    pub text: String,
    pub about: Option<String>,
    pub mark: Option<String>,
    pub take_back: bool,
    /// The turn's row and its version as the send read it.
    pub source: RowKey,
    pub source_revision: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Encoded {
    Delivered { service_id: String },
    Leaving,
    Unknown,
    Failed { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecodeRequest {
    pub identity: Id,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decoded {
    pub events: Vec<EventIn>,
}

/// One event that came in, keyed by the platform's own ids.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventIn {
    pub id: String,
    pub thread: String,
    pub from: String,
    pub sort: EventSort,
    pub text: String,
    pub about: Option<String>,
    pub mark: Option<String>,
    pub taken_back: bool,
    pub at: Moment,
    pub reaction_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventSort {
    Message,
    Reaction,
    CardDone,
    Dwell,
    Tap,
    OptOut,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    pub identity: Id,
    pub from: String,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pulled {
    pub bytes: Vec<u8>,
    pub cursor: Option<String>,
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookupRequest {
    pub identity: Id,
    pub key: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LookedUp {
    Taken { service_id: String },
    Refused { reason: String },
    NotThere,
    CannotTell,
    StillLeaving,
    WaitsForAPerson,
}

// ---------------------------------------------------------------------------------------------
// The box (NAMES[browser-automation], its names file of Thu 03:31 and its later changes)
// ---------------------------------------------------------------------------------------------

/// The names of the browser-automation pack this pack calls.
pub mod browser {
    use core_pack_api::base::register::Name;
    pub const SEAT_READ: Name = Name::new("browser.seat.read");
    pub const OBSERVE: Name = Name::new("browser.observe");
    pub const ACT: Name = Name::new("browser.act");
    pub const PRESS_SEND: Name = Name::new("browser.press.send");
    /// The words of its answers this pack reads.
    pub const HELD_BY_PERSON: &str = "browser.held_by_person";
    pub const ENDED: &str = "browser.ended";
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatRef {
    pub seat: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatSeen {
    pub seat: Id,
    pub state: Name,
    pub holder: SeatHolder,
    pub engine: Name,
    pub steps: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeatHolder {
    Agent,
    Awaited,
    Person(Id),
    Nobody,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObserveArgs {
    pub seat: Id,
    pub full: bool,
    pub cursor: Option<String>,
}

/// The look at a seat's page: its rows as the accessibility tree gives them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observed {
    pub address: String,
    pub title: String,
    pub origin: Option<String>,
    pub rows: Vec<ObservedRow>,
    pub next: Option<String>,
    pub masked_here: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedRow {
    /// The handle a click names.
    pub target: String,
    pub locator: String,
    pub role: String,
    pub name: String,
    pub value: Option<String>,
    pub states: Vec<String>,
    pub depth: u16,
    pub href: Option<String>,
    pub secret: Option<Name>,
    /// The verb a click of this row goes under; `None` is `browser.act`.
    pub press: Option<Name>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActArgs {
    pub seat: Id,
    pub act: Act,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Act {
    Open { address: String },
    Click { target: String },
    Type { target: String, text: String, clear: bool },
    Select { target: String, option: String },
    Scroll { direction: ScrollDirection, amount: u32, target: Option<String> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScrollDirection {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PressArgs {
    pub seat: Id,
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepStarted {
    pub step: Id,
    pub seat: Id,
    pub sequence: u64,
    pub state: Name,
}

// ---------------------------------------------------------------------------------------------
// The pack's own
// ---------------------------------------------------------------------------------------------

/// The input of `linkedin.seat.set`: the box seat a LinkedIn address of the caller's is signed in at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatArgs {
    /// The channel identity of the address (`identity.read.own`, `AddressSeen::identity`).
    pub identity: Id,
    /// The seat of the box (`browser.open`, `SeatSeen::seat`).
    pub seat: Id,
}

/// The answer of `linkedin.seat.set`: ids only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatSet {
    pub identity: Id,
    pub seat: Id,
}

/// The bytes of `Pulled`: the look at the seat's page and the seat's own profile key, for `decode`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PulledPage {
    pub own_member: String,
    pub observed: Observed,
}

/// The input of `linkedin.seat.unset`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatUnsetArgs {
    pub identity: Id,
}

/// The answer of `linkedin.seat.unset`: whether a row of the caller's stood and went.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatUnset {
    pub identity: Id,
    pub removed: bool,
}

/// The row of `linkedin.seat`: which seat an identity speaks through. Stored by name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatRow {
    pub seat: Id,
}

/// The row of `linkedin.send`: the journal of one send, written in the act that presses, before the press leaves.
/// It holds no word: fingerprints of the conversation, of the words and of the ids this seat's messages had before.
/// Stored by name; it names the turn as its source, so the turn's readers read it and the turn's erase takes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendRow {
    pub seat: Id,
    /// The fingerprint of the conversation's id at LinkedIn.
    pub thread: Id,
    /// The fingerprint of the words, whitespace folded.
    pub words: Id,
    /// The fingerprints of the ids of every message the conversation showed before the press.
    pub before: Vec<Id>,
    /// The step of the press, as the box answered it.
    pub press: Option<Id>,
    pub state: SendState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SendState {
    /// The press was asked of the box in the act that wrote the row.
    Pressed,
    /// Nothing was pressed: what the word asks for already stands (a request to connect to someone pending or
    /// connected).
    AlreadyStands,
}
