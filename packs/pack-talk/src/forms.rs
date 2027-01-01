//! The pack's forms: the arguments inside the core's frame and the output bytes of each verb, and the rows other
//! packs read. All are postcard, fields in the order written here. A caller in another pack names the crate `forms-talk`
//! for the forms that are written there, and spells any other again from `NOTES.md` (its crate cannot name this one).
//! Ten packs call the post and the reads: a field is only ever ADDED, last, with `#[serde(default)]`.

use crate::turn_files::{FileNamed, FileRead, PostInput, ReadFileArgs, TurnFiles};
use core_pack_api::base::fingerprint::Id;
pub use core_pack_api::reaction_chain::Reactor;
use core_pack_api::rows::scope::Moment;
use core_pack_api::{FieldDecl, FormDecl, FormShape};
use forms_talk::RoomFromBytes;
pub use forms_talk::{
    Addressed, AnsweredLink, AskAgain, AskHow, End, Message, OnceFor, OnceScope, PartArgs,
    PostArgs, QuoteArgs, ReadSpanArgs, ReadThreadsArgs, ReadTurnArgs, RelaySource, RoomAfter,
    RoomOrder, ThreadAfter, ThreadLinks, ThreadName, ThreadsRead, Turn, TurnMark, TurnPlacing,
    ViewAnchor, ViewBlock, ViewPart, ViewRevision,
};
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration lists them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const POST_ARGS: Name = Name::new("talk.form.post_args");
    pub const JOB_END_ARGS: Name = Name::new("talk.form.job_end_args");
    pub const POSTED: Name = Name::new("talk.form.posted");
    pub const ASK_AGAIN_ARGS: Name = Name::new("talk.form.ask_again_args");
    pub const REACTION_ARGS: Name = Name::new("talk.form.reaction_args");
    pub const REACTED: Name = Name::new("talk.form.reacted");
    pub const STREAM_BEGIN_ARGS: Name = Name::new("talk.form.stream_begin_args");
    pub const STREAM_APPEND_ARGS: Name = Name::new("talk.form.stream_append_args");
    pub const STREAM_END_ARGS: Name = Name::new("talk.form.stream_end_args");
    pub const STREAM_SEEN: Name = Name::new("talk.form.stream_seen");
    pub const ARMED: Name = Name::new("talk.form.armed");
    pub const STREAM_ENDED: Name = Name::new("talk.form.stream_ended");
    pub const HEAD_MOVE_ARGS: Name = Name::new("talk.form.head_move_args");
    pub const HEAD_MOVED: Name = Name::new("talk.form.head_moved");
    pub const INGEST_SESSION: Name = Name::new("talk.form.ingest_session");
    pub const INGESTED: Name = Name::new("talk.form.ingested");
    pub const KEEP_SESSION: Name = Name::new("talk.form.keep_session");
    pub const READ_SESSION_ARGS: Name = Name::new("talk.form.read_session_args");
    pub const SESSION_READ: Name = Name::new("talk.form.session_read");
    pub const SESSION_CLOSE_ARGS: Name = Name::new("talk.form.session_close_args");
    pub const SESSION_CLOSED: Name = Name::new("talk.form.session_closed");
    pub const LINK_ORIGIN_ARGS: Name = Name::new("talk.form.link_origin_args");
    pub const LINKED: Name = Name::new("talk.form.linked");
    pub const READ_ROOM_ARGS: Name = Name::new("talk.form.read_room_args");
    pub const ROOM_PAGE: Name = Name::new("talk.form.room_page");
    pub const READ_THREAD_ARGS: Name = Name::new("talk.form.read_thread_args");
    pub const THREAD_PAGE: Name = Name::new("talk.form.thread_page");
    pub const READ_THREADS_ARGS: Name = Name::new("talk.form.read_threads_args");
    pub const THREADS_READ: Name = Name::new("talk.form.threads_read");
    pub const READ_REPLIES_ARGS: Name = Name::new("talk.form.read_replies_args");
    pub const REPLIES_PAGE: Name = Name::new("talk.form.replies_page");
    pub const READ_TURN_ARGS: Name = Name::new("talk.form.read_turn_args");
    pub const TURN_READ: Name = Name::new("talk.form.turn_read");
    pub const READ_SPAN_ARGS: Name = Name::new("talk.form.read_span_args");
    pub const SPAN_READ: Name = Name::new("talk.form.span_read");
    pub const READ_TURN_FILE_ARGS: Name = Name::new("talk.form.read_turn_file_args");
    pub const TURN_FILE_READ: Name = Name::new("talk.form.turn_file_read");
    pub const TURN_FILE_NAMED: Name = Name::new("talk.form.turn_file_named");
    pub const READ_TURN_MODELS_ARGS: Name = Name::new("talk.form.read_turn_models_args");
    pub const TURN_MODELS: Name = Name::new("talk.form.turn_models");
    pub const NOTHING: Name = Name::new("talk.form.nothing");
    pub const OPEN_ASKS: Name = Name::new("talk.form.open_asks");
    pub const WAKE_ARGS: Name = Name::new("talk.form.wake_args");
    pub const WAKE_LINE: Name = Name::new("talk.form.wake_line");
    pub const PLACE_ASKS_ARGS: Name = Name::new("talk.form.place_asks_args");
    pub const PLACE_ASKS: Name = Name::new("talk.form.place_asks");
    pub const CARRY_ARGS: Name = Name::new("talk.form.carry_args");
    pub const READ_LAST_ACTIVITY_ARGS: Name = Name::new("talk.form.read_last_activity_args");
    pub const LAST_ACTIVITIES: Name = Name::new("talk.form.last_activities");
    pub const SAMPLE: Name = Name::new("talk.form.watch_sample");
    pub const SAMPLED: Name = Name::new("talk.form.watch_sampled");
    pub const RELAY_SAY_ARGS: Name = Name::new("talk.form.relay_say_args");
    pub const RELAY_TURN: Name = Name::new("talk.form.relay_turn");
    pub const RELAY_BIND_ARGS: Name = Name::new("talk.form.relay_bind_args");
    pub const RELAY_BOUND: Name = Name::new("talk.form.relay_bound");
    pub const RELAY_READ_ARGS: Name = Name::new("talk.form.relay_read_args");
    pub const RELAY_MAIL_PAGE: Name = Name::new("talk.form.relay_mail_page");
    pub const CHOICE_ARGS: Name = Name::new("talk.form.choice_args");
    pub const RELAY_PRESS_ARGS: Name = Name::new("talk.form.relay_press_args");
    pub const SECTION_REQUEST: Name = Name::new("board.form.section_request");
    pub const SECTION_ANSWER: Name = Name::new("board.form.section_answer");
    pub const ROOM_STANDING_ASK: Name = Name::new("talk.form.room_standing_ask");
    pub const ROOM_STANDING_ANSWER: Name = Name::new("talk.form.room_standing_answer");
    pub const EDIT_ARGS: Name = Name::new("talk.form.edit_args");
    pub const EDITED: Name = Name::new("talk.form.edited");
    pub const EDIT_HISTORY_ARGS: Name = Name::new("talk.form.edit_history_args");
    pub const EDIT_HISTORY_SEEN: Name = Name::new("talk.form.edit_history_seen");
    pub const EDIT_PURGE_ARGS: Name = Name::new("talk.form.edit_purge_args");
    pub const EDIT_PURGED: Name = Name::new("talk.form.edit_purged");
}

/// Extended input for a bound `talk.turn.job_end`: plain `PostArgs` followed by the four bound ids.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundJobEnd {
    pub post: PostArgs,
    pub order: Id,
    pub request: Id,
    pub result: Id,
    pub report: Id,
}

/// Wire walker form for `talk.turn.job_end`, accepting plain `PostArgs` or `BoundJobEnd` with no
/// extra discriminant bytes on the postcard wire.
#[derive(Clone, Debug, PartialEq, Eq)]
enum JobEndInput {
    Plain(PostArgs),
    Bound(BoundJobEnd),
}

impl Serialize for JobEndInput {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match self {
            JobEndInput::Plain(post) => post.serialize(to),
            JobEndInput::Bound(bound) => bound.serialize(to),
        }
    }
}

impl<'de> Deserialize<'de> for JobEndInput {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if from.is_human_readable() {
            #[derive(Deserialize)]
            #[serde(untagged)]
            enum Text {
                Bound(BoundJobEnd),
                Plain(PostArgs),
            }
            return Ok(match Text::deserialize(from)? {
                Text::Bound(bound) => JobEndInput::Bound(bound),
                Text::Plain(post) => JobEndInput::Plain(post),
            });
        }
        struct JobEndBytes;
        impl<'de> serde::de::Visitor<'de> for JobEndBytes {
            type Value = JobEndInput;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("PostArgs optionally followed by four bound Ids")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<JobEndInput, A::Error> {
                let post: PostArgs = seq
                    .next_element()?
                    .ok_or_else(|| serde::de::Error::invalid_length(0, &self))?;
                let Some(first) = seq.next_element::<u8>().ok().flatten() else {
                    return Ok(JobEndInput::Plain(post));
                };
                let mut tail = Vec::with_capacity(136);
                tail.push(first);
                for i in 1..136 {
                    let byte = seq
                        .next_element::<u8>()?
                        .ok_or_else(|| serde::de::Error::invalid_length(i + 1, &self))?;
                    tail.push(byte);
                }
                if seq.next_element::<u8>().ok().flatten().is_some() {
                    return Err(serde::de::Error::custom(
                        "trailing bytes after bound job_end tail",
                    ));
                }
                let ((order, request, result, report), rest) =
                    postcard::take_from_bytes::<(Id, Id, Id, Id)>(&tail).map_err(|e| {
                        serde::de::Error::custom(format!("invalid bound job_end tail: {e}"))
                    })?;
                if !rest.is_empty() {
                    return Err(serde::de::Error::custom(
                        "trailing bytes after bound job_end tail",
                    ));
                }
                Ok(JobEndInput::Bound(BoundJobEnd {
                    post,
                    order,
                    request,
                    result,
                    report,
                }))
            }
        }
        from.deserialize_tuple(138, JobEndBytes)
    }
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

/// Opt into sequenced segments on the first append. The optional frame follows the old
/// `StreamAppendArgs` bytes. Retrying a frame must repeat both fragments exactly.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamAppendInput {
    pub stream: Id,
    pub text: String,
    #[serde(
        default,
        deserialize_with = "read_tail",
        skip_serializing_if = "Option::is_none"
    )]
    pub frame: Option<StreamFrame>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamFrame {
    pub sequence: u32,
    /// Fragments of one JSON ViewPart. Empty throughout a prose segment.
    #[serde(default)]
    pub view_fragment: String,
    pub end: bool,
}

/// Only complete, validated segments are shown on a framed stream. A reconnect may repeat
/// an append or send an empty keep-alive to recover this preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamSegment {
    pub text: String,
    pub view: Option<ViewPart>,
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
    /// When the stream is ended as idle if no part follows; the last moment there is while
    /// `talk.stream.idle_after` is not set, for a stream that is not ended as idle.
    pub idle_at: Moment,
}

/// The `StreamSeen` prefix followed by the validated preview, if the writer uses frames.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamProgress {
    pub stream: Id,
    pub parts: u32,
    pub bytes: u64,
    pub idle_at: Moment,
    #[serde(
        default,
        deserialize_with = "read_tail",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub segments: Vec<StreamSegment>,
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

