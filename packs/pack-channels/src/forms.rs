//! The pack's forms: the requests and answers of its port, the arguments inside the core's frame, the outputs and
//! the bodies of its rows. All are postcard, fields in the order written here. The core never reads them.
//!
//! Those that another pack sends or reads, the port's among them, are written in the crate `forms-channels`, which every
//! such pack names; a field of them is never moved or dropped. Every field is always written: an `Option` that is
//! `None` is written as `None`, because the same forms travel as postcard, which reads by position. What this pack asks
//! `identity.select` with, and what it is answered, are `identity`'s own, from `forms-channel-identity`.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
pub use forms_channel_identity::{SelectArgs, Selected};
pub use forms_channels::{
    AfterSend, DecodeRequest, Decoded, Delivery, DeliveryState, Described, EncodeRequest, Encoded,
    EventIn, EventSort, LookedUp, LookupRequest, PullRequest, Pulled, Repeat, Route, WordCarried,
};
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

/// Who put a mark, and one entry of the chain of a turn, a reactor and a mark: the shared forms of
/// [`core_pack_api::reaction_chain`], so a mark mirrored from a platform is the entry a mark put in a room is.
pub use core_pack_api::reaction_chain::{ReactionEntry, Reactor};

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
