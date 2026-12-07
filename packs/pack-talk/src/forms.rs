//! The pack's forms: the arguments inside the core's frame and the output bytes of each verb, and the rows other
//! packs read. All are postcard, fields in the order written here. A caller in another pack spells a form again
//! from `NOTES.md` (its crate cannot name this one). Ten packs call the post and the reads: a field is only ever
//! ADDED, last, with `#[serde(default)]`.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration lists them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const POST_ARGS: Name = Name::new("talk.form.post_args");
    pub const POSTED: Name = Name::new("talk.form.posted");
    pub const ASK_AGAIN_ARGS: Name = Name::new("talk.form.ask_again_args");
    pub const STREAM_BEGIN_ARGS: Name = Name::new("talk.form.stream_begin_args");
    pub const STREAM_APPEND_ARGS: Name = Name::new("talk.form.stream_append_args");
    pub const STREAM_END_ARGS: Name = Name::new("talk.form.stream_end_args");
    pub const STREAM_SEEN: Name = Name::new("talk.form.stream_seen");
    pub const ARMED: Name = Name::new("talk.form.armed");
    pub const STREAM_ENDED: Name = Name::new("talk.form.stream_ended");
    pub const HEAD_MOVE_ARGS: Name = Name::new("talk.form.head_move_args");
    pub const HEAD_MOVED: Name = Name::new("talk.form.head_moved");
    pub const SESSION_CLOSE_ARGS: Name = Name::new("talk.form.session_close_args");
    pub const SESSION_CLOSED: Name = Name::new("talk.form.session_closed");
    pub const LINK_ORIGIN_ARGS: Name = Name::new("talk.form.link_origin_args");
    pub const LINKED: Name = Name::new("talk.form.linked");
    pub const READ_ROOM_ARGS: Name = Name::new("talk.form.read_room_args");
    pub const ROOM_PAGE: Name = Name::new("talk.form.room_page");
    pub const READ_THREAD_ARGS: Name = Name::new("talk.form.read_thread_args");
    pub const THREAD_PAGE: Name = Name::new("talk.form.thread_page");
    pub const READ_REPLIES_ARGS: Name = Name::new("talk.form.read_replies_args");
    pub const REPLIES_PAGE: Name = Name::new("talk.form.replies_page");
    pub const READ_TURN_ARGS: Name = Name::new("talk.form.read_turn_args");
    pub const TURN_READ: Name = Name::new("talk.form.turn_read");
    pub const READ_SPAN_ARGS: Name = Name::new("talk.form.read_span_args");
    pub const SPAN_READ: Name = Name::new("talk.form.span_read");
    pub const READ_TURN_MODELS_ARGS: Name = Name::new("talk.form.read_turn_models_args");
    pub const TURN_MODELS: Name = Name::new("talk.form.turn_models");
    pub const NOTHING: Name = Name::new("talk.form.nothing");
    pub const OPEN_ASKS: Name = Name::new("talk.form.open_asks");
    pub const SECTION_REQUEST: Name = Name::new("board.form.section_request");
    pub const SECTION_ANSWER: Name = Name::new("board.form.section_answer");
}

/// How a turn ends: on its last message. `Incomplete` is an interrupted reply that holds only what arrived.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum End {
    Complete,
    Incomplete,
}

/// The scope of `once_for`: one answer of this author, or one answer in all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OnceScope {
    Author,
    All,
}

/// "This post is the one answer to `turn`": of its author (scope author), or of anybody (scope all).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnceFor {
    pub turn: Id,
    pub scope: OnceScope,
}

/// One of the people a turn addresses: by id, or by a handle as it was typed (resolved under the room's roster).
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

/// What a write that makes or goes on with a turn answers: ids and states, never words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Posted {
    pub turn: Id,
    /// The messages this act wrote, in order.
    pub messages: Vec<Id>,
    pub session: Id,
    /// This machine's head after the act, and whether the act moved it.
    pub head: Option<Id>,
    pub head_moved: bool,
    pub end: End,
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