/// `talk.room.link_origin`: the home room `room` was born from the turn `origin` (a turn of another room). It is called
/// at the place of the project the room is the home of, and that is the project the origin's thread was turned into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkOriginArgs {
    pub room: Id,
    pub origin: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Linked {
    pub room: Id,
}

/// `talk.reaction.put` and `talk.reaction.take_back`: the caller's own mark on `turn`, or on one message of it. Whose
/// mark it is, is no word of the input: it is the act's proved actor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReactionArgs {
    pub room: Id,
    pub turn: Id,
    /// The message of the turn the mark is on; `None`: the turn as a whole.
    #[serde(default)]
    pub message: Option<Id>,
    /// 1 to 64 printable characters: an emoji, a short word.
    pub mark: String,
}

/// How the caller's mark stands after the act.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reacted {
    /// The caller's mark stands there now.
    pub stands: bool,
    /// This act wrote the entry that says so. `false`: it stood as asked before, and nothing was written.
    pub written: bool,
}

/// `talk.edit`: new words for one message of `turn`. Who edits it is no word of the input: it is the act's proved
/// actor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditArgs {
    pub turn: Id,
    /// The message's place among the turn's, from 0; `None`: the first.
    #[serde(default)]
    pub message_index: Option<u32>,
    pub text: String,
}

/// The edit as it is kept: the version the new words are, from 1 (the posted words are version 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edited {
    pub turn: Id,
    pub message_index: u32,
    pub version: u32,
    pub edited_at: Moment,
}

/// `talk.edit.history`: the versions of the words of one message of `turn`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditHistoryArgs {
    pub turn: Id,
    /// As in [`EditArgs`].
    #[serde(default)]
    pub message_index: Option<u32>,
}

/// One version of a message's words. Version 0 is what was posted: its editor is the turn's author, and its moment
/// the turn's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditVersionSeen {
    pub version: u32,
    pub text: String,
    pub editor: Id,
    pub edited_at: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditHistorySeen {
    pub turn: Id,
    pub message_index: u32,
    /// The words that stand, as `talk.read.turn` gives them: the last version's.
    pub current_text: String,
    /// An Owner purged the versions before the first one here.
    pub history_purged: bool,
    /// The oldest first.
    pub versions: Vec<EditVersionSeen>,
}

/// `talk.edit.purge`: every version of a message's words but the one that stands is dropped for good.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditPurgeArgs {
    pub turn: Id,
    /// As in [`EditArgs`].
    #[serde(default)]
    pub message_index: Option<u32>,
}

/// `talk.edit.purge`: the message and the version the Owner kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditPurged {
    pub turn: Id,
    pub message_index: u32,
    /// The version that stands, which the purge kept.
    pub version: u32,
}

/// One mark that stands on a turn or on a message: one mark, however many put it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReactionSeen {
    pub mark: String,
    /// Who put it, each once, in the order they did.
    pub by: Vec<ReactorSeen>,
}

/// Who put a mark: the person's id (as an author's is given), or the address at the platform it was put on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReactorSeen {
    pub reactor: Reactor,
    /// The name People shows for the person now. `None`: somebody at a platform (their address says who), or a person
    /// whose own row this reader is not shown (the id alone says who, as it does for an author).
    pub name: Option<String>,
}

/// A form of a turn or a message whose last field is its standing marks, `reactions`. The bytes always hold the field
/// (a form's bytes are its fields in order). JSON leaves it out where no mark stands, so a turn nobody marked reads
/// as it did before there were marks.
macro_rules! with_reactions {
    ($form:ident: $($field:ident),+) => {
        impl Serialize for $form {
            fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
                use serde::ser::SerializeStruct;
                let $form { $($field,)+ reactions } = self;
                let given = !to.is_human_readable() || !reactions.is_empty();
                let fields = [$(stringify!($field)),+].len() + usize::from(given);
                let mut form = to.serialize_struct(stringify!($form), fields)?;
                $(form.serialize_field(stringify!($field), $field)?;)+
                if given {
                    form.serialize_field("reactions", reactions)?;
                }
                form.end()
            }
        }
    };
}
with_reactions!(MessageSeen: message, row, text);
with_reactions!(TurnSeen: turn, row, messages, end, answered);
with_reactions!(MessageHeader: order, bytes, shown, text);

/// A message as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MessageSeen {
    pub message: Id,
    pub row: Message,
    /// `None`: the reader's view does not give the text.
    pub text: Option<String>,
    /// The marks that stand on this message, the first put first.
    #[serde(default)]
    pub reactions: Vec<ReactionSeen>,
}

/// A turn as a read gives it: its row and its messages in order.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct TurnSeen {
    pub turn: Id,
    pub row: Turn,
    pub messages: Vec<MessageSeen>,
    /// The end on its last message.
    pub end: End,
    /// The room ask this turn answers, only when both the message and its turn are shown.
    #[serde(default)]
    pub answered: Option<AnsweredLink>,
    /// The marks that stand on the turn as a whole, the first put first; one put on a message stands on that message.
    #[serde(default)]
    pub reactions: Vec<ReactionSeen>,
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
/// `None`: 256. `after`: go on from that turn (the value a read gave, or a turn's id). `limit`: the turns as
/// headers ([`TurnHeader`]), each message's body cut to that many bytes, 0 its first line alone; `None`: the turns
/// whole, every body in full, as every read had before it could choose. These bytes, as every
/// caller from before `exchange` sends them, are a whole [`ReadRoomInput`] that does not ask for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadRoomArgs {
    pub room: Id,
    pub after: Option<RoomFrom>,
    pub rows: Option<u32>,
    #[serde(default)]
    pub order: Option<RoomOrder>,
    #[serde(default)]
    pub limit: Option<BodyLimit>,
}

/// `talk.read.room`'s arguments as the door and the body read them: [`ReadRoomArgs`], then
/// optional projections of complete framed turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct ReadRoomInput {
    pub room: Id,
    pub after: Option<RoomFrom>,
    pub rows: Option<u32>,
    #[serde(default)]
    pub order: Option<RoomOrder>,
    #[serde(default)]
    pub limit: Option<BodyLimit>,
    /// Include the exchange of each framed turn as shown. Headers never carry exchanges.
    #[serde(default, deserialize_with = "read_asked")]
    pub exchange: bool,
    /// Show only speech and images in framed turns, before cutting headers. `talk.read.turn`
    /// still gives the full turn, including the tools.
    #[serde(default, deserialize_with = "read_asked")]
    pub speech_only: bool,
    /// Page the trunk alone and summarize visible replies to the roots on this page.
    #[serde(default, deserialize_with = "read_asked")]
    pub roots_only: bool,
}

impl Serialize for ReadRoomInput {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        // In postcard only a suffix can be omitted.
        let speech_only = self.speech_only || (!to.is_human_readable() && self.roots_only);
        let exchange = self.exchange || (!to.is_human_readable() && speech_only);
        let fields =
            5 + usize::from(exchange) + usize::from(speech_only) + usize::from(self.roots_only);
        let mut args = to.serialize_struct("ReadRoomInput", fields)?;
        args.serialize_field("room", &self.room)?;
        args.serialize_field("after", &self.after)?;
        args.serialize_field("rows", &self.rows)?;
        args.serialize_field("order", &self.order)?;
        args.serialize_field("limit", &self.limit)?;
        if exchange {
            args.serialize_field("exchange", &self.exchange)?;
        }
        if speech_only {
            args.serialize_field("speech_only", &self.speech_only)?;
        }
        if self.roots_only {
            args.serialize_field("roots_only", &self.roots_only)?;
        }
        args.end()
    }
}

/// Text asks for an option, so the door's schema lists the field as one a call may leave out; bytes
/// that end before it leave it out too.
fn read_asked<'de, D: serde::Deserializer<'de>>(from: D) -> Result<bool, D::Error> {
    if from.is_human_readable() {
        return Ok(Option::deserialize(from)?.unwrap_or_default());
    }
    read_tail(from)
}

/// The most bytes of each message's body a read of a room gives; 0: headers alone (each message's first line).
/// In the bytes a plain number; in JSON a whole number, and what it does is said where the field is (its schema's
/// description, which the seat's tool carries).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BodyLimit(pub u64);

const BODY_LIMIT_SAYS: &str = "a whole number: the most bytes of each message's body the read gives (absent: every turn \
    whole, every body in full). With it the turns come as headers (`turn_headers`), no body: per turn `room` and `turn` \
    (its id, the two fields talk_read_turn takes), `at`, `seat` (who wrote it: the speaker), `follows` (the id of the \
    turn it follows), `answered` (the message, turn and author of its room ask) and `end`, \
    and per message `order`, `bytes` (its body's whole length) and `text`, which shows \
    `shown` of those bytes: with 0 (HEADERS ALONE) its first line, at most its first 60 characters, above 0 its body \
    cut to at most that many bytes. On a turn or a message with standing marks, `reactions` gives each and who put \
    it. A turn that sits in a thread, answers a message or addresses people has all three of \
    `thread` (the id of the turn the thread hangs on), `answers` (the message's id) and \
    `addressed_to` (the people's ids); any other turn has none of them. \
    The field `order` gives the read's order: OldestFirst (absent: the default) or \
    NewestFirst (the newest turn first; `after` then pages toward older turns). FOR A LONG ROOM read headers first \
    (limit 0, order NewestFirst; `after`, the value to hand in as after to read on toward older turns, and `more` \
    stand first in the answer, before the rows), then one turn in full with talk_read_turn, \
    args {\"room\": <the header's room>, \"turn\": <the header's turn>}, both fields required. The answer's \
    `output.head` is the room's head on this machine (its newest turn, the one a new post follows): talk_read_turn \
    {\"room\": <the room>, \"turn\": <head>} gives it whole, and its `row.follows` names the turn before it, so the room \
    is walked back one turn at a time by talk_read_turn and follows. rows 0 reads nothing and is refused: for headers \
    alone give limit 0";

impl Serialize for BodyLimit {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(to)
    }
}

impl<'de> Deserialize<'de> for BodyLimit {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<BodyLimit, D::Error> {
        use serde::de::{Unexpected, Visitor};
        struct Whole;
        impl Visitor<'_> for Whole {
            type Value = BodyLimit;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(BODY_LIMIT_SAYS)
            }
            fn visit_u64<E: serde::de::Error>(self, n: u64) -> Result<BodyLimit, E> {
                Ok(BodyLimit(n))
            }
            fn visit_i64<E: serde::de::Error>(self, n: i64) -> Result<BodyLimit, E> {
                u64::try_from(n)
                    .map(BodyLimit)
                    .map_err(|_| E::invalid_value(Unexpected::Signed(n), &self))
            }
        }
        if from.is_human_readable() {
            return from.deserialize_any(Whole);
        }
        u64::deserialize(from).map(BodyLimit)
    }
}

forms_talk::turn_header_form!(TurnHeader: room, turn, at, seat, end, messages, follows);

