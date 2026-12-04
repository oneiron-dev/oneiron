//! The pack's forms: the requests and answers of its port, the arguments inside the core's frame, the outputs and
//! the bodies of its rows. All are postcard, fields in the order written here. The core never reads them.
//!
//! The port's forms come first: a platform pack spells them again in its own crate (no pack names another pack's
//! crate), so a field of them is never moved or dropped. Every field is always written: an `Option` that is
//! `None` is written as `None`, because the same forms travel as postcard, which reads by position.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("channels.form.nothing");
    pub const DESCRIBED: Name = Name::new("channels.form.described");
    pub const ENCODE_REQUEST: Name = Name::new("channels.form.encode_request");
    pub const ENCODED: Name = Name::new("channels.form.encoded");
    pub const DECODE_REQUEST: Name = Name::new("channels.form.decode_request");
    pub const DECODED: Name = Name::new("channels.form.decoded");
    pub const SENDER_CHECK_REQUEST: Name = Name::new("channels.form.sender_check_request");
    pub const SENDER_CHECKED: Name = Name::new("channels.form.sender_checked");
    pub const PULL_REQUEST: Name = Name::new("channels.form.pull_request");
    pub const PULLED: Name = Name::new("channels.form.pulled");
    pub const LOOKUP_REQUEST: Name = Name::new("channels.form.lookup_request");
    pub const LOOKED_UP: Name = Name::new("channels.form.looked_up");
    pub const SEND_ARGS: Name = Name::new("channels.form.send_args");
    pub const SENT: Name = Name::new("channels.form.sent");
    pub const LAND_ARGS: Name = Name::new("channels.form.land_args");
    pub const LANDED: Name = Name::new("channels.form.landed");
    pub const BIND_ARGS: Name = Name::new("channels.form.bind_args");
    pub const BOUND: Name = Name::new("channels.form.bound");
    pub const READ_ARGS: Name = Name::new("channels.form.read_args");
    pub const READ_ANSWER: Name = Name::new("channels.form.read_answer");
    pub const PULL_OUTPUT: Name = Name::new("channels.form.pull_output");
}

// ---------------------------------------------------------------------------------------------------------------
// The port `channels.platform`: what a platform pack decodes and answers
// ---------------------------------------------------------------------------------------------------------------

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
    /// this pack refuses nothing by it.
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
    /// The row the word was made from: the key of the turn's row. With [`Self::source_revision`] it is what a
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

/// The request of `sender_check`: pushed bytes with the headers they came under.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SenderCheckRequest {
    pub identity: Id,
    pub headers: Vec<(String, String)>,
    pub bytes: Vec<u8>,
}

/// The answer of `sender_check`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SenderChecked {
    pub proved: bool,
}

/// The request of `pull_plan`: what is new for one identity since the cursor this pack kept.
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

// ---------------------------------------------------------------------------------------------------------------
// The verbs
// ---------------------------------------------------------------------------------------------------------------

/// The input of `channels.send`. The place of the act is the frame's (`ActInput::place`): the thread's place, or
/// one that holds it. The frame names the recipients (`ActInput::recipients`): exactly the thread's contacts, each
/// with the role `To`; any other list is refused with `channels.recipients_differ`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendArgs {
    /// One word of the vocabulary.
    pub word: String,
    /// The thread it goes out in: the key of a `channels.thread` row.
    pub thread: RowKey,
    /// The turn whose words go out (for `react`: the turn the mark is put on): the key of its row.
    pub turn: RowKey,
    /// The turn a reply, an edit or a retraction is about.
    pub about: Option<RowKey>,
    /// The mark of a reaction.
    pub mark: Option<String>,
    /// For a reaction: true takes the mark back.
    pub take_back: bool,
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

/// The output of `channels.send` and of the look-up of its outcome: the delivery row's key and its state. No
/// words and NO ID OF THE PLATFORM: the Gate keeps an answer for a repeat of the call, and a service's id of a
/// message may hold its conversation's id. The id stands in the delivery row alone and is read with
/// `channels.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sent {
    /// The key of the delivery row.
    pub delivery: RowKey,
    pub state: DeliveryState,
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

/// Who put a mark: a person of the vault, or somebody at a platform by their address there.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Reactor {
    Person(Id),
    Outside { platform: Name, address: String },
}

/// The body of a `channels.reaction` row: one entry of the chain of a turn, a reactor and a mark.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReactionEntry {
    pub turn: RowKey,
    pub by: Reactor,
    pub mark: String,
    /// True: this entry puts the mark. False: it takes the mark back.
    pub put: bool,
    /// The reaction's own time.
    pub occurred_at: Moment,
    /// For a mirrored reaction: the platform's own id of the add (a take-back names the add it removes).
    pub origin: Option<String>,
}

/// The input of `channels.land`: one event of one identity at one platform.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandArgs {
    pub platform: Name,
    /// The channel identity that received it.
    pub identity: Id,
    pub event: EventIn,
}

/// How a landing ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LandEnd {
    /// It landed now.
    Landed,
    /// The same event of the same platform landed before: nothing was written.
    Known,
    /// The identity is unknown, unbound, inactive or ended: nothing was written.
    NoIdentity,
    /// The conversation is bound to no place: nothing was written.
    NotBound,
}

