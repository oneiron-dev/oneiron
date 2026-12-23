//! Every form the pack reads or writes. Two groups:
//! - those other packs publish, each written once in its publisher's crate, their path in this pack being this module:
//!   of the port `channels.platform` it fills (`forms-channels`), of the verbs of the box it calls (`forms-browser`)
//!   and of the read that says who speaks (`forms-channel-identity`);
//! - its own: the seat a LinkedIn address is signed in at, and the journal of one send.
//!
//! Every form is postcard, fields in the order written; an enum by the index of its variant.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
pub use forms_browser::{
    Act, ActArgs, ObserveArgs, Observed, ObservedRow, Picture, PressArgs, PressStep, RowQuote,
    ScrollDirection, SeatHolder, SeatRef, SeatSeen, StepSeen, StepStarted, Steps,
};
pub use forms_channel_identity::{
    AddressSeen, AddressShape, Face, ReadAnswer, ReadArgs, Standing, StateSeen,
};
pub use forms_channels::{
    AfterSend, DecodeRequest, Decoded, Described, EncodeRequest, Encoded, EventIn, EventSort,
    LookedUp, LookupRequest, PullRequest, Pulled, Repeat, WordCarried,
};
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
// The box (NAMES[browser-automation], its names file of Thu 03:31 and its later changes: the names alone)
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

// ---------------------------------------------------------------------------------------------
// Who speaks (NAMES[channel-identity], its names file: the verb's name alone)
// ---------------------------------------------------------------------------------------------

/// The verb of the channel-identity pack this pack calls: the addresses that speak for the person the act is for.
/// `ReadArgs::Address` is answered `ReadAnswer::Addresses` with one row or none; the act is refused at any other.
pub mod identity {
    use core_pack_api::base::register::Name;
    pub const READ_OWN: Name = Name::new("identity.read.own");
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