/// A turn as a read of a room with `limit` gives it: where it stands and what it holds, its bodies cut.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(remote = "Self")]
pub struct TurnHeader {
    /// The room and the turn, as `talk.read.turn` takes them: hand both to it to read the turn whole.
    pub room: Id,
    pub turn: Id,
    pub at: Moment,
    /// Who wrote it: the turn's author.
    pub seat: Id,
    /// The end on its last message.
    pub end: End,
    pub messages: Vec<MessageHeader>,
    /// The turn it follows (`None`: the room's first turn, or one the reader is not shown): read it with
    /// `talk.read.turn` to walk the room back one turn at a time.
    pub follows: Option<Id>,
    /// Its room ask, if shown, even when the ask is not on this page.
    #[serde(default)]
    pub answered: Option<AnsweredLink>,
    /// The turn's standing marks, whole, whatever the `limit`: as [`TurnSeen::reactions`].
    #[serde(default)]
    pub reactions: Vec<ReactionSeen>,
    /// The trunk turn whose thread it sits in, the message it answers and the people it addresses: each as the turn's
    /// row says it to the same reader ([`Turn::thread`], [`Turn::answers`], [`Turn::addressed_to`]). JSON leaves out all
    /// three where the turn says none of them.
    #[serde(default)]
    pub thread: Option<Id>,
    #[serde(default)]
    pub answers: Option<Id>,
    #[serde(default)]
    pub addressed_to: Vec<Id>,
}

/// The most characters of a message's first line a header with `limit` 0 shows: a header stays small whatever the
/// line (a body of one long line is its first line).
pub const HEADER_CHARS: usize = 60;

/// A message as a header gives it: its place in the turn, its body's whole length, and as much of the body as asked.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MessageHeader {
    pub order: u32,
    /// The body's whole length in bytes. `None` (here and below): the reader's view does not give the text.
    pub bytes: Option<u64>,
    /// How many of those bytes `text` shows; fewer than `bytes`: the body is cut.
    pub shown: Option<u64>,
    /// With `limit` 0 the body's first line, at most [`HEADER_CHARS`] characters of it; above 0 the body up to
    /// `limit` bytes, cut between characters.
    pub text: Option<String>,
    /// The message's standing marks, whole, whatever the `limit`: as [`MessageSeen::reactions`].
    #[serde(default)]
    pub reactions: Vec<ReactionSeen>,
}

impl MessageHeader {
    /// The header of `m` as a read with `limit` serves it, with its marks handed in.
    fn of(m: &MessageSeen, limit: BodyLimit, reactions: Vec<ReactionSeen>) -> MessageHeader {
        let text = m.text.as_deref().map(|body| {
            if limit.0 == 0 {
                first_chars(first_line(body), HEADER_CHARS)
            } else {
                cut_to(body, limit.0)
            }
        });
        MessageHeader {
            order: m.row.order,
            bytes: m.text.as_ref().map(|t| t.len() as u64),
            shown: text.map(|t| t.len() as u64),
            text: text.map(str::to_string),
            reactions,
        }
    }
}

impl TurnHeader {
    /// The header of `turn` as a read with `limit` serves it.
    pub fn of(turn: &TurnSeen, limit: BodyLimit) -> TurnHeader {
        let message = |m: &MessageSeen| MessageHeader::of(m, limit, m.reactions.clone());
        TurnHeader {
            room: turn.row.room,
            turn: turn.turn,
            at: turn.row.at,
            seat: turn.row.author,
            end: turn.end,
            messages: turn.messages.iter().map(message).collect(),
            follows: turn.row.follows,
            answered: turn.answered,
            reactions: turn.reactions.clone(),
            thread: turn.row.thread,
            answers: turn.row.answers,
            addressed_to: turn.row.addressed_to.clone(),
        }
    }

    /// [`TurnHeader::of`] for a page that is done with its turns: the marks and the people addressed are moved, not
    /// cloned.
    pub(crate) fn from_seen(turn: TurnSeen, limit: BodyLimit) -> TurnHeader {
        let message = |mut m: MessageSeen| {
            let reactions = std::mem::take(&mut m.reactions);
            MessageHeader::of(&m, limit, reactions)
        };
        TurnHeader {
            room: turn.row.room,
            turn: turn.turn,
            at: turn.row.at,
            seat: turn.row.author,
            end: turn.end,
            messages: turn.messages.into_iter().map(message).collect(),
            follows: turn.row.follows,
            answered: turn.answered,
            reactions: turn.reactions,
            thread: turn.row.thread,
            answers: turn.row.answers,
            addressed_to: turn.row.addressed_to,
        }
    }
}

/// The text up to its first line's end (no `\n`, no `\r` before it).
fn first_line(text: &str) -> &str {
    text.split_once('\n')
        .map_or(text, |(line, _)| line)
        .trim_end_matches('\r')
}

/// The text's first `chars` characters at most.
fn first_chars(text: &str, chars: usize) -> &str {
    text.char_indices()
        .nth(chars)
        .map_or(text, |(end, _)| &text[..end])
}

/// The text's first `limit` bytes at most, cut between characters.
fn cut_to(text: &str, limit: u64) -> &str {
    let mut end = usize::try_from(limit).unwrap_or(usize::MAX).min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// A page of a room. In the bytes its fields stand in the order written here. In JSON (the door's text, what a seat's
/// tool shows) where to read on stands FIRST, before the rows, so a result a harness cuts still shows it: `after` (the
/// value to hand in as `after` to read on: `read_on` again), `more` (whether more follows: `next_after` is there),
/// `head`, `next_after`, `read_on`, then the rows: `turn_headers` (a read with `limit`; left out when there are none)
/// and `turns`. The names are in the order of their letters, so a writer that sorts the fields of an object (the door
/// does) keeps that order.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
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
    /// The page's turns as headers, when the read named a `limit` (`turns` is then empty).
    #[serde(default)]
    pub turn_headers: Vec<TurnHeader>,
}

impl Serialize for RoomPage {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        if !to.is_human_readable() {
            let mut page = to.serialize_struct("RoomPage", 5)?;
            page.serialize_field("turns", &self.turns)?;
            page.serialize_field("next_after", &self.next_after)?;
            page.serialize_field("head", &self.head)?;
            page.serialize_field("read_on", &self.read_on)?;
            page.serialize_field("turn_headers", &self.turn_headers)?;
            return page.end();
        }
        PageText {
            page: self,
            turns: &self.turns,
        }
        .serialize(to)
    }
}

/// A page's text, its turns written as `turns` writes them.
struct PageText<'a, T> {
    page: &'a RoomPage,
    turns: &'a [T],
}

impl<T: Serialize> Serialize for PageText<'_, T> {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let headers = !self.page.turn_headers.is_empty();
        let mut page = to.serialize_struct("RoomPage", 6 + usize::from(headers))?;
        page.serialize_field("after", &self.page.read_on)?;
        page.serialize_field("head", &self.page.head)?;
        page.serialize_field("more", &self.page.next_after.is_some())?;
        page.serialize_field("next_after", &self.page.next_after)?;
        page.serialize_field("read_on", &self.page.read_on)?;
        if headers {
            page.serialize_field("turn_headers", &self.page.turn_headers)?;
        } else {
            page.skip_field("turn_headers")?;
        }
        page.serialize_field("turns", self.turns)?;
        page.end()
    }
}

/// The line `talk.relay.say` writes above the words it carries.
pub const CARRIED_WORDS: &str = "Words carried from the Owner (not signed by the Owner):";

/// Whether a turn opens with that line, as far as `start`, its first message, shows it: a header
/// cuts its text and a small `talk.message.split_at` splits it. Anyone can type the line, so it
/// proves no word the Owner's; a turn without it is no carried word.
pub(crate) fn opens_carried(start: Option<&str>) -> bool {
    start.is_some_and(|text| {
        !text.is_empty() && (text.starts_with(CARRIED_WORDS) || CARRIED_WORDS.starts_with(text))
    })
}

/// A turn of a page's text, with its exchange when it is a framed turn and the read asked.
struct TurnText<'a> {
    turn: &'a TurnSeen,
    exchange: Option<&'a [ExchangeRun; 2]>,
}

impl Serialize for TurnText<'_> {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let has_reactions = !self.turn.reactions.is_empty();
        let has_exchange = self.exchange.is_some();
        let fields = 5 + usize::from(has_reactions) + usize::from(has_exchange);
        let mut out = to.serialize_struct("TurnText", fields)?;
        out.serialize_field("turn", &self.turn.turn)?;
        out.serialize_field("row", &self.turn.row)?;
        out.serialize_field("messages", &self.turn.messages)?;
        out.serialize_field("end", &self.turn.end)?;
        out.serialize_field("answered", &self.turn.answered)?;
        if has_reactions {
            out.serialize_field("reactions", &self.turn.reactions)?;
        }
        if let Some(exchange) = self.exchange {
            out.serialize_field("exchange", exchange)?;
        }
        out.end()
    }
}

struct TurnsWithExchanges<'a> {
    turns: &'a [TurnSeen],
    exchanges: &'a [TurnExchange],
}

impl Serialize for TurnsWithExchanges<'_> {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let mut seq = to.serialize_seq(Some(self.turns.len()))?;
        let mut exchanges = self.exchanges.iter().peekable();
        for turn in self.turns {
            let exchange = exchanges
                .next_if(|e| e.turn == turn.turn)
                .map(|e| &e.exchange);
            seq.serialize_element(&TurnText { turn, exchange })?;
        }
        seq.end()
    }
}

fn serialize_page_json<S: serde::Serializer>(
    page: &RoomPageWithSources,
    turn_files: Option<&[TurnFiles]>,
    thread_summaries: &[RootThreadSummary],
    to: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeStruct;
    let headers = !page.page.turn_headers.is_empty();
    let fields = 7
        + usize::from(headers)
        + usize::from(turn_files.is_some())
        + usize::from(!thread_summaries.is_empty());
    let mut out = to.serialize_struct("RoomPage", fields)?;
    out.serialize_field("after", &page.page.read_on)?;
    out.serialize_field("head", &page.page.head)?;
    out.serialize_field("more", &page.page.next_after.is_some())?;
    out.serialize_field("next_after", &page.page.next_after)?;
    out.serialize_field("read_on", &page.page.read_on)?;
    if headers {
        out.serialize_field("turn_headers", &page.page.turn_headers)?;
    } else {
        out.skip_field("turn_headers")?;
    }
    if page.exchanges.is_empty() {
        out.serialize_field("turns", &page.page.turns)?;
    } else {
        out.serialize_field(
            "turns",
            &TurnsWithExchanges {
                turns: &page.page.turns,
                exchanges: &page.exchanges,
            },
        )?;
    }
    out.serialize_field("word_sources", &page.word_sources)?;
    if let Some(files) = turn_files {
        out.serialize_field("turn_files", files)?;
    }
    if !thread_summaries.is_empty() {
        out.serialize_field("thread_summaries", thread_summaries)?;
    }
    out.end()
}

/// A turn on this page that carries the Owner's words for the reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordSource {
    pub turn: Id,
    /// Carried in from his phone by the relay that signed the turn; else he signed it himself.
    pub relayed: bool,
}

/// A framed turn on this page and its exchange, projected from the messages shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnExchange {
    pub turn: Id,
    pub exchange: [ExchangeRun; 2],
}

/// The registered room answer. Its postcard prefix is exactly `RoomPage`, which old
/// callers can still construct and read. In JSON `word_sources` sits beside `turns`, and
/// each exchange on its own turn, as `exchange`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomPageWithSources {
    pub page: RoomPage,
    pub word_sources: Vec<WordSource>,
    /// The page's framed turns, in its order, when the read asked for their exchanges.
    /// With none the answer is, byte for byte, what it was before a read could ask.
    pub exchanges: Vec<TurnExchange>,
}