/// `talk.turn.ask_again`: answers `Posted` (the request turn, no message).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskAgainArgs {
    pub room: Id,
    pub ask: AskAgain,
}

/// `talk.stream.begin`: the placing of the turn that arrives, and the one quote its text carries; no text yet.
/// The quote is proved when the turn is written: a source that stopped being readable meanwhile refuses there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamBeginArgs {
    pub placing: TurnPlacing,
    pub quote: Option<QuoteArgs>,
}

/// `talk.stream.append`: the next part of the text. It is saved before the caller shows it. An empty text saves
/// nothing and keeps the stream alive: its deadline moves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamAppendArgs {
    pub stream: Id,
    pub text: String,
}

/// `talk.stream.finish` and `talk.stream.cancel`: answer `StreamEnded`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamEndArgs {
    pub stream: Id,
}

/// What `begin` and `append` answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamSeen {
    pub stream: Id,
    /// Parts saved so far, and the bytes of text they hold.
    pub parts: u32,
    pub bytes: u64,
    /// When the stream is ended as idle if no part follows.
    pub idle_at: Moment,
}

/// What the end of a stream answers (`finish`, `cancel`, the deadline's firing): the turn written from its saved
/// text. `None`: the stream had saved no text, so its rows were dropped and no turn was written; for the firing
/// also when the stream had ended or had taken a part since the deadline was armed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamEnded {
    pub posted: Option<Posted>,
}

/// `talk.head.move`: this machine reads the branch that ends in `to` as the main line. `from` is the head the
/// writer read; another head refuses with `talk.stale_head`. Its undo is the same verb with the two swapped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadMoveArgs {
    pub room: Id,
    pub from: Option<Id>,
    pub to: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadMoved {
    pub head: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionCloseArgs {
    pub room: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionClosed {
    /// The session that was open; `None`: none was.
    pub session: Option<Id>,
}

/// `talk.room.link_origin`: the home room `room` was born from the turn `origin` (a turn of another room).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkOriginArgs {
    pub room: Id,
    pub origin: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Linked {
    pub room: Id,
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

/// A message as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageSeen {
    pub message: Id,
    pub row: Message,
    /// `None`: the reader's view does not give the text.
    pub text: Option<String>,
}

/// A turn as a read gives it: its row and its messages in order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnSeen {
    pub turn: Id,
    pub row: Turn,
    pub messages: Vec<MessageSeen>,
    /// The end on its last message.
    pub end: End,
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

/// Where a read of a room goes on from: the value a read gave (`read_on`, or `next_after`) unchanged, or a turn's id.
/// In JSON (the door's text) it is either of them as it is: the object `{"at": .., "turn": ..}` or the id's text;
/// in the form's bytes, a variant of this enum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomFrom {
    /// The value a read gave.
    Read(RoomAfter),
    /// A turn's id, as a turn names it.
    Turn(Id),
}

impl RoomFrom {
    /// The turn the read goes on from.
    pub fn turn(self) -> Id {
        match self {
            RoomFrom::Read(after) => after.turn,
            RoomFrom::Turn(turn) => turn,
        }
    }
}

/// The bytes of a [`RoomFrom`]: a plain enum.
#[derive(Serialize, Deserialize)]
enum RoomFromBytes {
    Read(RoomAfter),
    Turn(Id),
}

const ROOM_FROM_SAYS: &str = "any of two values: the value `read_on` (or `next_after`) a read of the room gave, unchanged \
    ({\"at\": <moment>, \"turn\": <turn id>}), or a turn's id as text. The read goes on from that turn in the read's order: \
    with `order` OldestFirst (the default) the turns written after it, oldest first; with NewestFirst the turns written \
    before it, newest first";

impl Serialize for RoomFrom {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match (*self, to.is_human_readable()) {
            (RoomFrom::Read(after), true) => after.serialize(to),
            (RoomFrom::Turn(turn), true) => turn.serialize(to),
            (RoomFrom::Read(after), false) => RoomFromBytes::Read(after).serialize(to),
            (RoomFrom::Turn(turn), false) => RoomFromBytes::Turn(turn).serialize(to),
        }
    }
}

