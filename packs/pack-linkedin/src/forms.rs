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
use core_pack_api::rows::store::{BlobHash, RowKey};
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
    /// The input and the answer of `linkedin.journal.put`, the pack's own inner write of a send's journal.
    pub const JOURNAL_PUT: Name = Name::new("linkedin.form.journal_put");
    pub const JOURNAL_KEPT: Name = Name::new("linkedin.form.journal_kept");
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
    /// A press is two calls (CHANGED 7a933a93): the step is prepared, then the prepared step is pressed.
    pub const PRESS_PREPARE: Name = Name::new("browser.press.prepare");
    /// The steps of a seat with their states: what proves a typed text applied.
    pub const STEP_LIST: Name = Name::new("browser.step.list");
    /// The words of its answers this pack reads.
    pub const HELD_BY_PERSON: &str = "browser.held_by_person";
    pub const ENDED: &str = "browser.ended";
    /// The refusal of a seat that has ended (its body's `browser.seat_ended`).
    pub const SEAT_ENDED: &str = "browser.seat_ended";
    /// The state of a step of `browser.act` the driver told made: the only state that proves a typed text applied.
    pub const ACTED: &str = "browser.acted";
    /// The state of a step prepared and not pressed (a press that was refused or ran out stays so).
    pub const PREPARED: &str = "browser.prepared";
    /// The state of a step the driver told not made: nothing went.
    pub const NOT_MADE: &str = "browser.not_made";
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
    /// CHANGED 100289f6: whether the guest of the seat is fresh (false for every seat today).
    pub guest_fresh: bool,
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
    /// CHANGED 1f2ae4db (BA-1): the id the page gives the item the row shows (a message's), and who it is from, as
    /// the driver read them; none where the page gives none; `[secret]` where the box masked it.
    pub item_id: Option<String>,
    pub item_from: Option<String>,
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

/// The input of a press verb (CHANGED 7a933a93): the step `browser.press.prepare` answered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PressStep {
    pub seat: Id,
    pub step: Id,
}

/// The answer of `browser.step.list`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Steps {
    pub steps: Vec<StepSeen>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepSeen {
    pub step: Id,
    pub sequence: u64,
    pub verb: Name,
    pub class: Option<Name>,
    pub origin: Option<String>,
    pub control: Option<String>,
    pub state: Name,
    pub picture: Option<Picture>,
    pub at: Moment,
    pub quote: Option<RowQuote>,
    pub picture_not_kept: Option<Name>,
    pub counterparty: Option<String>,
    pub flagged: Option<Name>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    pub hash: BlobHash,
    pub len: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowQuote {
    pub amount: u64,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepStarted {
    pub step: Id,
    pub seat: Id,
    pub sequence: u64,
    pub state: Name,
}

// ---------------------------------------------------------------------------------------------
// Who speaks (NAMES[channel-identity], its names file; that pack has landed: a test compares the bytes)
// ---------------------------------------------------------------------------------------------

/// The verb of the channel-identity pack this pack calls: the addresses that speak for the person the act is for.
pub mod identity {
    use core_pack_api::base::register::Name;
    pub const READ_OWN: Name = Name::new("identity.read.own");
}

/// The input of `identity.read.own`; this pack asks only `Address` (the first variant stands for its index).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadArgs {
    Addresses,
    Address { identity: Id },
}

/// The answer of `identity.read.own`; `Address` is answered `Addresses` with one row or none. The later variants
/// are not read here: an answer of another variant does not read, and the act is refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadAnswer {
    Addresses(Vec<AddressSeen>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddressSeen {
    pub identity: Id,
    pub platform: Name,
    pub address: String,
    pub shape: AddressShape,
    pub face: Face,
    pub speaks_for: Id,
    pub facet: Option<Id>,
    pub provider: Option<Name>,
    pub state: StateSeen,
    pub held_back_until: Option<Moment>,
    pub standing: Standing,
    pub start_mode: Option<Name>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AddressShape {
    OwnAddress,
    OwnHandle,
    SharedPresence,
    Delegated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Face {
    OwnerAccount,
    AgentNamedAddress,
    SideDomainAddress,
    HouseIdentity,
    CompanionIdentity,
    NamedGroupParticipant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StateSeen {
    Requested,
    Provisioned,
    Bound,
    Rotating,
    Released,
    HeldBack,
    Ended,
    Unresolved,
    NotMade,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Standing {
    New,
    Warming,
    Good,
    Constrained,
    Degraded,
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

/// The bytes of `Pulled`, for `decode`: the conversation and, of each message of ANOTHER member, its id, that
/// member's profile key and its words. Nothing else of the box's look is handed on (no row, no value, no address).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PulledPage {
    pub thread: String,
    pub messages: Vec<PulledMessage>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PulledMessage {
    pub id: String,
    pub from: String,
    pub text: String,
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

/// The row of `linkedin.seat`: which seat an identity speaks through for one member. Stored by name. A seat taken
/// back is not deleted (a plain delete does not travel to the vault's other machines): the row stays at its key,
/// UNBOUND since `unbound_at`, and a send or a pull for it is refused as for no seat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatRow {
    pub seat: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unbound_at: Option<Moment>,
}

/// The row of `linkedin.send`: the journal of one send. It is COMMITTED (by the pack's own inner write) before
/// anything reaches the page, and a press whose journal could not be written is never asked. It holds no word:
/// what was asked (the word, the identity, fingerprints of the destination and of the words, the ids the
/// conversation showed before) and how far it went. Stored by name; it names the turn as its source, so the turn's
/// readers read it and the turn's erase takes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendRow {
    /// The act of `linkedin.encode` that asked it: the same act run again (after a yes) goes on; any other act
    /// under the same key answers from the row and presses nothing.
    pub act: Id,
    /// What was asked: a message or a request to connect.
    pub word: SendWord,
    /// The channel identity the send speaks as.
    pub identity: Id,
    pub seat: Id,
    /// The fingerprint of the member's own profile key: the sender a read-back looks for.
    pub from: Id,
    /// The fingerprint of the destination: the conversation's id at LinkedIn, or the profile key for a connect.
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
pub enum SendWord {
    Message,
    Connect,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SendState {
    /// Asked: committed before anything reached the page. A row that stays so has an end nobody knows: it is "not
    /// confirmed" and is never sent again.
    Asked,
    /// Nothing was pressed, for the reason given (the text was not proved typed, the page changed).
    NotPressed { reason: String },
    /// The press was asked of the box.
    Pressed,
    /// Nothing was pressed: what the word asks for already stands (a request to connect to someone pending or
    /// connected).
    AlreadyStands,
    /// The press was asked, and the box tells nothing of its step on the run again (no answer at hand, or the step is
    /// unknown to it): the outcome is not known and nothing is pressed again; the look-up reads it back as a press
    /// (taken only on proof).
    NotKnown { reason: String },
}

/// The input of `linkedin.journal.put`: the journal row of one send, under the send's key, written from the turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalPut {
    pub key: Id,
    pub source: RowKey,
    pub row: SendRow,
}

/// The answer of `linkedin.journal.put`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalKept {
    pub key: Id,
}