impl Serialize for RoomPageWithSources {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if !to.is_human_readable() {
            let unasked = (&self.page, &self.word_sources);
            if self.exchanges.is_empty() {
                return unasked.serialize(to);
            }
            return (unasked, &self.exchanges).serialize(to);
        }
        serialize_page_json(self, None, &[], to)
    }
}

/// A page's text as it is read: every field by its name, for the door's schema walker.
#[derive(Deserialize)]
struct PageFields {
    turns: Vec<TurnFields>,
    next_after: Option<RoomAfter>,
    head: Option<Id>,
    #[serde(default)]
    read_on: Option<RoomAfter>,
    #[serde(default)]
    turn_headers: Vec<TurnHeader>,
    #[serde(default)]
    word_sources: Vec<WordSource>,
    #[serde(default)]
    turn_files: Vec<TurnFiles>,
    #[serde(default)]
    thread_summaries: Vec<RootThreadSummary>,
}

/// A turn of that text: the fields of a [`TurnSeen`], then its exchange.
#[derive(Deserialize)]
struct TurnFields {
    turn: Id,
    row: Turn,
    messages: Vec<MessageSeen>,
    end: End,
    #[serde(default)]
    answered: Option<AnsweredLink>,
    #[serde(default)]
    reactions: Vec<ReactionSeen>,
    #[serde(default)]
    exchange: Option<[ExchangeRun; 2]>,
}

impl PageFields {
    /// The answer with each exchange taken off its turn, as the bytes hold it.
    fn apart(self) -> RoomPageWithFiles {
        let mut turns = Vec::with_capacity(self.turns.len());
        let mut exchanges = Vec::new();
        for seen in self.turns {
            let turn = seen.turn;
            exchanges.extend(
                seen.exchange
                    .map(|exchange| TurnExchange { turn, exchange }),
            );
            turns.push(TurnSeen {
                turn,
                row: seen.row,
                messages: seen.messages,
                end: seen.end,
                answered: seen.answered,
                reactions: seen.reactions,
            });
        }
        RoomPageWithFiles {
            page: RoomPageWithSources {
                page: RoomPage {
                    turns,
                    next_after: self.next_after,
                    head: self.head,
                    read_on: self.read_on,
                    turn_headers: self.turn_headers,
                },
                word_sources: self.word_sources,
                exchanges,
            },
            turn_files: self.turn_files,
            thread_summaries: self.thread_summaries,
        }
    }
}

impl<'de> Deserialize<'de> for RoomPageWithSources {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        RoomPageWithFiles::deserialize(from).map(|read| read.page)
    }
}

// TurnFiles is nested in a vector: appending fields inside each element would eat the
// next turn's bytes. Keep the old vector intact and put presentations after the whole page.
struct Parts<'a> {
    files: &'a [TurnFiles],
    // read_parts always tries to read a second vector. Only at EOF can it be omitted.
    followed: bool,
}

impl Serialize for Parts<'_> {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        serialize_parts(self.files, self.followed, to)
    }
}

fn write_parts<S: serde::Serializer>(parts: &[TurnFiles], to: S) -> Result<S::Ok, S::Error> {
    serialize_parts(parts, false, to)
}

fn serialize_parts<S: serde::Serializer>(
    parts: &[TurnFiles],
    followed: bool,
    to: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeSeq;
    if to.is_human_readable() {
        return parts.serialize(to);
    }
    struct FilesSeq<'a>(&'a [TurnFiles]);
    impl Serialize for FilesSeq<'_> {
        fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
            let mut seq = to.serialize_seq(Some(self.0.len()))?;
            for p in self.0 {
                seq.serialize_element(&(p.turn, &p.parts))?;
            }
            seq.end()
        }
    }
    struct RichSeq<'a>(&'a [TurnFiles], usize);
    impl Serialize for RichSeq<'_> {
        fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
            let mut seq = to.serialize_seq(Some(self.1))?;
            for p in self.0 {
                if !p.views.is_empty() || !p.comments.is_empty() {
                    seq.serialize_element(&(p.turn, &p.views, &p.comments))?;
                }
            }
            seq.end()
        }
    }
    let rich_count = parts
        .iter()
        .filter(|p| !p.views.is_empty() || !p.comments.is_empty())
        .count();
    if rich_count == 0 && !followed {
        FilesSeq(parts).serialize(to)
    } else {
        (FilesSeq(parts), RichSeq(parts, rich_count)).serialize(to)
    }
}

fn read_parts<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<TurnFiles>, D::Error> {
    use crate::turn_files::{CommentSeen, FilePartSeen, ViewSeen};
    if from.is_human_readable() {
        return Vec::deserialize(from);
    }
    #[derive(Deserialize)]
    struct Wire {
        #[serde(deserialize_with = "read_tail")]
        files: Vec<(Id, Vec<FilePartSeen>)>,
        #[serde(deserialize_with = "read_tail")]
        rich: Vec<(Id, Vec<ViewSeen>, Vec<CommentSeen>)>,
    }
    let Wire { files, rich } = Wire::deserialize(from)?;
    let mut rich = rich.into_iter().peekable();
    let mut parts = Vec::with_capacity(files.len());
    for (turn, files) in files {
        let (_, views, comments) = rich
            .next_if(|p| p.0 == turn)
            .unwrap_or_else(|| (turn, Vec::new(), Vec::new()));
        parts.push(TurnFiles {
            turn,
            parts: files,
            views,
            comments,
        });
    }
    if rich.next().is_some() {
        return Err(serde::de::Error::custom("expected views in turn order"));
    }
    Ok(parts)
}

/// Replies visible to this reader under one root on a room page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootThreadSummary {
    pub root_turn: Id,
    pub reply_count: u32,
    pub latest_reply_at: Moment,
    /// Up to eight distinct speakers, in order of first visible reply.
    pub participants: Vec<Id>,
}

/// What `talk.read.room` answers: the page and optional tails, whole or as headers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomPageWithFiles {
    pub page: RoomPageWithSources,
    /// The files of the page's turns that hold one, in its order.
    pub turn_files: Vec<TurnFiles>,
    /// On roots-only reads, roots with at least one visible reply, in page order.
    pub thread_summaries: Vec<RootThreadSummary>,
}

impl Serialize for RoomPageWithFiles {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let Self {
            page,
            turn_files,
            thread_summaries,
        } = self;
        let followed = !thread_summaries.is_empty();
        if turn_files.is_empty() && !followed {
            return page.serialize(to);
        }
        if !to.is_human_readable() {
            let parts = Parts {
                files: turn_files,
                followed,
            };
            let with_files = (&page.page, &page.word_sources, &page.exchanges, parts);
            return if followed {
                (with_files, thread_summaries).serialize(to)
            } else {
                with_files.serialize(to)
            };
        }
        let files = (!turn_files.is_empty()).then_some(turn_files.as_slice());
        serialize_page_json(page, files, thread_summaries, to)
    }
}

impl<'de> Deserialize<'de> for RoomPageWithFiles {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Wire {
            page: RoomPage,
            #[serde(deserialize_with = "read_tail")]
            word_sources: Vec<WordSource>,
            #[serde(deserialize_with = "read_tail")]
            exchanges: Vec<TurnExchange>,
            #[serde(deserialize_with = "read_parts")]
            turn_files: Vec<TurnFiles>,
            #[serde(default, deserialize_with = "read_tail")]
            thread_summaries: Vec<RootThreadSummary>,
        }
        let answer = if from.is_human_readable() {
            PageFields::deserialize(from)?.apart()
        } else {
            let Wire {
                page,
                word_sources,
                exchanges,
                turn_files,
                thread_summaries,
            } = Wire::deserialize(from)?;
            Self {
                page: RoomPageWithSources {
                    page,
                    word_sources,
                    exchanges,
                },
                turn_files,
                thread_summaries,
            }
        };
        let read = &answer.page;
        let page = &read.page;
        // Each turn shown, whole or as a header, with the start of its text as far as it is shown.
        let whole = page.turns.iter().map(|t| {
            let start = t.messages.first().and_then(|m| m.text.as_deref());
            (t.turn, start)
        });
        let headers = page.turn_headers.iter().map(|h| {
            let start = h.messages.first().and_then(|m| m.text.as_deref());
            (h.turn, start)
        });
        let mut shown = whole.chain(headers);
        let mut roots = shown.clone();
        for summary in &answer.thread_summaries {
            if !roots.any(|(turn, _)| turn == summary.root_turn) {
                return Err(serde::de::Error::custom(
                    "expected thread summaries of distinct turns in page order",
                ));
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        for source in &read.word_sources {
            let told = shown.find(|(turn, _)| *turn == source.turn);
            // No page tells a turn as carried that does not itself say so, the Owner's own least.
            let fits = told.is_some_and(|(_, start)| !source.relayed || opens_carried(start));
            if !fits || !seen.insert(source.turn) {
                return Err(serde::de::Error::custom(
                    "expected distinct word sources in page order, relayed only where carried",
                ));
            }
        }
        let mut turns = page.turns.iter();
        if !read
            .exchanges
            .iter()
            .all(|e| turns.any(|t| t.turn == e.turn))
        {
            return Err(serde::de::Error::custom(
                "expected exchanges of distinct turns in page order",
            ));
        }
        Ok(answer)
    }
}

/// Postcard does not apply `serde(default)` at EOF. Ask for one trailing field:
/// its slice reader gives no size hint for a tuple with fewer bytes left than
/// fields. For one field that is exactly zero bytes. Even one byte present must
/// decode as a complete field, never a partial attribution.
pub(crate) fn read_tail<'de, D, T>(from: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    if from.is_human_readable() {
        return T::deserialize(from);
    }
    struct Tail<T>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de> + Default> serde::de::Visitor<'de> for Tail<T> {
        type Value = T;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("trailing attribution")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> Result<Self::Value, A::Error> {
            if seq.size_hint().is_none() {
                return Ok(T::default());
            }
            seq.next_element()?
                .ok_or_else(|| serde::de::Error::missing_field("attribution"))
        }
    }
    from.deserialize_tuple(1, Tail(std::marker::PhantomData))
}

/// `talk.read.thread` defaults to replies under the trunk turn `thread`, oldest first, without
/// the root. Use [`ReadThreadInput::newest_first`] to start at the newest reply instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadThreadArgs {
    pub room: Id,
    pub thread: Id,
    pub after: Option<Id>,
    pub rows: Option<u32>,
}

/// [`ReadThreadArgs`] with optional `include_answers` and `order`. In `NewestFirst` order,
/// `after` names a turn to continue strictly before, by `(at, turn_id)`. The visible root
/// comes last. Use [`Self::next_page`] to keep the same order and answer selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct ReadThreadInput {
    pub room: Id,
    pub thread: Id,
    pub after: Option<Id>,
    pub rows: Option<u32>,
    /// Include out-of-thread/trunk answers that answer messages of this thread (root and
    /// visible replies) alongside in-thread replies, merged in monotonic `(at, turn_id)` order.
    #[serde(default, deserialize_with = "read_asked")]
    pub include_answers: bool,
    /// OldestFirst (default) pages replies forward. NewestFirst pages back through the visible root.
    #[serde(default, deserialize_with = "read_tail")]
    pub order: Option<RoomOrder>,
}

