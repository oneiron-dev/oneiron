//! The forms of the port `channels.platform` (what a platform carries, a send it encodes, what it pulls, reads and
//! looks up) and of the row `channels.delivery`; and the names of the kinds of `channels` ([`kinds`]). Every other
//! crate that sends or reads one names this crate: `pack-channels` is the publisher, and no other crate spells a type
//! of it. Postcard, the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the kinds `channels` declares. A pack that hears or reads one names it here and spells it nowhere; a
/// name is no more than a name, so the pack that declares it need not be installed.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One event that came in: the platform, the platform's own id of it, the identity that received it, its sort
    /// and the turn it became. A record of Memory's.
    pub const EVENT: Name = Name::new("channels.event");
    /// One thread of an exchange with contacts outside, at a place: a record of Memory's with no words and no
    /// field. What it is bound to, and the contacts of that destination, is its [`BINDING`] row.
    pub const THREAD: Name = Name::new("channels.thread");
    /// What a thread is bound to: the platform and the platform's own id of the conversation. A row of the publisher's
    /// own table under the thread's stored id (`<id>/binding`): it changes in place and goes with the thread's erase.
    pub const BINDING: Name = Name::new("channels.binding");
    /// The table of [`BINDING`].
    pub const TABLE_BINDING: Name = BINDING;
    /// One send: its turn, its thread, its identity, its state and the service's id of the message. A row of the
    /// publisher's own table that names its turn as a source, so the turn's readers read it and the turn's erase
    /// takes it.
    pub const DELIVERY: Name = Name::new("channels.delivery");
    /// The table of [`DELIVERY`].
    pub const TABLE_DELIVERY: Name = DELIVERY;
}

/// What a sent thing can become later at the platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AfterSend {
    FireAndForget,
    Editable,
    Retractable,
    Replaceable,
    ReactionTarget,
    Ephemeral,
}

/// How a word may be handed to the platform again under the same key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeat {
    /// The platform itself knows the key: a second request does no more.
    IdempotentNative,
    /// The platform pack keeps the key and asks before it sends again.
    IdempotentEmulated,
    /// A second request replaces the first (an edit, a replaced card).
    ReplaceIdempotent,
    /// A second request interrupts the person again: never sent twice without a look-up.
    NonIdempotentInterrupt,
}

/// One word of the vocabulary as one platform carries it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordCarried {
    /// The word: `send`, `reply`, `react`, `edit`, `retract`, or one of the platform's own.
    pub word: String,
    /// The platform's own call the word maps to, for a reader (`sendMessage`).
    pub platform_call: String,
    /// It interrupts the person at the far side (a message does; a reaction does not).
    pub interrupts: bool,
    pub after: AfterSend,
    pub repeat: Repeat,
    /// The word goes out with the words of its turn. False: it is handed no text (a reaction, a retraction, a
    /// delete): `EncodeRequest::text` is empty for it.
    pub carries_text: bool,
    /// The word is about an earlier message of the same thread (a reply, a reaction, an edit, a retraction): a
    /// send of it names that message, and is refused when it names none. False: it names none.
    pub about_a_message: bool,
    /// What the word sends becomes a message of its own that a later word can be about (a send, a reply). False
    /// for a word that changes or marks a message (an edit, a reaction, a retraction): the id the service gives
    /// for it is never taken as a message's.
    pub creates_a_message: bool,
    /// The platform's own terms for this word, in one plain line, when it has any. A default with its reason:
    /// `channels` refuses nothing by it.
    pub terms: Option<String>,
    /// The word costs money at the platform for each send (a paid message, a metered call). A METERED WORD IS NOT
    /// HANDED TO THE PLATFORM YET: `channels.send` declares no money that leaves and holds none, so a send of it is
    /// refused with `channels.metered_word` until the core carries the hold of a platform's quote. Added last.
    pub metered: bool,
}

/// The answer of `describe`: what the platform is and carries. Its request is no bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Described {
    /// The platform pack's own name.
    pub platform: Name,
    /// True: its events arrive pushed. False: the pull job asks `pull_plan` for them.
    pub pushes: bool,
    pub words: Vec<WordCarried>,
}

/// The request of `encode`: one word to carry out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncodeRequest {
    /// The word, one that `describe` lists.
    pub word: String,
    /// The send's key: the id of the act of `channels.send`. The platform pack sends under it once, and `lookup`
    /// finds the send by it.
    pub key: Id,
    /// The channel identity that speaks: the platform pack finds its own account by it.
    pub identity: Id,
    /// That identity's own address at the platform.
    pub from: String,
    /// The platform's own id of the conversation.
    pub thread: String,
    /// The words of the turn; empty for a word that carries none.
    pub text: String,
    /// The service's id of the message a reply, a reaction, an edit or a retraction is about.
    pub about: Option<String>,
    /// The mark of a reaction.
    pub mark: Option<String>,
    /// For a reaction: true takes the mark back.
    pub take_back: bool,
    /// The row the word was made from: the key of the turn's row. With `source_revision` it is what a
    /// platform pack binds its request outside to (`BoundEnvelope { row, revision, .. }` handed to `call_port`),
    /// so that an erase or an edit of the turn between the call and the tick stops the request.
    pub source: RowKey,
    /// The version of that row as the act of the send read it.
    pub source_revision: Id,
}

/// The answer of `encode`: what became of the word, as far as the platform pack knows when its entry ends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Encoded {
    /// The service answered and named the message: the only answer a delivery is `delivered` by.
    Delivered { service_id: String },
    /// The request is journalled and leaves after the commit: ask `lookup` for what became of it.
    Leaving,
    /// The service gave no answer: ask `lookup`; nothing is sent again.
    Unknown,
    /// The service refused, or the platform pack could not frame the word: the reason as one word.
    Failed { reason: String },
}

