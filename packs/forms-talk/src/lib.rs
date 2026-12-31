//! The forms of a room's turns, as `talk` publishes them: a turn and its messages, how one is posted, the reads of a
//! room, a turn and a span. Every other crate that sends or reads one names this crate: `pack-talk` is the publisher,
//! and no other crate spells a type of it. Postcard, the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! stands in the middle of another's bytes has no end to add at: what it takes on goes into its last option
//! ([`AnsweredBytes`]). A form that grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one
//! form: a line is added there and none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::reaction_chain::Reactor;
use core_pack_api::rows::scope::{Moment, Place};
use serde::{Deserialize, Deserializer, Serialize};
use std::cmp::Reverse;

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
    /// The words this turn ENDS with are the host's own, not its author's: the server the turn stood at ended, or its
    /// session did with no end of its own. It says who wrote the end's words and nothing else: it gives no standing,
    /// no sight and no power, and what the author had said before stays the author's. A read says it from the end it
    /// serves ([`MessageKept::host_ended`]); no turn's own row is ever written with it.
    HostEnded,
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

/// An optional presentation of one ordinary text part. Blocks select half-open Unicode scalar
/// ranges in that text. Their data is opaque to Talk, never markup to evaluate or a command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPart {
    pub version: u32,
    pub pack: String,
    pub component: String,
    pub blocks: Vec<ViewBlock>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewBlock {
    pub start: u32,
    pub end: u32,
    pub data: String,
}

/// Both the accessible words and their exact presentation must still be the ones selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewRevision {
    pub semantic: Id,
    pub presentation: Id,
}

/// A reference to a block in the original turn. The words are always read from the message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewAnchor {
    pub turn: Id,
    pub part: Id,
    pub block: Id,
    pub revision: ViewRevision,
    pub quote: QuoteArgs,
}

/// Where a turn is written. The place of the act is the room's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnPlacing {
    /// The room (Scope's): the conversation is keyed by it and is born with its first turn.
    pub room: Id,
    /// The thread it is written in, named by its root: a turn of the trunk, never a reply inside a thread. `None`:
    /// on the trunk.
    pub thread: Option<Id>,
    /// The turn this one follows.
    ///
    /// On the trunk (`thread` is `None`): the room's head the writer read. `None`: the conversation is empty. When
    /// this machine's head is still that turn the head moves to the new turn; else the turn lands as a second child
    /// and no head moves.
    ///
    /// In a thread: leave it `None` and the reply goes on from the thread's tip (its newest reply the writer is
    /// shown, or the root while it has none). A head that is named must be the thread's root or a reply in that
    /// thread, never the room's head. A thread reply moves no head. A post with `regenerates` names it always.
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

/// `talk.turn.post`. A reply in a thread needs no head: `placing.thread` names the thread's root and `placing.head` is
/// left out, so the turn joins the thread's end ([`TurnPlacing::head`]).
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
    /// Its named mark: `JobEnd` on a turn of `talk.turn.job_end`, `Carried` on a carried answer; on a turn a read
    /// serves, `HostEnded` where the host wrote the words of its newest end; `None` on every other turn.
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

/// `talk.read.room` as its bytes are: the room's turns by time then id, in `order` (`None`: oldest first), at most
/// `rows` (`None`: 256), going on from the turn `after`. With `limit` they come as headers ([`TurnHeader`]), each
/// message's body cut to that many bytes, 0 its first line alone; `None`: the turns whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadRoomArgs {
    pub room: Id,
    pub after: Option<RoomFromBytes>,
    pub rows: Option<u32>,
    #[serde(default)]
    pub order: Option<RoomOrder>,
    #[serde(default)]
    pub limit: Option<u64>,
}

/// A visible message of a room ask, the turn it belongs to and who asked it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnsweredLink {
    pub message: Id,
    pub turn: Id,
    pub author: Id,
}

/// What stands in the bytes of a [`TurnHeader`] where `answered` stood before the header carried `thread`, `answers` and
/// `addressed_to`: a header stands in the middle of a page, where no tail is read. The first two cases are that option's
/// own, so a header whose turn says none of the three is written as it was before; the third holds the option and the
/// three. A build from before refuses it and never misreads it: an option has no third case.
#[derive(Serialize, Deserialize)]
pub enum AnsweredBytes<Links> {
    Unsaid,
    Said(AnsweredLink),
    With(Option<AnsweredLink>, Links),
}