impl ReadThreadInput {
    /// Open the newest `rows` turns of a thread in one read, newest first.
    pub fn newest_first(room: Id, thread: Id, rows: u32) -> Self {
        Self {
            room,
            thread,
            after: None,
            rows: Some(rows),
            include_answers: false,
            order: Some(RoomOrder::NewestFirst),
        }
    }

    /// Continue from this page, or stop rather than restart when there is no cursor.
    pub fn next_page(self, page: &ThreadPage) -> Option<Self> {
        Some(Self {
            after: Some(page.next_after?),
            ..self
        })
    }
}

impl From<ReadThreadArgs> for ReadThreadInput {
    fn from(args: ReadThreadArgs) -> Self {
        Self {
            room: args.room,
            thread: args.thread,
            after: args.after,
            rows: args.rows,
            include_answers: false,
            order: None,
        }
    }
}

impl Serialize for ReadThreadInput {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let has_order = self.order.is_some();
        let has_include = self.include_answers || has_order || to.is_human_readable();
        let fields = 4 + usize::from(has_include) + usize::from(has_order);
        let mut args = to.serialize_struct("ReadThreadInput", fields)?;
        args.serialize_field("room", &self.room)?;
        args.serialize_field("thread", &self.thread)?;
        args.serialize_field("after", &self.after)?;
        args.serialize_field("rows", &self.rows)?;
        if has_include {
            args.serialize_field("include_answers", &self.include_answers)?;
        }
        if has_order {
            args.serialize_field("order", &self.order)?;
        }
        args.end()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadPage {
    pub turns: Vec<TurnSeen>,
    /// The last turn on this page if more follow in the requested order. Pass it as `after`
    /// for the next page (older turns in `NewestFirst`). `None` means stop.
    pub next_after: Option<Id>,
    /// Total visible turns across all pages of this read. In `NewestFirst` the visible root
    /// counts as the final row: 300 visible replies plus the visible root give `count == 301`.
    pub count: u64,
    /// When the newest visible turn in the whole list was written.
    pub last_at: Option<Moment>,
    /// The thread's last turn is no older than `talk.thread.fresh_for`: the thread shows as live.
    pub live: bool,
    /// The files of the turns above that hold one, in their order; with none the answer is what it was before files.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "write_parts",
        deserialize_with = "read_parts"
    )]
    pub turn_files: Vec<TurnFiles>,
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
    /// The files of the turns above that hold one, in their order; with none the answer is what it was before files.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "write_parts",
        deserialize_with = "read_parts"
    )]
    pub turn_files: Vec<TurnFiles>,
}

/// `None`: no such turn in the reader's view (not there and out of reach read the same).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnRead {
    pub turn: Option<TurnSeen>,
    /// Only the reader's complete, framed messages. The signed writer is still `turn.row.author`.
    #[serde(default)]
    pub exchange: Option<[ExchangeRun; 2]>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangeRun {
    pub role: ExchangeRole,
    pub parts: Vec<ExchangePart>,
}

/// Recorded speech, not authority. In particular the counterparty has no claimed person id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExchangeRole {
    External,
    Lead,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExchangeKind {
    Text,
    ToolCall,
    ToolResult,
    ImageRef,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ExchangePart {
    pub kind: ExchangeKind,
    pub payload: String,
    pub call_id: Option<String>,
    pub name: Option<String>,
}

// Postcard needs both option tags, even where JSON leaves the fields out.
impl Serialize for ExchangePart {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let binary = !to.is_human_readable();
        let id = binary || self.call_id.is_some();
        let name = binary || self.name.is_some();
        let fields = 2 + usize::from(id) + usize::from(name);
        let mut part = to.serialize_struct("ExchangePart", fields)?;
        part.serialize_field("kind", &self.kind)?;
        part.serialize_field("payload", &self.payload)?;
        if id {
            part.serialize_field("call_id", &self.call_id)?;
        }
        if name {
            part.serialize_field("name", &self.name)?;
        }
        part.end()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpanRead {
    pub turns: Vec<TurnSeen>,
    /// The files of the turns above that hold one, in their order; with none the answer is what it was before files.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "write_parts",
        deserialize_with = "read_parts"
    )]
    pub turn_files: Vec<TurnFiles>,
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

/// `talk.wake.read` and `talk.wake.take`: what is due at the frame's ONE place for the lead of `room`. `page`: the
/// turns one page of the room's read takes (`None`: 64). `expect_entry`: raw expected model-entry selector on take.
/// `filter`: the lane's gate and the turns its host admits ([`WakeFilter`]); `None` wakes on every turn, as before. The
/// filter is not one of the form's fields: it travels as its own tagged extension (`placed::GATE_TAG`) after them, so a
/// call without one has the very bytes it had before the filter existed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeArgs {
    pub room: Id,
    pub lead: Id,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default, deserialize_with = "read_wake_tail")]
    pub expect_entry: Option<String>,
    #[serde(skip)]
    pub filter: Option<WakeFilter>,
}

/// Which turns of the room wake a gated lane. A lead seated in many rooms wakes at once on the turns meant for it and
/// is pinged ([`WakePing`]) about the others, which its host hands to the lead's decision model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WakeGate {
    /// A turn that addresses the lead, answers a message of the lead's own, or is a job's end; a turn the host admits.
    Mentions,
    /// As [`WakeGate::Mentions`], and the Owner's words that address nobody: the lane of a room whose project the lead
    /// leads (its host read `project.read_seats`).
    MentionsAndOwner,
}

/// A gated lane's filter: its gate, and the turns of earlier pings the lead's decision model chose to wake on. An
/// admitted turn wakes as any other (it is still a turn not of the lead, complete and not taken); an id of no such
/// turn admits nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeFilter {
    pub gate: WakeGate,
    #[serde(default)]
    pub admit: Vec<Id>,
}

/// The most admitted turn ids a [`WakeFilter`] may carry (M-5).
pub const WAKE_ADMIT_MAX: usize = 64;

/// The most pings one wake answer carries: the newest ones.
pub const WAKE_PINGS_MAX: usize = 16;

/// A turn the gate kept from waking the lead: who wrote it, when, and whether an Owner did. It holds no word of the
/// turn: the carrier that reads it reads no text, and the host reads the turn itself with the lead's own key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakePing {
    pub turn: Id,
    pub author: Id,
    pub owner: bool,
    pub at: Moment,
}

/// One turn taken (or due) in a wake batch: its turn id, its thread trunk id (`None` on the trunk),
/// and its newest message id (when present) for `--answers`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeTurn {
    pub turn: Id,
    pub thread: Option<Id>,
    pub message: Option<Id>,
}

/// What a wake read says, in ONE line: "paused", "due now: <reason>", "not before <unix seconds>: <reason>", "on a
/// turn in the room: <reason>" or "nothing due"; a take that took: "taken: <reason>" and `taken` true. Where
/// `talk.wake.clock` names the place and yet wakes no lead here, any line but "paused" goes on "; no clock: <why>".
/// `rows`: the rows this call read (notes and turns).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeLine {
    pub line: String,
    pub taken: bool,
    pub rows: u64,
    /// How many takes the room's mark has counted (each take moves the point once).
    pub takes: u64,
    /// A running clock, or only the stop revision (zero limits) for a proved pause.
    #[serde(default, deserialize_with = "read_wake_tail")]
    pub clock: Option<WakeClock>,
    /// The watch hits due for the lead (`talk.watch.rules`), each checked again at this call; a
    /// take that took spent them. Empty when no rule is set, on old answers and while paused.
    #[serde(default, deserialize_with = "read_wake_tail")]
    pub watch_ids: Vec<Id>,
    /// Model-entry selector of the due timer (`""` when malformed/duplicate), `None` otherwise.
    #[serde(default, deserialize_with = "read_wake_tail")]
    pub entry: Option<String>,
    /// Under a gate ([`WakeArgs::filter`]): the turns it kept from waking the lead, oldest first, at most
    /// [`WAKE_PINGS_MAX`]. Empty with no gate, while paused, and on old answers.
    #[serde(default, deserialize_with = "read_wake_tail")]
    pub pings: Vec<WakePing>,
    /// The turns in the selected single-thread (or trunk) batch, oldest first (empty when none due or paused).
    #[serde(default, deserialize_with = "read_wake_tail")]
    pub turns: Vec<WakeTurn>,
    /// The newest untaken Complete turn of an Owner in this room whose text begins with `/stop` (never a peer's;
    /// `None` when none or while paused). Never pauses the room and never wakes a model on its own.
    #[serde(default, deserialize_with = "read_wake_tail")]
    pub stop_turn: Option<Id>,
}

/// Postcard does not apply `serde(default)` at EOF. Probe for one trailing field:
/// zero remaining bytes yield the default, while any byte present must decode whole.
fn read_wake_tail<'de, T, D>(from: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    if from.is_human_readable() {
        return T::deserialize(from);
    }
    struct Tail<T>(std::marker::PhantomData<T>);
    impl<'de, T: Default + Deserialize<'de>> serde::de::Visitor<'de> for Tail<T> {
        type Value = T;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an optional trailing wake field")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> Result<Self::Value, A::Error> {
            if seq.size_hint().is_none() {
                return Ok(T::default());
            }
            seq.next_element()?
                .ok_or_else(|| serde::de::Error::custom("missing trailing wake field"))
        }
    }
    from.deserialize_tuple(1, Tail(std::marker::PhantomData))
}

/// The limits and Owner decision seen by this read or winning take. The due token
/// identifies work across refusals; it is never permission to take it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeClock {
    pub gap_s: u64,
    pub per_hour: u64,
    pub deadline_s: u64,
    pub stop_revision: String,
    pub due_token: Option<String>,
}

/// The row of the kind `talk.wake.mark`: the newest take of a room's wake, the take's own record (no note). Where the
/// room was read to, the wake note it took, the ids it took, who took it and when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeMark {
    pub read_on: Option<RoomAfter>,
    pub wake: Option<Id>,
    pub took: Vec<Id>,
    pub by: Id,
    pub at: Moment,
    /// How many takes moved the point, this one too.
    pub takes: u64,
}

/// Stored directly after `WakeMark` in the same row. The public mark stays a usable
/// prefix for existing readers and writers; a drained cursor needs no extension.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct WakeMarkTail {
    #[serde(
        default,
        deserialize_with = "read_wake_tail",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub taken_since_cursor: Vec<Id>,
}

/// `talk.read.place_asks`: the open asks and requests at the frame's ONE place; `room`: of that room alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceAsksArgs {
    pub room: Option<Id>,
}

/// One open ask (a turn addressed to people that no answer names) or open request (a note tagged `request` and
/// `request-<kind>` that no turn of the room answers): `kind` "ask" or the request's kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceAsk {
    pub id: Id,
    pub kind: String,
    pub at: Moment,
    pub asker: Id,
    pub text: String,
    /// An ask's messages, in order (an answer names one); a request: none.
    pub messages: Vec<Id>,
}

/// `talk.turn.carry_answer`: the words of the Owner's answer on ONE ask or request (`ask`: its id as
/// `talk.read.place_asks` gives it) in `room` at the frame's ONE place. Words alone: the form holds nothing else.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarryArgs {
    pub room: Id,
    pub ask: Id,
    pub text: String,
}

/// `talk.read.place_asks`'s answer, oldest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceAsks {
    pub items: Vec<PlaceAsk>,
}

