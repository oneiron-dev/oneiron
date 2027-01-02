//! The forms of a room's turns, as `talk` publishes them: a turn and its messages, how one is posted, the reads of a
//! room, a turn and a span. Every other crate that sends or reads one names this crate: `pack-talk` is the publisher,
//! and no other crate spells a type of it. Postcard, the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! stands in the middle of another's bytes has no end to add at: what it takes on goes into its last option
//! ([`AnsweredBytes`]). A form that grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one
//! form: a line is added there and none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::document::Version;
use core_pack_api::reaction_chain::Reactor;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::BlobHash;
pub use forms_agentdef::FacetStamp;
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

/// How a [`TurnHeader`] is written and read. In JSON `reactions` is left out where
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
include!("published.rs");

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

/// The kind of the row that stands beside a turn and says of which facets it is ([`TurnFacetRow`]), keyed as its turn is.
pub const TURN_FACET: Name = Name::new("talk.turn_facet");

/// One facet a turn is addressed to: `@mira:lab` reaches the person `mira` and, of her facets, `lab`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FacetMention {
    pub person: Id,
    pub facet_id: String,
    /// What was typed, its leading `@` taken off: `mira:lab`.
    pub handle: String,
}

/// Of which facets a turn is. The turn itself names people alone: its author, and those it is addressed to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnFacetRow {
    pub turn: Id,
    pub room: Id,
    pub author_person: Id,
    /// The facet its author spoke as; `None`: none was named.
    pub author_facet: Option<FacetStamp>,
    pub addressed_facets: Vec<FacetMention>,
}

/// `talk.turn.stamp_facet`: the author of a turn names the facet they spoke as. Each part is written once: a later
/// stamp may add what is missing and changes nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnStampFacetArgs {
    pub room: Id,
    pub turn: Id,
    pub author_facet: Option<FacetStamp>,
    /// Facets of people the turn is addressed to. Empty: as the post named them.
    pub addressed_facets: Vec<FacetMention>,
}

/// `talk.read.turn_facets`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnFacetsArgs {
    pub room: Id,
    /// Empty: every turn of the room.
    pub turns: Vec<Id>,
}

/// The facets of the turns asked for that this reader is shown. A turn with none has no row here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnFacetsOut {
    pub room: Id,
    pub rows: Vec<TurnFacetRow>,
    /// The room has more than one answer holds: ask for the others by their turns.
    pub cut: bool,
}

/// No copy of the lowering. All of these messages must be visible together to show the plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewRow {
    pub turn: Id,
    pub writer: Id,
    pub messages: Vec<Id>,
    pub revision: ViewRevision,
    pub view: ViewPart,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewSeen {
    pub part: Id,
    pub blocks: Vec<Id>,
    pub row: ViewRow,
    /// Only a typed card has option ids. A component label never supplies them.
    pub options: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentSeen {
    pub by_message: Id,
    pub source: ViewAnchor,
    /// Source author followed by the writer of this reply, from the two visible turns.
    pub authors: [Id; 2],
}

/// One file part as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilePartSeen {
    /// What `talk.read.turn_file` and the take-out name it by.
    pub part: Id,
    /// It stands before the turn's message of this order, and after every message of a smaller one.
    pub order: u32,
    pub file: FileState,
}

/// What a reader is given of a part's file now. Only a file the reader may read has facts to tell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileState {
    Shown(FileFacts),
    /// This reader is not given the file, whatever the reason: it is kept where he may not read, its bytes are not
    /// those the part names, or it stands no more and no erase of it is on record.
    Withheld,
    /// A file was here, and its erase is on record.
    Erased,
}

/// The facts of a part's file, given without its bytes. In JSON what the poster did not state is left out.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct FileFacts {
    pub file: Id,
    pub version: u64,
    pub name: String,
    pub media_type: String,
    pub bytes: u64,
    pub hash: BlobHash,
    #[serde(default)]
    pub width: Option<u64>,
    #[serde(default)]
    pub height: Option<u64>,
    #[serde(default)]
    pub length_ms: Option<u64>,
}

