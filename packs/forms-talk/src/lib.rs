//! The forms of a room's turns, as `talk` publishes them: a turn and its messages, how one is posted, the reads of a
//! room, a turn and a span. Every other crate that sends or reads one names this crate: `pack-talk` is the publisher,
//! and no other crate spells a type of it. Postcard, the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// How a turn ends: on its last message. `Incomplete` is an interrupted reply that holds only what arrived.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum End {
    Complete,
    Incomplete,
}

/// A named mark on a turn's row. `JobEnd`: the turn is a job's end, written by `talk.turn.job_end` alone; a reader
/// finds a job's end by this mark, never by the turn's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TurnMark {
    JobEnd,
    /// The Owner's answer CARRIED by a carrier (`talk.turn.carry_answer`, q84): the words of an answer on one ask,
    /// written and signed by the carrier's own key as carrier, never by the Owner's. Every read shows it as carried,
    /// not signed by the Owner; it confers no standing.
    Carried,
}

/// The scope of `once_for`: one answer of this author, or one answer in all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum OnceScope {
    Author,
    All,
}

/// "This post is the one answer to `turn`": of its author (scope author), or of anybody (scope all).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct OnceFor {
    pub turn: Id,
    pub scope: OnceScope,
}

/// One of the people a turn addresses: by id, or by a handle as it was typed (resolved under the room's roster: the
/// name People shows for a member; a handle that names no one member refuses the post `talk.not_in_room`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Addressed {
    Person(Id),
    Handle(String),
}

/// A selection of an earlier message's text, kept as a reference: half-open Unicode scalar indices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuoteArgs {
    pub message: Id,
    pub start: u32,
    pub end: u32,
}

/// One part of a post: one message of the turn. A text longer than `talk.message.split_at` goes on in further
/// messages of the same turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartArgs {
    pub text: String,
    pub quote: Option<QuoteArgs>,
}

/// Where a turn is written. The place of the act is the room's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnPlacing {
    /// The room (Scope's): the conversation is keyed by it and is born with its first turn.
    pub room: Id,
    /// The trunk turn whose thread it is written in; `None`: on the trunk.
    pub thread: Option<Id>,
    /// The head the writer read: the turn this one follows. `None`: the conversation is empty. In a thread: the
    /// thread's last turn, or the trunk turn itself for the first reply. When this machine's head is still that
    /// turn the head moves to the new turn; else the turn lands as a second child and no head moves.
    pub head: Option<Id>,
    /// The message it answers.
    pub answers: Option<Id>,
    /// The people it addresses.
    pub addressed: Vec<Addressed>,
    pub once_for: Option<OnceFor>,
    /// The writer's own incomplete turn this post goes on with: its messages join THAT turn, no new turn.
    pub continues: Option<Id>,
    /// The turn this one is made again from. The old turn stays.
    pub regenerates: Option<Id>,
    /// The session of a child run this turn started (a link, never a copy).
    pub started_session: Option<Id>,
}

/// `talk.turn.post`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostArgs {
    pub placing: TurnPlacing,
    pub parts: Vec<PartArgs>,
    pub end: End,
    /// The band the author states for the turn (`core_pack_api::rows::scope::level`; `None`: the place's
    /// default, PRIVATE). It is a floor the author sets, never a ceiling: the turn is stamped no lower than the
    /// strictest band of what the act was served (`kept_forms::stamped_level`).
    pub level: Option<u8>,
}

/// What `talk.turn.ask_again` asks of the author.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AskHow {
    GoOn,
    MakeAgain,
}

/// The mark on a request turn: which turn its author is asked about, and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskAgain {
    pub turn: Id,
    pub how: AskHow,
}

/// The row of the kind `talk.turn`, as a hearer reads it with `view.get(&change.key)`: the key's stored id is the
/// turn's id. Written once; it holds no word of the turn's text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    pub room: Id,
    pub session: Id,
    pub author: Id,
    pub at: Moment,
    /// The turn it follows.
    pub follows: Option<Id>,
    /// The trunk turn whose thread it sits in.
    pub thread: Option<Id>,
    /// The message it answers.
    pub answers: Option<Id>,
    /// The people it addresses, resolved under the room's roster.
    pub addressed_to: Vec<Id>,
    pub once_for: Option<OnceFor>,
    pub regenerates: Option<Id>,
    /// Set on a request turn of `talk.turn.ask_again`.
    pub asks_again: Option<AskAgain>,
    pub started_session: Option<Id>,
    /// The end it was first written with. A later post that `continues` it writes messages; the newest end is on
    /// the turn's last message.
    pub end: End,
    /// Its named mark: `JobEnd` on a turn of `talk.turn.job_end`; `None` on every other turn.
    pub mark: Option<TurnMark>,
}

/// The row of the kind `talk.message`: one ordered part of a turn, written once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub turn: Id,
    /// Its place in the turn, from 0.
    pub order: u32,
    /// The message before it in the turn.
    pub parent: Option<Id>,
    /// The message it answers.
    pub answers: Option<Id>,
    /// What it quotes, as a reference (the text is read again under each reader's own view).
    pub quote: Option<QuoteArgs>,
    /// Set on the last message a write gave the turn.
    pub end: Option<End>,
}

/// Where a page of a room starts: after this time and turn.
// CHOICE[TALK-Q1]: A, a room is read by time and id, not by walking the head, so no branch hides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomAfter {
    pub at: Moment,
    pub turn: Id,
}

/// The order a room is read in. `None` in a read: `OldestFirst`, the order every read had before it could choose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoomOrder {
    /// The oldest turn first; `after` a turn: the turns written after it.
    #[default]
    OldestFirst,
    /// The newest turn first (`rows: 1` gives the latest turn); `after` a turn: the turns written before it.
    NewestFirst,
}

/// The bytes of a `RoomFrom`: a plain enum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoomFromBytes {
    Read(RoomAfter),
    Turn(Id),
}

/// A visible message of a room ask, the turn it belongs to and who asked it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnsweredLink {
    pub message: Id,
    pub turn: Id,
    pub author: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadTurnArgs {
    pub room: Id,
    pub turn: Id,
}

/// `talk.read.span`: the turns after `after` through `through` on one branch, oldest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadSpanArgs {
    pub room: Id,
    pub after: Id,
    pub through: Id,
    pub session: Option<Id>,
    pub include_forks: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelaySource {
    pub route: String,
    pub id: String,
    pub at: Moment,
}

/// What a turn keeps beside the core's fields: the brief's fields the core does not read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnKept {
    pub room: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addressed_to: Vec<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub once_for: Option<OnceFor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regenerates: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asks_again: Option<AskAgain>,
    /// A child run's session, as a link (the brief's section 2): a session of the runner's, not a row of the four.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_session: Option<Id>,
    pub end: End,
    /// The turn's named mark (`talk.turn.job_end`); a turn written before the mark reads `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<TurnMark>,
}

/// What a message keeps beside the core's fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageKept {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<QuoteArgs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<End>,
}