/// The typed handler a configured `talk.carry` entry binds for an open item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Handler {
    Relay,
    Ticket,
    Person(Id),
}

/// Scoped reason why a visible open item stays in place under a configured `talk.carry` read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaitReason {
    NoRule,
    InvalidRule,
    WrongRoom,
    NotEligible,
    NoHandler,
    NotPermitted,
}

/// The routing projection decision for one visible open item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Decision {
    Route {
        room: Id,
        lead: Id,
        handler: Handler,
    },
    Wait(WaitReason),
}

/// One item's decision and the proved Owner-signed `talk.carry` revision it stood on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemDecision {
    pub id: Id,
    pub revision: Option<Id>,
    pub decision: Decision,
}

/// Extended `talk.read.place_asks` answer: keeps `PlaceAsks` bytes as a prefix and appends
/// `decisions` only when nonempty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutedAsks {
    pub items: Vec<PlaceAsk>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "read_decisions"
    )]
    pub decisions: Vec<ItemDecision>,
}

fn read_decisions<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<ItemDecision>, D::Error> {
    if d.is_human_readable() {
        return Vec::<ItemDecision>::deserialize(d);
    }
    struct DecisionsVisitor<'a>(&'a mut bool);
    impl<'de> serde::de::Visitor<'de> for DecisionsVisitor<'_> {
        type Value = Vec<ItemDecision>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a sequence of item decisions")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> Result<Self::Value, A::Error> {
            *self.0 = true;
            let mut out = Vec::new();
            while let Some(item) = seq.next_element()? {
                out.push(item);
            }
            Ok(out)
        }
    }
    let mut started = false;
    match d.deserialize_seq(DecisionsVisitor(&mut started)) {
        Ok(items) => Ok(items),
        Err(err) if !started && err.to_string().contains("end of buffer") => Ok(Vec::new()),
        Err(err) => Err(err),
    }
}

/// `talk.read.last_activity`: the rooms to read, in the order the answer gives them back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadLastActivityArgs {
    pub rooms: Vec<Id>,
}

/// One room of `talk.read.last_activity`'s answer: the moment of the newest turn the caller
/// is shown in it. `None`: it is shown no turn of the room (an empty room, one it cannot
/// read, no such room).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomLastActivity {
    pub room: Id,
    pub last_activity_at: Option<Moment>,
}

/// `talk.read.last_activity`'s answer: one entry for each room asked, in the order asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastActivities {
    pub rooms: Vec<RoomLastActivity>,
}

/// `talk.watch.sample`: one row of a watch rule's stored read, as its reader read it. `rule` and
/// `revision`: the rule of `talk.watch.rules` and its revision; `cut`: the vault time, in
/// milliseconds, the read was cut at, no earlier than the write of the version it read and no
/// later than the call; `subject`: the note the row is about; `values`: the read's typed values,
/// its `count` alone; `versions`: the version of the note it was read from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sample {
    pub rule: String,
    pub revision: u64,
    pub cut: u64,
    pub subject: Id,
    pub values: std::collections::BTreeMap<String, i64>,
    pub versions: Vec<Id>,
}

/// `talk.watch.sample`'s answer: whether the sample was taken (a sample that is not is written
/// nowhere), and `current`, the revision of the rule it names (0 when there is no such rule).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sampled {
    pub accepted: bool,
    pub current: u64,
}

// Keep a malformed door source inside the typed call, so the Gate can give
// relay.bad_source instead of a generic form error. Postcard stays strict.
fn missing_source() -> RelaySource {
    RelaySource {
        route: String::new(),
        id: String::new(),
        at: Moment(0),
    }
}

fn read_source<'de, D: serde::Deserializer<'de>>(from: D) -> Result<RelaySource, D::Error> {
    if !from.is_human_readable() {
        return RelaySource::deserialize(from);
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Input {
        Source {
            #[serde(flatten)]
            source: RelaySource,
        },
        Invalid(serde::de::IgnoredAny),
    }
    Ok(match Input::deserialize(from)? {
        Input::Source { source } => source,
        Input::Invalid(_) => missing_source(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelaySayArgs {
    pub binding: Id,
    pub room: Id,
    #[serde(default = "missing_source", deserialize_with = "read_source")]
    pub source: RelaySource,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayTurn {
    pub turn: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RelayKind {
    Words,
    Press,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RelayEvidence {
    pub kind: RelayKind,
    pub actor: Id,
    pub owner: Id,
    pub binding: Id,
    pub grant: Id,
    pub call: Id,
    pub source: RelaySource,
    pub ask: Option<Id>,
    pub option: Option<String>,
}

impl Serialize for RelayEvidence {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let selection = !to.is_human_readable() || self.kind == RelayKind::Press;
        let mut out = to.serialize_struct("RelayEvidence", if selection { 9 } else { 7 })?;
        out.serialize_field("kind", &self.kind)?;
        out.serialize_field("actor", &self.actor)?;
        out.serialize_field("owner", &self.owner)?;
        out.serialize_field("binding", &self.binding)?;
        out.serialize_field("grant", &self.grant)?;
        out.serialize_field("call", &self.call)?;
        out.serialize_field("source", &self.source)?;
        if selection {
            out.serialize_field("ask", &self.ask)?;
            out.serialize_field("option", &self.option)?;
        }
        out.end()
    }
}

/// The exchange is projected from the visible turn, never stored a second time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayTurnRead {
    pub turn: Option<TurnSeen>,
    pub relay: Option<RelayEvidence>,
    /// The turn's files, when it holds one; with none the answer is what it was before files.
    pub turn_files: Vec<TurnFiles>,
}

#[derive(Deserialize)]
struct AttributedTurn {
    #[serde(flatten)]
    turn: TurnSeen,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    relay: Option<RelayEvidence>,
}

#[derive(Serialize)]
#[serde(rename = "TurnRead")]
struct TurnReadRef<'a> {
    turn: Option<&'a TurnSeen>,
    exchange: &'a Option<[ExchangeRun; 2]>,
}

struct AttributedTurnRef<'a> {
    turn: &'a TurnSeen,
    relay: Option<&'a RelayEvidence>,
}

impl Serialize for AttributedTurnRef<'_> {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let has_reactions = !self.turn.reactions.is_empty();
        let has_relay = self.relay.is_some();
        let fields = 5 + usize::from(has_reactions) + usize::from(has_relay);
        let mut out = to.serialize_struct("AttributedTurn", fields)?;
        out.serialize_field("turn", &self.turn.turn)?;
        out.serialize_field("row", &self.turn.row)?;
        out.serialize_field("messages", &self.turn.messages)?;
        out.serialize_field("end", &self.turn.end)?;
        out.serialize_field("answered", &self.turn.answered)?;
        if has_reactions {
            out.serialize_field("reactions", &self.turn.reactions)?;
        }
        if let Some(relay) = self.relay {
            out.serialize_field("relay", relay)?;
        }
        out.end()
    }
}

impl Serialize for RelayTurnRead {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let exchange = self.turn.as_ref().and_then(crate::exchange::exchange_of);
        let read = TurnReadRef {
            turn: self.turn.as_ref(),
            exchange: &exchange,
        };
        let relay = self.relay.as_ref().filter(|_| self.turn.is_some());
        let files = &self.turn_files;
        if relay.is_none() && files.is_empty() {
            return read.serialize(to);
        }
        if !to.is_human_readable() {
            if files.is_empty() {
                return (read, relay).serialize(to);
            }
            // The files are the second tail: the byte that says "no relay" stands before them.
            return (
                read,
                relay,
                Parts {
                    files,
                    followed: false,
                },
            )
                .serialize(to);
        }
        use serde::ser::SerializeStruct;
        let turn = self
            .turn
            .as_ref()
            .map(|turn| AttributedTurnRef { turn, relay });
        let mut out = to.serialize_struct("TurnRead", 2 + usize::from(!files.is_empty()))?;
        out.serialize_field("turn", &turn)?;
        out.serialize_field("exchange", &exchange)?;
        if !files.is_empty() {
            out.serialize_field("turn_files", files)?;
        }
        out.end()
    }
}

impl<'de> Deserialize<'de> for RelayTurnRead {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if from.is_human_readable() {
            #[derive(Deserialize)]
            struct Human {
                turn: Option<AttributedTurn>,
                #[serde(default)]
                turn_files: Vec<TurnFiles>,
            }
            let Human { turn, turn_files } = Human::deserialize(from)?;
            let (turn, relay) = match turn {
                Some(seen) => (Some(seen.turn), seen.relay),
                None => (None, None),
            };
            return Ok(Self {
                turn,
                relay,
                turn_files,
            });
        }
        #[derive(Deserialize)]
        struct Wire {
            read: TurnRead,
            #[serde(deserialize_with = "read_tail")]
            relay: Option<RelayEvidence>,
            #[serde(deserialize_with = "read_parts")]
            turn_files: Vec<TurnFiles>,
        }
        let Wire {
            read,
            relay,
            turn_files,
        } = Wire::deserialize(from)?;
        if read.turn.is_none() && relay.is_some() {
            return Err(serde::de::Error::missing_field("turn"));
        }
        Ok(Self {
            turn: read.turn,
            relay,
            turn_files,
        })
    }
}

pub use core_pack_api::room_binding::{
    RoomBindArgs as RelayBindArgs, RoomBindInput as RelayBindInput, RoomReadArgs as RelayReadArgs,
};

/// `talk.relay.bind`'s answer: the distinct binding id written for that Grant and route. It is the
/// start of every [`RelayBindOutput`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayBound {
    pub binding: Id,
}

/// `talk.relay.bind`'s answer as the door and the body write it: [`RelayBound`], then for a ceiling
/// below Sensitive one line to the Owner who set it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayBindOutput {
    pub binding: Id,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "read_tail"
    )]
    pub notice: Option<String>,
}

/// The kind of one item returned by `talk.relay.read`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RelayMailKind {
    Ask,
    Text,
}

/// One exported mail item from `talk.relay.read`: exact shape `{kind, turn, text}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayMailItem {
    pub kind: RelayMailKind,
    pub turn: Id,
    pub text: String,
}

/// `talk.relay.read`'s answer: `{items, next, mark}` with optional `line` (`"paused"` when paused).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayMailPage {
    pub items: Vec<RelayMailItem>,
    pub next: Option<String>,
    pub mark: Option<String>,
    #[serde(default)]
    pub line: Option<String>,
}

/// One ordered option on a room choice card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceOption {
    pub id: String,
    pub then: String,
}

/// Optional lead recommendation naming one declared option on a room choice card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceRec {
    pub option: String,
    pub why: String,
}

/// `talk.turn.choice`: creates one typed trunk choice card addressed to one Owner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceArgs {
    pub room: Id,
    pub owner: Id,
    pub what: String,
    pub options: Vec<ChoiceOption>,
    #[serde(default)]
    pub rec: Option<ChoiceRec>,
}

/// One projected item returned by `talk.relay.read`: Ask (0), Text (1), Choice (2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelayItem {
    Ask {
        turn: Id,
        text: String,
    },
    Text {
        turn: Id,
        text: String,
    },
    Choice {
        turn: Id,
        what: String,
        options: Vec<ChoiceOption>,
        rec: Option<ChoiceRec>,
    },
}