impl<Links> AnsweredBytes<Links> {
    pub fn of(answered: Option<AnsweredLink>, links: Option<Links>) -> AnsweredBytes<Links> {
        match (answered, links) {
            (answered, Some(links)) => AnsweredBytes::With(answered, links),
            (Some(answered), None) => AnsweredBytes::Said(answered),
            (None, None) => AnsweredBytes::Unsaid,
        }
    }

    pub fn apart(self) -> (Option<AnsweredLink>, Option<Links>) {
        match self {
            AnsweredBytes::Unsaid => (None, None),
            AnsweredBytes::Said(answered) => (Some(answered), None),
            AnsweredBytes::With(answered, links) => (answered, Some(links)),
        }
    }
}

/// How a [`TurnHeader`] is written and read, this crate's and the publisher's own. In JSON `reactions` is left out where
/// no mark stands, as in every form with marks, and `thread`, `answers` and `addressed_to` are named together where the
/// turn says any of them and left out together where it says none, so the header of such a turn reads as it did before
/// it had them. In the bytes the three stand with `answered` ([`AnsweredBytes`]).
#[macro_export]
macro_rules! turn_header_form {
    ($header:ident: $($field:ident),+) => {
        impl serde::Serialize for $header {
            fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
                use serde::ser::SerializeStruct;
                let $header {
                    $($field,)+ answered, reactions, thread, answers, addressed_to
                } = self;
                let linked = thread.is_some() || answers.is_some() || !addressed_to.is_empty();
                if !to.is_human_readable() {
                    let links = linked.then_some((thread, answers, addressed_to));
                    let answered = $crate::AnsweredBytes::of(*answered, links);
                    return serde::Serialize::serialize(&($($field,)+ answered, reactions), to);
                }
                let marked = !reactions.is_empty();
                let always = [$(stringify!($field),)+ "answered"].len();
                let fields = always + usize::from(marked) + 3 * usize::from(linked);
                let mut form = to.serialize_struct(stringify!($header), fields)?;
                $(form.serialize_field(stringify!($field), $field)?;)+
                form.serialize_field("answered", answered)?;
                if marked {
                    form.serialize_field("reactions", reactions)?;
                }
                if linked {
                    form.serialize_field("thread", thread)?;
                    form.serialize_field("answers", answers)?;
                    form.serialize_field("addressed_to", addressed_to)?;
                }
                form.end()
            }
        }

        impl<'de> serde::Deserialize<'de> for $header {
            fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<$header, D::Error> {
                if from.is_human_readable() {
                    // The type's own, which reads each field by its name (`remote = "Self"`).
                    return $header::deserialize(from);
                }
                let ($($field,)+ answered, reactions) = serde::Deserialize::deserialize(from)?;
                let (answered, links) = $crate::AnsweredBytes::apart(answered);
                let (thread, answers, addressed_to) = links.unwrap_or_default();
                Ok($header { $($field,)+ answered, reactions, thread, answers, addressed_to })
            }
        }
    };
}
turn_header_form!(TurnHeader: room, turn, at, seat, end, messages, follows);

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

/// A message as a header gives it: its place in the turn, its body's whole length, and as much of the body as asked.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MessageHeader {
    pub order: u32,
    /// The body's whole length in bytes. `None` (here and below): the reader's view does not give the text.
    pub bytes: Option<u64>,
    /// How many of those bytes `text` shows; fewer than `bytes`: the body is cut.
    pub shown: Option<u64>,
    /// With `limit` 0 the body's first line, cut to a header's length; above 0 the body up to `limit` bytes, cut
    /// between characters.
    pub text: Option<String>,
    /// The message's standing marks, whole, whatever the `limit`: as [`MessageSeen::reactions`].
    #[serde(default)]
    pub reactions: Vec<ReactionSeen>,
}