/// The request of `decode`: the platform's own bytes (a pushed body, a pulled page) for one identity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecodeRequest {
    pub identity: Id,
    pub bytes: Vec<u8>,
}

/// What happened at the far side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventSort {
    Message,
    Reaction,
    CardDone,
    Dwell,
    Tap,
    OptOut,
}

/// One event as a platform pack decodes it, and as `channels.land` takes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventIn {
    /// The platform's own id of the event: with the platform's name it is the event's key, so it lands once.
    pub id: String,
    /// The platform's own id of the conversation.
    pub thread: String,
    /// The sender's address at the platform.
    pub from: String,
    pub sort: EventSort,
    /// The words of a message; empty otherwise.
    pub text: String,
    /// The service's id of the message a reaction, a tap or a finished card is about.
    pub about: Option<String>,
    /// The mark of a reaction.
    pub mark: Option<String>,
    /// For a reaction: true when the mark was taken back.
    pub taken_back: bool,
    /// The platform's own time of the event.
    pub at: Moment,
    /// For a reaction: the platform's own id of the add of the mark. An add carries its own; a removal names the
    /// add it removes. Never the id of the event's delivery.
    pub reaction_id: Option<String>,
}

/// The answer of `decode`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decoded {
    pub events: Vec<EventIn>,
}

/// The request of `pull_plan`: what is new for one identity since the cursor `channels` kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    pub identity: Id,
    /// That identity's own address at the platform.
    pub from: String,
    /// The cursor of the last answer; `None` at the first pull.
    pub cursor: Option<String>,
}

/// The answer of `pull_plan`: one page of the platform's own bytes, to be handed to `decode`, and where to go on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pulled {
    pub bytes: Vec<u8>,
    pub cursor: Option<String>,
    /// More stands behind this page.
    pub more: bool,
}

/// The request of `lookup`: what became of the send under this key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookupRequest {
    pub identity: Id,
    /// The key of `EncodeRequest::key`.
    pub key: Id,
}

/// The answer of `lookup`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LookedUp {
    /// The service holds the message under this id.
    Taken { service_id: String },
    /// The service refused it: the reason as one word.
    Refused { reason: String },
    /// The service documents that it holds no message under this key.
    NotThere,
    /// Nothing proves either, and asking again will not: the delivery rests `unknown`.
    CannotTell,
    /// The request has not left yet, or its outcome has not been told to the platform pack yet: ask again.
    StillLeaving,
    /// The platform pack's own act waits for a person's answer (the Owner is asked whether to send again): the
    /// delivery is `held`, told apart from one in flight, and is asked again at the slower pace
    /// `channels.lookup.held_after_ms`. Added last: the index of no other answer moved.
    WaitsForAPerson,
}

/// The states of a delivery. A delivery rests in `Delivered`, `Failed`, `Cancelled` or `Suppressed`. No state
/// waits for a release: a send leaves in its own act or is held by the Gate, and the act that is held writes no
/// row. `Cancelled` is written by no code until the core's undo-send window stands (request CHAN-R2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DeliveryState {
    /// The platform pack journalled the request; the outcome is looked up.
    Sending,
    /// The service answered with its id of the message.
    Delivered,
    /// The service refused, or holds nothing under the send's key.
    Failed,
    /// The service gave no answer; it is looked up, never sent again.
    Unknown,
    Cancelled,
    /// The platform pack's own act waits for a person's answer.
    Held,
    /// Nothing left because the thread is bound to no platform (a reaction inside the vault).
    Suppressed,
}

/// The route of a delivery: the binding of its thread as the act of the send read it. A delivery keeps its route.
/// A later word about the delivery's message (an edit, a reply, a reaction) is taken only while the thread's
/// binding still reads as this route; a thread bound again since is another conversation, and the word is refused
/// with `channels.target_elsewhere`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    /// The version of the thread's `channels.binding` row as the send read it.
    pub binding: Id,
    /// The platform's own id of the conversation the words went to.
    pub outside: String,
    /// The address at the platform of the account that spoke.
    pub from: String,
}

/// The body of a `channels.delivery` row. Its key is three stored ids in a row: the fingerprint of its
/// turn's key, the fingerprint of its thread's key, and the id of the act of its send (the send's key). So the
/// deliveries of one turn, and of one turn into one thread, are read by a prefix, never by a scan of the table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delivery {
    pub turn: RowKey,
    pub thread: RowKey,
    /// The channel identity that spoke.
    pub identity: Id,
    /// The platform pack that carried it.
    pub platform: Name,
    pub word: String,
    pub state: DeliveryState,
    /// The service's id of the message.
    pub service_id: Option<String>,
    /// Why it failed, as one word.
    pub reason: Option<String>,
    /// The route it was made under. With it the row holds the conversation's id: the row names its thread as a
    /// source beside its turn, so the erase of either takes it.
    pub route: Route,
    /// When the send was made, and when its state last changed.
    pub made_at: Moment,
    pub changed_at: Moment,
    /// The turn a reply, an edit or a retraction is about.
    pub about: Option<RowKey>,
    /// True when this send created a message of its own at the platform (its word's `creates_a_message`): only
    /// such a delivery is what a later word about its turn names. Added after the first build, so it carries a
    /// default (absent means false: no target). It is always WRITTEN, never skipped: the same form travels as
    /// postcard in the answer of `channels.read`, which reads by position.
    #[serde(default)]
    pub created_a_message: bool,
}