impl Serialize for RelayItem {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if to.is_human_readable() {
            #[derive(Serialize)]
            #[serde(tag = "kind")]
            enum Human<'a> {
                Ask {
                    turn: &'a Id,
                    text: &'a str,
                },
                Text {
                    turn: &'a Id,
                    text: &'a str,
                },
                Choice {
                    turn: &'a Id,
                    what: &'a str,
                    options: &'a [ChoiceOption],
                    rec: &'a Option<ChoiceRec>,
                },
            }
            let item = match self {
                Self::Ask { turn, text } => Human::Ask { turn, text },
                Self::Text { turn, text } => Human::Text { turn, text },
                Self::Choice {
                    turn,
                    what,
                    options,
                    rec,
                } => Human::Choice {
                    turn,
                    what,
                    options,
                    rec,
                },
            };
            item.serialize(to)
        } else {
            #[derive(Serialize)]
            enum Wire<'a> {
                Ask {
                    turn: &'a Id,
                    text: &'a str,
                },
                Text {
                    turn: &'a Id,
                    text: &'a str,
                },
                Choice {
                    turn: &'a Id,
                    what: &'a str,
                    options: &'a [ChoiceOption],
                    rec: &'a Option<ChoiceRec>,
                },
            }
            let item = match self {
                Self::Ask { turn, text } => Wire::Ask { turn, text },
                Self::Text { turn, text } => Wire::Text { turn, text },
                Self::Choice {
                    turn,
                    what,
                    options,
                    rec,
                } => Wire::Choice {
                    turn,
                    what,
                    options,
                    rec,
                },
            };
            item.serialize(to)
        }
    }
}

impl<'de> Deserialize<'de> for RelayItem {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if from.is_human_readable() {
            #[derive(Deserialize)]
            #[serde(tag = "kind")]
            enum Human {
                Ask {
                    turn: Id,
                    text: String,
                },
                Text {
                    turn: Id,
                    text: String,
                },
                Choice {
                    turn: Id,
                    what: String,
                    options: Vec<ChoiceOption>,
                    #[serde(default)]
                    rec: Option<ChoiceRec>,
                },
            }
            Ok(match Human::deserialize(from)? {
                Human::Ask { turn, text } => Self::Ask { turn, text },
                Human::Text { turn, text } => Self::Text { turn, text },
                Human::Choice {
                    turn,
                    what,
                    options,
                    rec,
                } => Self::Choice {
                    turn,
                    what,
                    options,
                    rec,
                },
            })
        } else {
            #[derive(Deserialize)]
            enum Wire {
                Ask {
                    turn: Id,
                    text: String,
                },
                Text {
                    turn: Id,
                    text: String,
                },
                Choice {
                    turn: Id,
                    what: String,
                    options: Vec<ChoiceOption>,
                    rec: Option<ChoiceRec>,
                },
            }
            Ok(match Wire::deserialize(from)? {
                Wire::Ask { turn, text } => Self::Ask { turn, text },
                Wire::Text { turn, text } => Self::Text { turn, text },
                Wire::Choice {
                    turn,
                    what,
                    options,
                    rec,
                } => Self::Choice {
                    turn,
                    what,
                    options,
                    rec,
                },
            })
        }
    }
}

/// Extended `talk.relay.read` output: `{items, next, mark}` with optional `line` omitted in JSON when absent.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RelayRead {
    pub items: Vec<RelayItem>,
    pub next: Option<String>,
    pub mark: Option<String>,
    #[serde(default)]
    pub line: Option<String>,
}

impl Serialize for RelayRead {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let include_line = !to.is_human_readable() || self.line.is_some();
        let mut out = to.serialize_struct("RelayRead", if include_line { 4 } else { 3 })?;
        out.serialize_field("items", &self.items)?;
        out.serialize_field("next", &self.next)?;
        out.serialize_field("mark", &self.mark)?;
        if include_line {
            out.serialize_field("line", &self.line)?;
        }
        out.end()
    }
}

/// A selection is inert until the caller explicitly presses it. Only a press answers the ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChoiceIntent {
    Reference,
    Press,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceSelection {
    pub turn: Id,
    pub revision: ViewRevision,
    pub option: String,
    pub intent: ChoiceIntent,
}

/// `talk.relay.press`: settles one eligible room choice card from a bound relay seat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayPressArgs {
    pub binding: Id,
    pub room: Id,
    #[serde(default = "missing_source", deserialize_with = "read_source")]
    pub source: RelaySource,
    pub ask: Id,
    pub option: String,
}

/// Walks every form the declaration names, once each, with the Rust type its bytes are (the FormWalker seam,
/// `core_pack_api::forms`): an input is the `args` inside the core's frame, an output the answer's bytes. The idle
/// end's input is the core's frame of the armed row: its `args` are that row's key.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    use crate::board_section::{SectionAnswer, SectionRequest};
    w.form::<PostInput>(names::POST_ARGS);
    w.form::<JobEndInput>(names::JOB_END_ARGS);
    w.form::<Posted>(names::POSTED);
    w.form::<AskAgainArgs>(names::ASK_AGAIN_ARGS);
    w.form::<ReactionArgs>(names::REACTION_ARGS);
    w.form::<Reacted>(names::REACTED);
    w.form::<StreamBeginArgs>(names::STREAM_BEGIN_ARGS);
    w.form::<StreamAppendInput>(names::STREAM_APPEND_ARGS);
    w.form::<StreamEndArgs>(names::STREAM_END_ARGS);
    w.form::<StreamProgress>(names::STREAM_SEEN);
    w.form::<core_pack_api::rows::store::RowKey>(names::ARMED);
    w.form::<StreamEnded>(names::STREAM_ENDED);
    w.form::<HeadMoveArgs>(names::HEAD_MOVE_ARGS);
    w.form::<HeadMoved>(names::HEAD_MOVED);
    w.form::<crate::session::IngestSession>(names::INGEST_SESSION);
    w.form::<crate::session::Ingested>(names::INGESTED);
    w.form::<crate::session::KeepSession>(names::KEEP_SESSION);
    w.form::<crate::session::ReadSessionArgs>(names::READ_SESSION_ARGS);
    w.form::<crate::session::SessionRead>(names::SESSION_READ);
    w.form::<SessionCloseArgs>(names::SESSION_CLOSE_ARGS);
    w.form::<SessionClosed>(names::SESSION_CLOSED);
    w.form::<LinkOriginArgs>(names::LINK_ORIGIN_ARGS);
    w.form::<Linked>(names::LINKED);
    w.form::<ReadRoomInput>(names::READ_ROOM_ARGS);
    w.form::<RoomPageWithFiles>(names::ROOM_PAGE);
    w.form::<ReadThreadInput>(names::READ_THREAD_ARGS);
    w.form::<ThreadPage>(names::THREAD_PAGE);
    w.form::<ReadThreadsArgs>(names::READ_THREADS_ARGS);
    w.form::<ThreadsRead>(names::THREADS_READ);
    w.form::<ReadRepliesArgs>(names::READ_REPLIES_ARGS);
    w.form::<RepliesPage>(names::REPLIES_PAGE);
    w.form::<ReadTurnArgs>(names::READ_TURN_ARGS);
    w.form::<RelayTurnRead>(names::TURN_READ);
    w.form::<RelaySayArgs>(names::RELAY_SAY_ARGS);
    w.form::<RelayTurn>(names::RELAY_TURN);
    w.form::<ReadSpanArgs>(names::READ_SPAN_ARGS);
    w.form::<SpanRead>(names::SPAN_READ);
    w.form::<ReadFileArgs>(names::READ_TURN_FILE_ARGS);
    w.form::<FileRead>(names::TURN_FILE_READ);
    w.form::<FileNamed>(names::TURN_FILE_NAMED);
    w.form::<ReadTurnModelsArgs>(names::READ_TURN_MODELS_ARGS);
    w.form::<TurnModels>(names::TURN_MODELS);
    w.form::<()>(names::NOTHING);
    w.form::<OpenAsks>(names::OPEN_ASKS);
    w.form::<WakeArgs>(names::WAKE_ARGS);
    w.form::<WakeLine>(names::WAKE_LINE);
    w.form::<PlaceAsksArgs>(names::PLACE_ASKS_ARGS);
    w.form::<RoutedAsks>(names::PLACE_ASKS);
    w.form::<CarryArgs>(names::CARRY_ARGS);
    w.form::<ReadLastActivityArgs>(names::READ_LAST_ACTIVITY_ARGS);
    w.form::<LastActivities>(names::LAST_ACTIVITIES);
    w.form::<Sample>(names::SAMPLE);
    w.form::<Sampled>(names::SAMPLED);
    w.form::<RelayBindInput>(names::RELAY_BIND_ARGS);
    w.form::<RelayBindOutput>(names::RELAY_BOUND);
    w.form::<RelayReadArgs>(names::RELAY_READ_ARGS);
    w.form::<RelayRead>(names::RELAY_MAIL_PAGE);
    w.form::<ChoiceArgs>(names::CHOICE_ARGS);
    w.form::<RelayPressArgs>(names::RELAY_PRESS_ARGS);
    w.form::<SectionRequest>(names::SECTION_REQUEST);
    w.form::<SectionAnswer>(names::SECTION_ANSWER);
    w.form::<RoomStandingAsk>(names::ROOM_STANDING_ASK);
    w.form::<RoomStandingAnswer>(names::ROOM_STANDING_ANSWER);
    w.form::<EditArgs>(names::EDIT_ARGS);
    w.form::<Edited>(names::EDITED);
    w.form::<EditHistoryArgs>(names::EDIT_HISTORY_ARGS);
    w.form::<EditHistorySeen>(names::EDIT_HISTORY_SEEN);
    w.form::<EditPurgeArgs>(names::EDIT_PURGE_ARGS);
    w.form::<EditPurged>(names::EDIT_PURGED);
}

/// Request of `talk.room.standing`: a room and a person at the caller's place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomStandingAsk {
    pub room: Id,
    pub person: Id,
}

/// How `talk.carry` stands at the caller's place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CarryStanding {
    /// No stored value decided `talk.carry` (the default is in force).
    NotSet,
    /// A stored value decided `talk.carry` (including one whose signer nobody can name), and it is
    /// not a valid Owner-signed entry for this place.
    Invalid,
    /// A valid Owner-signed `talk.carry` entry stands for this place.
    Good { act: Id, room: Id, lead: Id },
}

/// Answer of `talk.room.standing`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomStandingAnswer {
    pub in_room: bool,
    pub carry: CarryStanding,
}

/// Declared shapes of the forms of the `talk.room` port.
pub fn room_form_decls() -> Vec<FormDecl> {
    let field = |name: &str, shape: FormShape| FieldDecl {
        name: name.to_string(),
        shape,
    };
    let carry = FormShape::OneOf(vec![
        field("NotSet", FormShape::Nothing),
        field("Invalid", FormShape::Nothing),
        field(
            "Good",
            FormShape::Record(vec![
                field("act", FormShape::Bytes),
                field("room", FormShape::Bytes),
                field("lead", FormShape::Bytes),
            ]),
        ),
    ]);
    vec![
        FormDecl {
            name: names::ROOM_STANDING_ASK,
            shape: FormShape::Record(vec![
                field("room", FormShape::Bytes),
                field("person", FormShape::Bytes),
            ]),
        },
        FormDecl {
            name: names::ROOM_STANDING_ANSWER,
            shape: FormShape::Record(vec![
                field("in_room", FormShape::Bool),
                field("carry", carry),
            ]),
        },
    ]
}