impl<'de> Deserialize<'de> for RoomFrom {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<RoomFrom, D::Error> {
        use serde::de::{IntoDeserializer, MapAccess, Visitor, value::MapAccessDeserializer};
        struct Either;
        impl<'de> Visitor<'de> for Either {
            type Value = RoomFrom;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(ROOM_FROM_SAYS)
            }
            fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<RoomFrom, E> {
                Id::deserialize(text.into_deserializer()).map(RoomFrom::Turn)
            }
            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<RoomFrom, A::Error> {
                RoomAfter::deserialize(MapAccessDeserializer::new(map)).map(RoomFrom::Read)
            }
        }
        if from.is_human_readable() {
            return from.deserialize_any(Either);
        }
        Ok(match RoomFromBytes::deserialize(from)? {
            RoomFromBytes::Read(after) => RoomFrom::Read(after),
            RoomFromBytes::Turn(turn) => RoomFrom::Turn(turn),
        })
    }
}

/// `talk.read.room`: the room's turns by time then id, in `order` (`None`: oldest first). `rows`: at most 256;
/// `None`: 256. `after`: go on from that turn (the value a read gave, or a turn's id).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadRoomArgs {
    pub room: Id,
    pub after: Option<RoomFrom>,
    pub rows: Option<u32>,
    #[serde(default)]
    pub order: Option<RoomOrder>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomPage {
    pub turns: Vec<TurnSeen>,
    /// `Some`: more follows; hand it in as `after`.
    pub next_after: Option<RoomAfter>,
    /// This machine's head.
    pub head: Option<Id>,
    /// What to hand in as `after`, in the same order, to read on from here, whether more follows now or not: the
    /// page's last turn, or the `after` it was handed when it gave none. `None`: the room gave no turn and none was
    /// named (read again with no `after`).
    #[serde(default)]
    pub read_on: Option<RoomAfter>,
}

/// `talk.read.thread`: the thread of the trunk turn `thread`, root first, with no forks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadThreadArgs {
    pub room: Id,
    pub thread: Id,
    pub after: Option<Id>,
    pub rows: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadPage {
    pub turns: Vec<TurnSeen>,
    pub next_after: Option<Id>,
    /// The turns in the thread, and when the last was written.
    pub count: u64,
    pub last_at: Option<Moment>,
    /// The thread's last turn is no older than `talk.thread.fresh_for`: the thread shows as live.
    pub live: bool,
}

/// `talk.read.replies`: the turns that answer `turn` (also those that make it again), and the strips of what they
/// quote, paged by `talk.reply_strips.page_max`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadRepliesArgs {
    pub room: Id,
    pub turn: Id,
    pub after: Option<Id>,
    pub rows: Option<u32>,
}

/// How the text a quote names reads now, for this reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StripState {
    /// The selection reads as it was quoted.
    Fresh,
    /// The quoted message has changed since.
    Stale,
    /// The quoted message is gone.
    Gone,
    /// The reader's view does not give the quoted message.
    Withheld,
}

/// One strip: the message that quotes, what it quotes, and the quoted text under the READER's own view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuoteStrip {
    pub by_message: Id,
    /// What it quotes; `None` when the strip is `Withheld`: the quoted message's id is not shown to the reader.
    pub quote: Option<QuoteArgs>,
    pub state: StripState,
    pub text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepliesPage {
    pub replies: Vec<TurnSeen>,
    pub strips: Vec<QuoteStrip>,
    pub next_after: Option<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadTurnArgs {
    pub room: Id,
    pub turn: Id,
}

/// `None`: no such turn in the reader's view (not there and out of reach read the same).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnRead {
    pub turn: Option<TurnSeen>,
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
pub struct SpanRead {
    pub turns: Vec<TurnSeen>,
}

/// `talk.read.turn_models`: the turns of a room's main line (or of one thread), in the order shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadTurnModelsArgs {
    pub room: Id,
    pub thread: Option<Id>,
    pub after: Option<Id>,
}