/// The output of `channels.land`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Landed {
    pub end: LandEnd,
    /// The key of the event's row, when it landed now or before.
    pub event: Option<RowKey>,
    /// True when the event was an opt-out and the contact's stop mark was written with it.
    pub stopped: bool,
}

/// The body of a `channels.event` record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub platform: Name,
    /// The platform's own id of the event.
    pub id: String,
    pub identity: Id,
    /// The key of the `channels.thread` row.
    pub thread: RowKey,
    /// The sender's address at the platform.
    pub from: String,
    pub sort: EventSort,
    /// The turn it became.
    pub turn: Option<RowKey>,
    pub at: Moment,
}

/// What a thread is bound to: the destination, ids and nothing else. With the destination's contacts it is the body
/// of the thread's `channels.binding` row ([`BindingRow`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    /// The platform pack's name.
    pub platform: Name,
    /// The platform's own id of the conversation: the one far-side id the row holds.
    pub outside: String,
}

/// The body of a thread's `channels.binding` row: the destination and THE CONTACTS OF THAT DESTINATION. The
/// contacts belong to the binding, not to the thread: a bind to another destination names that destination's
/// contacts in the same act and they replace the old ones; an unbind takes them with the row. The row sits in the
/// pack's own table under the thread's stored id (`<id>/binding`) as the `Bound` state of [`BindingState`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindingRow {
    pub to: Binding,
    /// The addresses at the platform of the people in the conversation, sorted, each once.
    pub contacts: Vec<String>,
}

/// What a thread's `channels.binding` row holds: a bind writes `Bound`, a bind again writes it again in place, AN
/// UNBIND WRITES `Unbound` IN PLACE, and the thread's erase takes the row in either state. An unbind is a state
/// and not a delete because a row written again travels between the machines of a vault, and a row a body
/// deletes comes back from the other machine at the next exchange: a binding that came back would send to a
/// conversation the Owner had unbound. `Unbound` holds its moment and nothing of the destination or its contacts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BindingState {
    Bound(BindingRow),
    Unbound {
        /// When the thread was unbound.
        at: Moment,
    },
}

/// The input of `channels.thread.bind`. With no `thread`: a new thread is made at the place of the call and bound
/// to `to`. With a `thread`: that thread is bound again to `to`, or, with no `to`, unbound (it stays, bound to
/// nothing, and a send into it is refused until it is bound again).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindArgs {
    /// The thread to bind again or to unbind; `None` makes a new one.
    pub thread: Option<RowKey>,
    /// What the thread is bound to; `None` unbinds it.
    pub to: Option<Binding>,
    /// The addresses at the platform of the people in the conversation `to` names, who a send into the thread
    /// reaches. They are the binding's: a bind to a destination the thread is not bound to now (a new thread, another
    /// platform, another conversation, a thread bound to nothing) names at least one, else it is refused with
    /// `channels.no_contacts`; a bind to the destination in force with none named keeps the ones that stand, and
    /// with some named replaces them. Empty with no `to`: an unbind takes the contacts with the binding.
    pub contacts: Vec<String>,
}

/// The input of `identity.select` as this pack calls it, at the thread's own place: who speaks in this thread.
// NAMES[channel-identity]: the form its brief's section 2 describes; spelt here until its names are published.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectArgs {
    /// The key of the `channels.thread` row.
    pub thread: RowKey,
    /// The platform pack the thread is bound to.
    pub platform: Name,
}

/// The answer of `identity.select`: the channel identity that speaks and its own address at the platform.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selected {
    pub identity: Id,
    pub address: String,
}

/// A bound thread as `channels.read` answers it: its binding (the row `<id>/binding`) with that binding's contacts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    pub platform: Name,
    pub outside: String,
    /// The addresses at the platform of the people in the conversation, sorted, each once. A send into the thread
    /// names exactly these in its frame (`ActInput::recipients`, role `To`): the true audience, as this row holds
    /// it, is what the Gate judges the send for.
    pub contacts: Vec<String>,
}

/// The output of `channels.thread.bind`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bound {
    /// The key of the thread's row: what `SendArgs::thread` names.
    pub thread: RowKey,
}

/// The input of `channels.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadArgs {
    /// The threads bound inside the call's place.
    Threads,
    /// The deliveries of one turn.
    Deliveries { turn: RowKey },
    /// What one installed platform carries.
    Carried { platform: Name },
    /// The deliveries inside the call's place that are in one state: the sends that rest `unknown`, for a person
    /// to decide on.
    DeliveriesIn { state: DeliveryState },
}

/// One mark on a turn with who put it: a pill.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pill {
    pub mark: String,
    pub count: u32,
    /// True when the caller is one of those who put it.
    pub mine: bool,
}

/// The output of `channels.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadAnswer {
    Threads(Vec<(RowKey, Thread)>),
    Deliveries(Vec<(RowKey, Delivery)>),
    Carried(Described),
}

/// The output of the job `channels.pull`: counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PullOutput {
    pub threads_asked: u32,
    pub events_landed: u32,
}