#[cfg(test)]
mod walked {
    #[test]
    fn job_end_input_walks_plain_and_bound_forms() {
        use super::*;
        use crate::tests::id;

        let post = PostArgs {
            placing: TurnPlacing {
                room: id(1),
                thread: None,
                head: None,
                answers: None,
                addressed: vec![Addressed::Person(id(2))],
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            parts: vec![PartArgs {
                text: "done".into(),
                quote: None,
            }],
            end: End::Complete,
            level: None,
        };
        let plain_bytes = postcard::to_allocvec(&post).expect("encode plain");
        assert_eq!(
            postcard::from_bytes::<JobEndInput>(&plain_bytes).expect("decode plain"),
            JobEndInput::Plain(post.clone())
        );
        let plain_json = serde_json::to_string(&post).expect("plain json");
        assert_eq!(
            serde_json::from_str::<JobEndInput>(&plain_json).expect("decode plain json"),
            JobEndInput::Plain(post.clone())
        );

        let bound = BoundJobEnd {
            post: post.clone(),
            order: id(10),
            request: id(11),
            result: id(12),
            report: id(13),
        };
        let bound_bytes = postcard::to_allocvec(&bound).expect("encode bound");
        assert_eq!(
            postcard::from_bytes::<JobEndInput>(&bound_bytes).expect("decode bound"),
            JobEndInput::Bound(bound.clone())
        );
        let bound_json = serde_json::to_string(&bound).expect("bound json");
        assert_eq!(
            serde_json::from_str::<JobEndInput>(&bound_json).expect("decode bound json"),
            JobEndInput::Bound(bound)
        );

        let mut partial = plain_bytes.clone();
        partial.push(0);
        assert!(postcard::from_bytes::<JobEndInput>(&partial).is_err());

        let mut extra = bound_bytes.clone();
        extra.push(0);
        assert!(postcard::from_bytes::<JobEndInput>(&extra).is_err());
    }

    #[test]
    fn every_form_the_declaration_names_is_walked_once() {
        let mut walked = core_pack_api::FormNames::default();
        crate::forms(&mut walked);
        let count = walked
            .against(&crate::declaration())
            .unwrap_or_else(|why| panic!("{why}"));
        println!("forms walked: {count}");
    }

    #[test]
    fn relay_read_wire_and_human_json_preserve_a_and_add_choice() {
        use super::*;
        use crate::tests::id;

        let plain_read = RelayRead {
            items: vec![
                RelayItem::Ask {
                    turn: id(1),
                    text: "ask text".into(),
                },
                RelayItem::Text {
                    turn: id(2),
                    text: "reply text".into(),
                },
            ],
            next: None,
            mark: Some("m1".into()),
            line: None,
        };
        let raw_plain = postcard::to_allocvec(&plain_read).expect("encode RelayRead");
        let legacy: RelayMailPage =
            postcard::from_bytes(&raw_plain).expect("legacy RelayMailPage decodes Ask/Text bytes");
        assert_eq!(legacy.items.len(), 2);
        assert_eq!(legacy.items[0].kind, RelayMailKind::Ask);
        assert_eq!(legacy.items[1].kind, RelayMailKind::Text);
        assert_eq!(legacy.mark.as_deref(), Some("m1"));
        assert_eq!(legacy.line, None);

        let plain_json = serde_json::to_value(&plain_read).expect("json plain");
        assert!(
            plain_json.get("line").is_none(),
            "absent line omitted in JSON: {plain_json}"
        );
        assert_eq!(plain_json["items"][0]["kind"], "Ask");
        assert_eq!(plain_json["items"][1]["kind"], "Text");
        assert_eq!(
            serde_json::from_value::<RelayRead>(plain_json).expect("json roundtrip"),
            plain_read
        );

        let choice_no_rec = RelayItem::Choice {
            turn: id(3),
            what: "Pick one".into(),
            options: vec![
                ChoiceOption {
                    id: "blue".into(),
                    then: "keep".into(),
                },
                ChoiceOption {
                    id: "r-2".into(),
                    then: "ship".into(),
                },
            ],
            rec: None,
        };
        let raw_choice = postcard::to_allocvec(&choice_no_rec).expect("encode Choice");
        assert_eq!(raw_choice[0], 2, "Choice discriminant must be 2");
        assert_eq!(
            postcard::from_bytes::<RelayItem>(&raw_choice).expect("decode Choice"),
            choice_no_rec
        );

        let choice_json = serde_json::to_value(&choice_no_rec).expect("json choice");
        assert_eq!(choice_json["kind"], "Choice");
        assert!(
            choice_json.get("text").is_none(),
            "no text on Choice: {choice_json}"
        );
        assert!(
            choice_json.as_object().unwrap().contains_key("rec") && choice_json["rec"].is_null(),
            "rec must be explicit null when absent: {choice_json}"
        );
        assert_eq!(
            serde_json::from_value::<RelayItem>(choice_json).expect("json choice roundtrip"),
            choice_no_rec
        );

        let paused = RelayRead {
            items: Vec::new(),
            next: None,
            mark: None,
            line: Some("paused".into()),
        };
        let paused_json = serde_json::to_value(&paused).expect("json paused");
        assert_eq!(paused_json["line"], "paused");
        assert_eq!(
            serde_json::from_value::<RelayRead>(paused_json).expect("paused roundtrip"),
            paused
        );

        // Malformed human source in RelayPressArgs maps to invalid sentinel instead of form error.
        let malformed = serde_json::json!({
            "binding": id(10).to_hex(),
            "room": id(11).to_hex(),
            "source": {"route": 123, "id": "e1", "at": "bad"},
            "ask": id(12).to_hex(),
            "option": "r-2",
        });
        let parsed: RelayPressArgs =
            serde_json::from_value(malformed).expect("sentinel source parses");
        assert!(parsed.source.route.is_empty() && parsed.source.id.is_empty());
    }
}

#[cfg(test)]
mod headers {
    use super::*;
    use crate::tests::id;

    fn turn(texts: &[&str]) -> TurnSeen {
        let row = Turn {
            room: id(100),
            session: id(101),
            author: id(1),
            at: Moment(7),
            follows: None,
            thread: None,
            answers: None,
            addressed_to: Vec::new(),
            once_for: None,
            regenerates: None,
            asks_again: None,
            started_session: None,
            end: End::Complete,
            mark: None,
        };
        let message = |(order, text): (usize, &&str)| MessageSeen {
            message: id(200 + order as u64),
            row: Message {
                turn: id(50),
                order: order as u32,
                parent: None,
                answers: None,
                quote: None,
                end: None,
            },
            text: Some(text.to_string()),
            reactions: Vec::new(),
        };
        TurnSeen {
            turn: id(50),
            row,
            messages: texts.iter().enumerate().map(message).collect(),
            end: End::Complete,
            answered: None,
            reactions: Vec::new(),
        }
    }

    /// Headers alone (limit 0) give at most the first 60 characters of a long first line, the body's whole length,
    /// and the turn the header's turn follows, to walk back by.
    #[test]
    fn headers_alone_give_sixty_characters_and_the_turn_followed() {
        let line = "日本語の本文、".repeat(40);
        let mut seen = turn(&[format!("{line}\nthe second line").as_str()]);
        seen.row.follows = Some(id(49));
        let h = TurnHeader::of(&seen, BodyLimit(0));
        let shown = h.messages[0].text.as_deref().expect("text");
        assert_eq!(
            (
                shown.chars().count(),
                shown,
                h.messages[0].shown,
                h.messages[0].bytes
            ),
            (
                HEADER_CHARS,
                &line[..180],
                Some(180),
                Some(line.len() as u64 + 16)
            )
        );
        assert_eq!(h.follows, Some(id(49)));
        assert_eq!(
            TurnHeader::of(&turn(&["x"]), BodyLimit(0)).follows,
            None,
            "the first turn follows none"
        );
        assert_eq!(
            TurnHeader::of(&seen, BodyLimit(100)).messages[0].shown,
            Some(99),
            "a limit above 0 cuts by bytes between characters, as before"
        );
        let text = serde_json::to_string(&h).expect("json");
        assert!(
            text.contains(&format!("\"follows\":\"{}\"", id(49).to_hex())),
            "{text}"
        );
    }

    /// In JSON where to read on stands before the rows; the bytes keep the order of the fields as written, and a
    /// read's arguments without `limit` read as before.
    #[test]
    fn where_to_read_on_stands_first_in_json_and_the_bytes_keep_their_order() {
        let after = RoomAfter {
            at: Moment(7),
            turn: id(50),
        };
        let page = RoomPage {
            turns: vec![turn(&["x"])],
            next_after: Some(after),
            head: Some(id(9)),
            read_on: Some(after),
            turn_headers: Vec::new(),
        };
        let text = serde_json::to_string(&page).expect("json");
        let at = |field: &str| {
            text.find(&format!("\"{field}\":"))
                .unwrap_or_else(|| panic!("{field} in {text}"))
        };
        let order = ["after", "head", "more", "next_after", "read_on", "turns"];
        assert!(
            order.windows(2).all(|w| w[0] < w[1] && at(w[0]) < at(w[1])),
            "in the order of their letters, the rows last: {text}"
        );
        assert!(
            text.starts_with(&format!(
                "{{\"after\":{}",
                serde_json::to_string(&after).expect("json")
            )),
            "{text}"
        );
        assert!(
            !text.contains("\"turn_headers\""),
            "no headers when none were asked: {text}"
        );
        assert!(text.contains("\"more\":true"), "{text}");
        let bytes = postcard::to_allocvec(&page).expect("bytes");
        assert_eq!(
            postcard::from_bytes::<RoomPage>(&bytes).expect("reads back"),
            page
        );
        assert_eq!(
            serde_json::from_str::<RoomPage>(&text).expect("json reads back"),
            page
        );
        let headed = RoomPage {
            turns: Vec::new(),
            turn_headers: vec![TurnHeader::of(&turn(&["x"]), BodyLimit(0))],
            ..page
        };
        assert_eq!(
            postcard::from_bytes::<RoomPage>(&postcard::to_allocvec(&headed).expect("bytes"))
                .expect("reads back"),
            headed
        );
        let text = serde_json::to_string(&headed).expect("json");
        assert!(
            text.find("\"read_on\"").expect("read_on")
                < text.find("\"turn_headers\"").expect("headers"),
            "{text}"
        );
        let args: ReadRoomArgs = serde_json::from_str(&format!(
            "{{\"room\":\"{}\",\"after\":null,\"rows\":3}}",
            id(100).to_hex()
        ))
        .expect("as before");
        assert_eq!(args.limit, None);
        let args: ReadRoomArgs = serde_json::from_str(&format!(
            "{{\"room\":\"{}\",\"after\":null,\"rows\":3,\"limit\":0}}",
            id(100).to_hex()
        ))
        .expect("limit 0");
        assert_eq!(args.limit, Some(BodyLimit(0)));
        assert_eq!(
            postcard::from_bytes::<ReadRoomArgs>(&postcard::to_allocvec(&args).expect("bytes"))
                .expect("reads back"),
            args
        );
        assert!(
            serde_json::from_str::<ReadRoomArgs>(&format!(
                "{{\"room\":\"{}\",\"after\":null,\"rows\":3,\"limit\":-1}}",
                id(100).to_hex()
            ))
            .is_err()
        );
    }
}