impl Serialize for FileFacts {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        // The bytes hold all three, stated or not: a form's bytes are its fields in order.
        let all = !to.is_human_readable();
        let stated = [
            ("width", self.width),
            ("height", self.height),
            ("length_ms", self.length_ms),
        ];
        let given = stated.iter().filter(|(_, value)| all || value.is_some());
        let mut facts = to.serialize_struct("FileFacts", 6 + given.clone().count())?;
        facts.serialize_field("file", &self.file)?;
        facts.serialize_field("version", &self.version)?;
        facts.serialize_field("name", &self.name)?;
        facts.serialize_field("media_type", &self.media_type)?;
        facts.serialize_field("bytes", &self.bytes)?;
        facts.serialize_field("hash", &self.hash)?;
        for (name, value) in given {
            facts.serialize_field(name, value)?;
        }
        facts.end()
    }
}

/// What a message shows of a note its turn carries: the note itself, and its title and kind as they stand now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotePartFacts {
    pub note: Id,
    /// The version the turn carries the note at; `None`: the note as it stands.
    pub pin: Option<Version>,
    pub title: String,
    pub kind: Option<String>,
}

/// What a reader is given of a part's note now. Only a note the reader may read has facts to tell, its id among them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotePartState {
    Shown(NotePartFacts),
    /// This reader is not given the note, whatever the reason: he may not read it, it is archived, or it stands no
    /// more and no erase of it is on record.
    Withheld,
    /// A note was here, and its erase is on record.
    Erased,
}

/// One note part of a turn as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotePartSeen {
    pub part: Id,
    /// It stands before the turn's message of this order, and after every message of a smaller one.
    pub order: u32,
    /// Its place among the parts given, files and notes, that stand before that same message: as many of them stand
    /// before it. The files of that order fill the places no note holds.
    pub slot: u32,
    pub state: NotePartState,
}

/// The notes of one turn as a read gives them, in the order the turn shows them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnNotes {
    pub turn: Id,
    pub parts: Vec<NotePartSeen>,
}

/// `talk.read.turn` with the notes of the turn, which stand last in its answer. [`TurnRead`] is the start of these
/// bytes; the relay's evidence, the files and the views between the two are read past.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnReadWithNotes {
    pub read: TurnRead,
    /// Empty, or the one turn read.
    pub turn_notes: Vec<TurnNotes>,
}

impl<'de> Deserialize<'de> for TurnReadWithNotes {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if from.is_human_readable() {
            #[derive(Deserialize)]
            struct Text {
                turn: Option<TurnSeen>,
                #[serde(default)]
                exchange: Option<[ExchangeRun; 2]>,
                #[serde(default)]
                turn_notes: Vec<TurnNotes>,
            }
            let Text {
                turn,
                exchange,
                turn_notes,
            } = Text::deserialize(from)?;
            return Ok(Self {
                read: TurnRead { turn, exchange },
                turn_notes,
            });
        }
        // The publisher's `RelayEvidence`, field by field: its kind, then the actor, the owner, the binding, the grant
        // and the call.
        type Relay = (u32, [Id; 5], RelaySource, Option<Id>, Option<String>);
        #[derive(Deserialize)]
        struct Bytes {
            read: TurnRead,
            #[serde(rename = "relay", deserialize_with = "read_tail")]
            _relay: Option<Relay>,
            #[serde(rename = "files", deserialize_with = "read_tail")]
            _files: Vec<(Id, Vec<FilePartSeen>)>,
            #[serde(rename = "rich", deserialize_with = "read_tail")]
            _rich: Vec<(Id, Vec<ViewSeen>, Vec<CommentSeen>)>,
            #[serde(deserialize_with = "read_tail")]
            turn_notes: Vec<TurnNotes>,
        }
        let Bytes {
            read, turn_notes, ..
        } = Bytes::deserialize(from)?;
        Ok(Self { read, turn_notes })
    }
}

/// Postcard does not apply `serde(default)` at EOF. Ask for one trailing field:
/// its slice reader gives no size hint for a tuple with fewer bytes left than
/// fields. For one field that is exactly zero bytes. Even one byte present must
/// decode as a complete field, never a partial attribution.
pub fn read_tail<'de, D, T>(from: D) -> Result<T, D::Error>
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