/// A page of a room. In the bytes its fields stand in the order written here. In JSON where to read on stands first,
/// before the rows, so a result that is cut still shows it: `after` (`read_on` again), `more` (whether more follows),
/// `head`, `next_after`, `read_on`, then the rows: `turn_headers` (left out when there are none) and `turns`.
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
        let headers = !self.turn_headers.is_empty();
        let mut page = to.serialize_struct("RoomPage", 6 + usize::from(headers))?;
        page.serialize_field("after", &self.read_on)?;
        page.serialize_field("head", &self.head)?;
        page.serialize_field("more", &self.next_after.is_some())?;
        page.serialize_field("next_after", &self.next_after)?;
        page.serialize_field("read_on", &self.read_on)?;
        if headers {
            page.serialize_field("turn_headers", &self.turn_headers)?;
        } else {
            page.skip_field("turn_headers")?;
        }
        page.serialize_field("turns", &self.turns)?;
        page.end()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadTurnArgs {
    pub room: Id,
    pub turn: Id,
}

/// What `talk.read.turn` answers. `None`: no such turn in the reader's view (not there and out of reach read the same).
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

/// `talk.read.span`: the turns after `after` through `through` on one branch, oldest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadSpanArgs {
    pub room: Id,
    pub after: Id,
    pub through: Id,
    pub session: Option<Id>,
    pub include_forks: bool,
}

/// What `talk.read.span` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpanRead {
    pub turns: Vec<TurnSeen>,
}

/// One thread of a room: the trunk turn it hangs on and, of a private thread, the place of its own it stands at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ThreadName {
    pub root: Id,
    /// `None`: it stands at the place of the call.
    pub place: Option<Place>,
}

/// Where a thread stands in a list of a room's threads, the newest activity first. A list goes on after it though the
/// thread has moved since.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadAfter {
    pub at: Moment,
    pub thread: ThreadName,
}

impl ThreadAfter {
    /// The order of such a list: the newest first, and of one moment by the thread's name.
    pub fn order(&self) -> (Reverse<Moment>, ThreadName) {
        (Reverse(self.at), self.thread)
    }
}

/// `talk.read.threads`: the threads of `room` this reader is shown, by their links and moments and with no word of a turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadThreadsArgs {
    pub room: Id,
    /// Turns and messages whose thread is asked for (what a task was made from). The thread of each is in the list
    /// though nobody has replied in it.
    pub of: Vec<Id>,
    /// The replies of the `rows` threads after this one are counted.
    pub after: Option<ThreadAfter>,
    pub rows: u32,
}

/// One thread of the list: a trunk turn this reader is shown a reply to, one that `of` asks for, or one that was turned
/// into a project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadLinks {
    pub thread: ThreadName,
    /// `None`: this reader is not shown its root.
    pub root_at: Option<Moment>,
    pub last_reply_at: Option<Moment>,
    /// How many replies this reader is shown, of a thread whose replies were counted.
    pub replies: Option<u64>,
    /// The project it was turned into (`talk.room.link_origin`), where this reader is shown that.
    pub project: Option<Id>,
}

impl ThreadLinks {
    /// Its place in the list: the moment of its newest activity, a reply's or its root's.
    pub fn stands(&self) -> ThreadAfter {
        ThreadAfter {
            at: self.root_at.max(self.last_reply_at).unwrap_or_default(),
            thread: self.thread,
        }
    }
}

/// What `talk.read.threads` answers: every thread, the newest activity first ([`ThreadAfter::order`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadsRead {
    pub threads: Vec<ThreadLinks>,
    /// Of `of`, each one whose thread this reader is shown.
    pub of: Vec<(Id, ThreadName)>,
    /// `talk.thread.fresh_for`, in seconds.
    pub fresh_for: u64,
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
    /// Prior Complete authors of this thread at this place (excluding this turn's author),
    /// stamped by `pack-talk` on unaddressed Complete thread replies so `room.heard` wakes
    /// prior participants under narrow hearing sight without scanning earlier turns.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "tail"
    )]
    pub thread_participants: Vec<Id>,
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
    /// The words of that `end` were written by the host ([`TurnMark::HostEnded`]). A message kept before there was
    /// such a mark, and every other one, holds no field at all.
    #[serde(
        default,
        skip_serializing_if = "std::ops::Not::not",
        deserialize_with = "tail"
    )]
    pub host_ended: bool,
}

/// Reads a field added at the END of a kept form. Bytes from before it end where the field would begin, and postcard
/// gives no default for a missing last field: here it reads as the field's default. A self-describing reader stays
/// strict.
fn tail<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    if d.is_human_readable() {
        T::deserialize(d)
    } else {
        Ok(T::deserialize(d).unwrap_or_default())
    }
}