/// Which model answered a turn: its name and nothing else (no route, login, credential or seat).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnModel {
    pub turn: Id,
    pub model: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnModels {
    pub turns: Vec<TurnModel>,
    pub next_after: Option<Id>,
}

/// One open ask of `talk.read.asks`: a turn addressed to the reader that no turn answers yet, in full.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenAsk {
    pub turn: Id,
    pub room: Id,
    /// The trunk turn whose thread it sits in; `None`: on the trunk (its answer goes in its own thread).
    pub thread: Option<Id>,
    /// Who asked: the turn's author.
    pub asker: Id,
    pub at: Moment,
    /// Its messages in order: an answer names one of them in `answers`.
    pub messages: Vec<Id>,
    /// Its text, its messages' texts as the reader's view gives them, in order.
    pub text: String,
}

/// `talk.read.asks` (no arguments): the reader's open asks, oldest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenAsks {
    pub asks: Vec<OpenAsk>,
}

/// Walks every form the declaration names, once each, with the Rust type its bytes are (the FormWalker seam,
/// `core_pack_api::forms`): an input is the `args` inside the core's frame, an output the answer's bytes. The idle
/// end's input is the core's frame of the armed row: its `args` are that row's key.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    use crate::board_section::{SectionAnswer, SectionRequest};
    w.form::<PostArgs>(names::POST_ARGS);
    w.form::<Posted>(names::POSTED);
    w.form::<AskAgainArgs>(names::ASK_AGAIN_ARGS);
    w.form::<StreamBeginArgs>(names::STREAM_BEGIN_ARGS);
    w.form::<StreamAppendArgs>(names::STREAM_APPEND_ARGS);
    w.form::<StreamEndArgs>(names::STREAM_END_ARGS);
    w.form::<StreamSeen>(names::STREAM_SEEN);
    w.form::<core_pack_api::rows::store::RowKey>(names::ARMED);
    w.form::<StreamEnded>(names::STREAM_ENDED);
    w.form::<HeadMoveArgs>(names::HEAD_MOVE_ARGS);
    w.form::<HeadMoved>(names::HEAD_MOVED);
    w.form::<SessionCloseArgs>(names::SESSION_CLOSE_ARGS);
    w.form::<SessionClosed>(names::SESSION_CLOSED);
    w.form::<LinkOriginArgs>(names::LINK_ORIGIN_ARGS);
    w.form::<Linked>(names::LINKED);
    w.form::<ReadRoomArgs>(names::READ_ROOM_ARGS);
    w.form::<RoomPage>(names::ROOM_PAGE);
    w.form::<ReadThreadArgs>(names::READ_THREAD_ARGS);
    w.form::<ThreadPage>(names::THREAD_PAGE);
    w.form::<ReadRepliesArgs>(names::READ_REPLIES_ARGS);
    w.form::<RepliesPage>(names::REPLIES_PAGE);
    w.form::<ReadTurnArgs>(names::READ_TURN_ARGS);
    w.form::<TurnRead>(names::TURN_READ);
    w.form::<ReadSpanArgs>(names::READ_SPAN_ARGS);
    w.form::<SpanRead>(names::SPAN_READ);
    w.form::<ReadTurnModelsArgs>(names::READ_TURN_MODELS_ARGS);
    w.form::<TurnModels>(names::TURN_MODELS);
    w.form::<()>(names::NOTHING);
    w.form::<OpenAsks>(names::OPEN_ASKS);
    w.form::<SectionRequest>(names::SECTION_REQUEST);
    w.form::<SectionAnswer>(names::SECTION_ANSWER);
}

#[cfg(test)]
mod walked {
    /// The door reads a verb's arguments as text through the form its declaration names: every form the declaration
    /// names is walked, none twice, and nothing is walked that it does not name.
    #[test]
    fn every_form_the_declaration_names_is_walked_once() {
        let mut walked = core_pack_api::FormNames::default();
        crate::forms(&mut walked);
        let count = walked.against(&crate::declaration()).unwrap_or_else(|why| panic!("{why}"));
        println!("forms walked: {count}");
    }
}
