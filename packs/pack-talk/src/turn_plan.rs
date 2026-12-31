//! What a post writes, as values: what stands (the conversation's turns, this machine's head, the roster) comes in,
//! the planned rows and head moves come out, or the refusal with its word. Nothing here reads a row or a clock.
//!
//! REWRITTEN FROM crates/oneiron/src/conversation/turn_actions.rs and session.rs, and the batch of
//! crates/oneiron/src/conversation_dag/writes.rs @ fc850abbb26 (the checks of the append itself are the ported
//! `conversation_shape::plan_append` and `turn_messages::check_message_joins_turn`): no queue of attempts and no
//! worker; a retry is a post that `regenerates`, a go-on a post that `continues`, a session ends by its quiet.

use crate::conversation_shape::{AppendAsk, ConversationShape, SessionPlacement, ShapeRecord, ShapeRefused};
use crate::forms::{Addressed, AskAgain, AskHow, End, Message, OnceFor, OnceScope, PartArgs, Turn, TurnPlacing};
use crate::stream_text::{split_text, split_text_count};
use crate::turn_messages::{MessageJoin, MessageRefused, check_message_joins_turn};
use crate::{keys, receipts, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Expected, RowKey};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

/// The purposes the ids of a turn, a message and a session are made under: from the act that wrote them, never
/// from their content.
pub const PURPOSE_TURN: Purpose = Purpose::new("talk.turn");
pub const PURPOSE_MESSAGE: Purpose = Purpose::new("talk.message");
pub const PURPOSE_SESSION: Purpose = Purpose::new("talk.session");

/// A turn that stands, with the messages it holds in order and the end on its last message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StandingTurn {
    pub id: Id,
    pub row: Turn,
    /// Not deleted and not erased.
    pub live: bool,
    pub messages: Vec<Id>,
    pub end: End,
    /// The turn's tail row as this reading found it; `None`: no post has gone on with the turn yet.
    pub tail: Option<TailRead>,
}

/// The tail row of a turn that was gone on with (`talk.turn.tail`), as a plan read it: the order of the turn's last
/// message as a number, and the row's version. The row holds no word of content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TailRead {
    pub last_order: u32,
    pub version: Id,
}

/// The tail row a post that goes on with a turn puts: the ONE row in which two such posts meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlannedTail {
    pub turn: Id,
    pub last_order: u32,
}

/// The key of a turn's tail row: the turn's kept key, then `/tail`, so the row goes with an erase of the turn.
pub fn tail_key(room: Id, turn: Id) -> RowKey {
    under_turn(crate::kinds::TURN_TAIL, room, turn, b"/tail")
}

/// The key of a parent's main-child row (`talk.line`): under the parent turn's kept key, so it goes with its erase.
pub fn line_key(room: Id, parent: Id) -> RowKey {
    under_turn(crate::kinds::LINE, room, parent, b"/line")
}

/// The key of a once-for lock (TALK-I5): under the ANSWERED turn's kept key, by author or for all, then its
/// generation. A lock names its answer; a lock whose answer was erased is never written again (it may stand at the
/// place of an act that is not this one's): the next post takes the next generation, and of two posts that read
/// the same generation absent the Store lets one land.
pub fn once_key(room: Id, once: OnceKey, generation: u32) -> RowKey {
    let by = match once {
        OnceKey::ByAuthor { author, .. } => [b"/once/".as_slice(), author.to_stored().as_slice()].concat(),
        OnceKey::InAll { .. } => b"/once/all".to_vec(),
    };
    let answered = match once {
        OnceKey::ByAuthor { answered, .. } | OnceKey::InAll { answered } => answered,
    };
    under_turn(crate::kinds::TURN_ONCE, room, answered, &[by.as_slice(), b"/".as_slice(), generation.to_be_bytes().as_slice()].concat())
}

/// The key of the once-for guard that hangs on the ANSWER: under the answer's kept key, so it goes with the
/// answer's erase. While it stands, the answer stands, whether this act is shown it or not.
pub fn answer_guard_key(room: Id, answer: Id) -> RowKey {
    under_turn(crate::kinds::TURN_ONCE, room, answer, b"/answers")
}

fn under_turn(table: Name, room: Id, turn: Id, suffix: &[u8]) -> RowKey {
    RowKey::new(table, [crate::kept_forms::turn_row_key(room, turn).key.as_slice(), suffix].concat())
}

/// The key of a session's close (`talk.session.closed`): the session's kept key, then `/closed`.
pub fn closed_key(room: Id, session: Id) -> RowKey {
    let conversation = crate::kept_forms::conversation_of(room);
    let key = core_pack_api::rows::conversation::session_key(conversation, core_pack_api::rows::conversation::SessionId(session)).key;
    RowKey::new(crate::kinds::SESSION_CLOSED, [key.as_slice(), b"/closed"].concat())
}

/// The key of this machine's head row for one room's conversation: under the conversation's kept key, so it goes
/// with the conversation's erase.
pub fn head_key(room: Id) -> RowKey {
    RowKey::new(crate::kinds::HEAD, [crate::kept_forms::conversation_row_key(room).key.as_slice(), b"/head"].concat())
}

/// One person on the roster of the room (or of the private thread the turn is written in), with their handles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterMember {
    pub person: Id,
    pub handles: Vec<String>,
}

/// A message the writer may quote, as the writer's own view gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quotable {
    pub turn: Id,
    /// The length of its text, in Unicode scalars.
    pub scalars: u32,
    /// The private thread it sits in (FIX 3127: such a message is quoted only inside that thread).
    pub private_thread: Option<Id>,
}

/// What stands when a write is planned.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Standing {
    pub turns: Vec<StandingTurn>,
    /// This machine's head.
    pub head: Option<Id>,
    /// The version of this machine's head row (`talk.head`) at this reading; `None`: no head row stands.
    pub head_version: Option<Id>,
    pub roster: Vec<RosterMember>,
    /// Aliases of current members on `roster`, matched only when no member shows a typed handle.
    pub roster_aliases: Vec<(Id, String)>,
    /// Sessions ended by `talk.session.close`.
    pub closed_sessions: BTreeSet<Id>,
    pub quotable: BTreeMap<Id, Quotable>,
    /// Turns a shown turn or the head names that this act is NOT shown (they stand unseen, or were erased: the
    /// pack cannot tell which). They stand in the shape as ids alone; no input may name one.
    pub unseen: BTreeSet<Id>,
    /// Turns read without the turns above them (row m3-talk-turn-plan-flat-in-old-vault: a post that reads the room
    /// by its index, not whole): their parent is not read, so their chain ends at them in the shape. A post walks the
    /// chain of its parent alone: a thread turn there is refused at itself, and a trunk turn's ancestors are trunk
    /// turns by the write rule (a trunk post follows a trunk turn: a named head is refused off it, and this machine's
    /// head never enters a thread), so the shape's checks answer as over the whole room.
    pub chain_cut: BTreeSet<Id>,
}

/// A message can identify its turn only when both are shown to this act.
enum ShownLink<'a> {
    Turn(&'a StandingTurn),
    Message(&'a Quotable),
    Neither,
}

impl Standing {
    fn shown_link(&self, id: Id) -> ShownLink<'_> {
        let live = |id| {
            self.turns
                .iter()
                .find(|held| held.id == id && held.live && !self.unseen.contains(&id))
        };
        if let Some(turn) = live(id) {
            ShownLink::Turn(turn)
        } else if let Some(message) = self.quotable.get(&id)
            && live(message.turn).is_some()
        {
            ShownLink::Message(message)
        } else {
            ShownLink::Neither
        }
    }

    fn shown_messages<'a>(
        &'a self,
        turn: &'a StandingTurn,
    ) -> impl DoubleEndedIterator<Item = Id> + 'a {
        turn.messages
            .iter()
            .copied()
            .filter(|m| self.quotable.contains_key(m))
    }

    /// The newest reply this act is shown, or the root if none. The index finds the same
    /// turn in `body::room_index::thread_tip`.
    pub fn thread_tip(&self, anchor: Id) -> Id {
        self.turns
            .iter()
            .filter(|t| t.live && t.row.thread == Some(anchor) && !self.unseen.contains(&t.id))
            .max_by_key(|t| (t.row.at, t.id))
            .map_or(anchor, |t| t.id)
    }

    /// This machine's head as this act reads it: `None` when its turn is not shown to this act.
    pub fn head_shown(&self) -> Option<Id> {
        self.head
            .filter(|&id| matches!(self.shown_link(id), ShownLink::Turn(_)))
    }
}

/// Where a row this machine holds was written: the machine its act was applied on, and when (its stamp).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WrittenOn {
    pub machine: Id,
    pub when: Moment,
}

/// This machine's head as the room's turns stand on it now, from its head row (`head`: the turn the row names and
/// where the row was written, this machine) and where each shown turn's row was written. The head row is this
/// machine's own and never travels (CHOICE[TALK-Q1] A); the turns do. So:
/// - a machine that holds turns of the room but no head row of its own (it never posted or moved the head there)
///   takes the newest shown turn of the trunk that moves a head, as the old engine adopted a received conversation's
///   newest turn once (crates/oneiron/src/conversation_dag/migration.rs @ main): its member's post names that Parent;
/// - a head row stands: a turn of the trunk written on ANOTHER machine after this machine set its head, that follows
///   the head, carries the head on (the newest such at each step), so a post here follows what the other machine
///   wrote on this line. A turn of this machine's own, and one written before its head was set (a head moved back on
///   purpose), never moves it.
///
/// A turn that moves a head is live, on the trunk, and neither a request turn nor a retry. `turns` are the turns
/// this act is shown, nothing else: an outsider shown no turn reads no head it did not read before.
pub fn head_on_this_machine(turns: &[StandingTurn], head: Option<(Id, WrittenOn)>, written: &BTreeMap<Id, WrittenOn>) -> Option<Id> {
    let moves = |turn: &&StandingTurn| turn.live && turn.row.thread.is_none() && turn.row.asks_again.is_none() && turn.row.regenerates.is_none();
    let Some((mut head, set)) = head else {
        return turns.iter().filter(moves).max_by_key(|turn| (turn.row.at, turn.id)).map(|turn| turn.id);
    };
    let from_elsewhere = |turn: &&StandingTurn| written.get(&turn.id).is_some_and(|on| on.machine != set.machine && on.when >= set.when);
    let mut best_child: BTreeMap<Id, (Moment, Id)> = BTreeMap::new();
    for turn in turns {
        if !moves(&turn) || !from_elsewhere(&turn) {
            continue;
        }
        let Some(parent) = turn.row.follows else {
            continue;
        };
        let cand = (turn.row.at, turn.id);
        best_child
            .entry(parent)
            .and_modify(|best| {
                if cand > *best {
                    *best = cand;
                }
            })
            .or_insert(cand);
    }
    let mut passed = BTreeSet::from([head]);
    while let Some(&(_, next)) = best_child.get(&head) {
        if !passed.insert(next) {
            break;
        }
        head = next;
    }
    Some(head)
}

/// The values of the keys a plan reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// `talk.message.split_at`, bytes.
    pub split_at: usize,
    /// `talk.session.idle_after`, in milliseconds.
    pub session_idle_after_ms: u64,
    pub ceilings: Ceilings,
}

/// The values of the two keys that bound the counts a caller chooses in one post.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ceilings {
    /// `talk.turn.addressed_max`.
    pub addressed_max: usize,
    /// `talk.turn.parts_max`.
    pub parts_max: usize,
}

/// The stream whose saved text a post writes, as the act that hands it over read its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamRead {
    pub writer: Id,
    pub stream: Id,
    /// The version of the stream's row at that reading.
    pub version: Id,
    /// The ONE turn the stream's row names from its begin on. A hand-over that writes the turn writes it under
    /// this id, never under an id of its own act; every other hand-over goes on with it.
    pub turn: Id,
    pub by: HandOver,
}

/// Which act hands a stream's saved text over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandOver {
    /// An append that brought the saved text past `talk.message.split_at`.
    Flush,
    Finish,
    Cancel,
    /// The firing of the stream's deadline: the pack's own act.
    IdleFiring,
}

/// What the hand-over of a stream's saved text comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HandedOver {
    Posted(Box<PostPlan>),
    /// The writer cancelled but the writer, recipients, links or quote no longer allow a post.
    /// Every row of the stream is deleted, nothing is posted, and the answer ends in `talk.dropped`.
    Dropped,
    /// The roster did not admit the writer or the addressed people. Keep the text and arm
    /// the same deadline again at `talk.stream.idle_after`.
    Waits,
}

/// Only cancel discards a draft on a roster refusal. Idle retries; finish and flush leave
/// the draft open and tell the writer why the text could not be posted.
pub fn plan_hand_over(standing: &Standing, ask: &PostAsk, limits: Limits) -> Result<HandedOver, PlanRefused> {
    match (plan_post(standing, ask, limits), ask.from_stream.map(|read| read.by)) {
        // A cancel is never stuck and never destroys what its writer can still post. A head this act is not shown
        // (`HeadHidden`) the writer moves off with talk.head.move: the cancel is refused and the text KEPT, as a
        // finish is. A link to a turn gone from this act's view (erased or hidden alike: the plan cannot and must not
        // tell which, and no act of the writer brings either back) or a turn already complete is gone for good: the
        // text is dropped, and the answer's word says so. So is a quote the plan refuses: its message is gone from
        // view, or the quote breaks a rule its fixed span and thread meet at every hand-over alike.
        (Err(PlanRefused::Link(_) | PlanRefused::Quote(_)), Some(HandOver::Cancel)) => {
            Ok(HandedOver::Dropped)
        }
        // Includes unresolved or ambiguous handles in drafts saved before resolution at begin.
        (Err(why), Some(by)) if why.word() == words::NOT_IN_ROOM => match by {
            HandOver::Cancel => Ok(HandedOver::Dropped),
            HandOver::IdleFiring => Ok(HandedOver::Waits),
            HandOver::Flush | HandOver::Finish => Err(why),
        },
        (plan, _) => plan.map(|plan| HandedOver::Posted(Box::new(plan))),
    }
}

/// A row the batch of a plan expects exactly as the plan read it: of two acts that planned from one reading, the
/// Store commits one and answers the other stale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExpectedRow {
    /// The stream's row at the version its end read: two finishes, or a finish and the idle firing, write one turn.
    Stream(StreamRead),
    /// This machine's head row is still at the version the plan read (`None`: none stood): of two posts on one
    /// head that both planned to move it, one commits; the other is planned again and lands as a second child that
    /// moves nothing.
    Head { room: Id, version: Option<Id> },
    /// The tail row of the turn a post goes on with is still at the version the plan read (`None`: none stood).
    /// Every such post puts that row, so two posts that continue one turn from one reading never take the same order.
    Tail { turn: Id, version: Option<Id> },
}

impl ExpectedRow {
    /// The Store's expectation this stands for, in `room`'s conversation: the row's key, and the version read or
    /// `Absent`.
    pub fn in_the_store(&self, room: Id) -> (RowKey, Expected) {
        let at = |version: &Option<Id>| version.map_or(Expected::Absent, Expected::Version);
        match self {
            ExpectedRow::Stream(read) => (crate::stream_text::stream_key(read.writer, read.stream), Expected::Version(read.version)),
            ExpectedRow::Head { room, version } => (head_key(*room), at(version)),
            ExpectedRow::Tail { turn, version } => (tail_key(room, *turn), at(version)),
        }
    }
}

/// A write of a turn, as the plan reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostAsk {
    pub writer: Id,
    pub at: Moment,
    /// The act's id: the turn's id is made from it, so a repeat of the act names the same turn.
    pub act: Id,
    pub placing: TurnPlacing,
    pub parts: Vec<PartArgs>,
    pub end: End,
    /// Set by `talk.turn.ask_again`: a request turn.
    pub asks_again: Option<AskAgain>,
    /// A request turn holds no text, and a post that carries a file may hold none; every other post holds some.
    pub may_be_empty: bool,
    /// Set by `talk.turn.job_end`: the new turn's named mark.
    pub mark: Option<crate::forms::TurnMark>,
    /// Set by a stream's end and by its flush: the stream's row as that act read it.
    pub from_stream: Option<StreamRead>,
}

/// One message a plan writes: its id, its row and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedMessage {
    pub id: Id,
    pub row: Message,
    pub text: String,
}

/// A key the batch expects no row under: the carrier of `once_for` (TALK-I5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnceKey {
    ByAuthor { answered: Id, author: Id },
    InAll { answered: Id },
}

/// What a post that passed writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostPlan {
    pub turn: Id,
    /// The turn's row; `None` for a post that `continues` a turn (it writes messages only).
    pub new_turn: Option<Turn>,
    pub messages: Vec<PlannedMessage>,
    pub session: Id,
    /// The session's record is written with this turn (the first turn after a quiet, or after a close).
    pub session_opens: bool,
    /// The conversation's record is born with this turn: its first.
    pub conversation_opens: bool,
    /// This machine's head after the act (`talk.head`), and whether the act moved it.
    pub head: Option<Id>,
    pub head_moved: bool,
    /// `talk.line`: the parent whose main child the new turn becomes.
    pub main_child: Option<(Id, Id)>,
    /// `talk.line`: the trunk turn whose thread gained this turn (its count and last time are made again).
    pub thread_gained: Option<Id>,
    pub expects_no_answer: Vec<OnceKey>,
    /// The rows the batch expects as this plan read them.
    pub expects_rows: Vec<ExpectedRow>,
    /// The tail row the batch puts: set by every post that goes on with a turn.
    pub tail: Option<PlannedTail>,
    /// The word the receipt ends in.
    pub word: Name,
}

/// Why a post is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanRefused {
    NothingToPost,
    Link(Cow<'static, str>),
    MissingHead {
        head: Id,
    },
    /// This machine's head is a turn the act is not shown while it is shown a trunk turn: mended by a head move.
    HeadHidden,
    NotInRoom(Id),
    /// A typed handle names nobody on the roster of the room (the handle as typed, its leading `@` taken off).
    HandleNamesNobody(String),
    /// A typed handle is carried by more than one member of the room: it names no one person.
    HandleNamesMany(String),
    /// The writer of a stream's saved text is no longer of the room when the stream's end or flush would post it.
    WriterLeftRoom(Id),
    AlreadyAnswered { first: Id },
    /// A once-for answer stands that this act is not shown: the refusal names no id.
    AnsweredOutOfSight,
    Shape(ShapeRefused),
    Message(MessageRefused),
    Quote(Cow<'static, str>),
    /// A count over the value of a Setting: the key that would let the act through, its value, what is counted.
    TooMany { key: Name, most: usize, what: &'static str },
}

impl PlanRefused {
    /// The declared word of the refusal.
    pub fn word(&self) -> Name {
        match self {
            PlanRefused::NothingToPost => words::NOTHING_TO_POST,
            PlanRefused::Link(_) | PlanRefused::HeadHidden | PlanRefused::Message(_) | PlanRefused::AnsweredOutOfSight => words::LINK_REFUSED,
            PlanRefused::NotInRoom(_) | PlanRefused::HandleNamesNobody(_) | PlanRefused::HandleNamesMany(_) | PlanRefused::WriterLeftRoom(_) => words::NOT_IN_ROOM,
            PlanRefused::AlreadyAnswered { .. } => words::ALREADY_ANSWERED,
            PlanRefused::MissingHead { .. } | PlanRefused::Shape(_) => words::SHAPE_REFUSED,
            PlanRefused::Quote(_) => words::QUOTE_REFUSED,
            PlanRefused::TooMany { .. } => words::TOO_MANY,
        }
    }
    /// The refusal's text. For `talk.already_answered` the first answer's id is the text after the last space.
    pub fn reason(&self) -> String {
        match self {
            PlanRefused::NothingToPost => "a post holds at least one part with text, or a file".into(),
            PlanRefused::Link(why) | PlanRefused::Quote(why) => why.to_string(),
            PlanRefused::MissingHead { head } => format!(
                "head is left out and the room holds turns: head takes the turn this post follows. The room's head now: {} (talk.read.room gives it as head).",
                head.to_hex()
            ),
            PlanRefused::HeadHidden => HEAD_HIDDEN.into(),
            PlanRefused::TooMany { key, most, what } => format!("{what} at most {most}: the Setting {key} holds that number"),
            PlanRefused::NotInRoom(person) => format!("a person addressed by id is not on the roster of the room: {}", person.to_hex()),
            PlanRefused::HandleNamesNobody(handle) => format!("a handle addressed names nobody on the roster of the room; address the person by id, or by the name they carry: {handle}"),
            PlanRefused::HandleNamesMany(handle) => format!("a handle addressed is carried by more than one person on the roster of the room; address the person by id: {handle}"),
            PlanRefused::WriterLeftRoom(person) => format!("the writer of a stream's saved text is no longer on the roster of the room, so the text is not posted; it stays saved under its writer, who drops it with talk.stream.cancel: {}", person.to_hex()),
            PlanRefused::AlreadyAnswered { first } => format!("the turn already has its one answer: {}", first.to_hex()),
            PlanRefused::AnsweredOutOfSight => "the turn already has its one answer, one this act is not shown".into(),
            PlanRefused::Shape(refused) => refused.reason().into(),
            PlanRefused::Message(refused) => refused.reason().into(),
        }
    }
}

/// The checks of a post that need no stored row: the body runs them before anything is read. A count over a
/// ceiling is refused with the key that holds the ceiling.
pub fn check_ask(placing: &TurnPlacing, parts: &[PartArgs], may_be_empty: bool, ceilings: Ceilings) -> Result<(), PlanRefused> {
    if placing.addressed.len() > ceilings.addressed_max {
        return Err(PlanRefused::TooMany { key: keys::TURN_ADDRESSED_MAX, most: ceilings.addressed_max, what: "a turn addresses" });
    }
    if parts.len() > ceilings.parts_max {
        return Err(PlanRefused::TooMany { key: keys::TURN_PARTS_MAX, most: ceilings.parts_max, what: "the parts of one post are" });
    }
    if placing.continues.is_some() && placing.regenerates.is_some() {
        return Err(PlanRefused::Link(
            "a post goes on with a turn or makes one again, not both".into(),
        ));
    }
    if placing.continues.is_some() && placing.once_for.is_some() {
        return Err(PlanRefused::Link(
            "a post that goes on with a turn writes no turn and carries no once_for".into(),
        ));
    }
    if !may_be_empty && parts.iter().all(|part| part.text.is_empty()) {
        return Err(PlanRefused::NothingToPost);
    }
    if parts.iter().filter_map(|part| part.quote).any(|quote| quote.start >= quote.end) {
        return Err(PlanRefused::Quote("quote span is empty or reversed".into()));
    }
    Ok(())
}

/// The people a turn addresses, resolved under the roster (shown names alone; see
/// [`resolve_addressed_with_aliases`] for two-step matching with aliases).
pub fn resolve_addressed(
    roster: &[RosterMember],
    addressed: &[Addressed],
) -> Result<Vec<Id>, PlanRefused> {
    resolve_addressed_with_aliases(roster, &[], addressed)
}

/// The people a turn addresses, resolved in two steps over `roster` and `aliases`:
/// a person named by id must be on `roster`; a typed handle (exact, with one leading `@` dropped)
/// matches shown names (`member.handles`) first, and only if no member shows it matches `aliases`
/// of members on `roster`. One member at the step that matched resolves to that member; more than
/// one is refused by name; none at both is refused by name. Each person once, in first-named order.
pub fn resolve_addressed_with_aliases(
    roster: &[RosterMember],
    aliases: &[(Id, String)],
    addressed: &[Addressed],
) -> Result<Vec<Id>, PlanRefused> {
    if addressed.is_empty() {
        return Ok(Vec::new());
    }
    let members: BTreeSet<Id> = roster.iter().map(|member| member.person).collect();
    let mut people = Vec::with_capacity(addressed.len());
    let mut named = BTreeSet::new();
    for one in addressed {
        let person = match one {
            Addressed::Person(person) => members
                .get(person)
                .copied()
                .ok_or(PlanRefused::NotInRoom(*person))?,
            Addressed::Handle(typed) => {
                let handle = typed.strip_prefix('@').unwrap_or(typed);
                if handle.is_empty() {
                    return Err(PlanRefused::HandleNamesNobody(String::new()));
                }
                let mut shown = roster
                    .iter()
                    .filter(|member| member.handles.iter().any(|held| held == handle))
                    .map(|member| member.person);
                match (shown.next(), shown.next()) {
                    (Some(person), None) => person,
                    (Some(_), Some(_)) => {
                        return Err(PlanRefused::HandleNamesMany(handle.to_string()));
                    }
                    (None, _) => {
                        let mut by_alias: Vec<Id> = aliases
                            .iter()
                            .filter(|(who, alias)| alias == handle && members.contains(who))
                            .map(|(who, _)| *who)
                            .collect();
                        by_alias.sort();
                        by_alias.dedup();
                        match by_alias.as_slice() {
                            [person] => *person,
                            [] => return Err(PlanRefused::HandleNamesNobody(handle.to_string())),
                            _ => return Err(PlanRefused::HandleNamesMany(handle.to_string())),
                        }
                    }
                }
            }
        };
        if named.insert(person) {
            people.push(person);
        }
    }
    Ok(people)
}

pub(crate) const CONTINUED_NOT_SHOWN: &str =
    "continues names no turn this act is shown in this room";

/// Addressing belongs to the turn, not its messages. An exact replay after resolution
/// adds nothing; the continued turn's row is never rewritten.
pub(crate) fn check_continued_address(turn: &Turn, addressed: &[Id]) -> Result<(), PlanRefused> {
    if !addressed.is_empty() && addressed != turn.addressed_to {
        return Err(PlanRefused::Link(
            "continues cannot change the people addressed; start a new turn to change recipients"
                .into(),
        ));
    }
    Ok(())
}

/// The first answer that stands in the way of a post with `once_for` (TALK-I5): an answer of the same author to
/// the same turn (either scope), and for scope all also an answer of anybody posted with scope all. "First" is by
/// time, then id.
pub fn first_answer(turns: &[StandingTurn], once: OnceFor, author: Id) -> Option<Id> {
    turns
        .iter()
        .filter(|turn| turn.live)
        .filter(|turn| turn.row.once_for.is_some_and(|held| held.turn == once.turn && (turn.row.author == author || (once.scope == OnceScope::All && held.scope == OnceScope::All))))
        .min_by_key(|turn| (turn.row.at, turn.id))
        .map(|turn| turn.id)
}

/// The session a turn written at `at` sits in: the session of the room's latest turn while it is not closed and
/// the quiet since that turn is at most `idle_after_ms`; else none, and the turn opens a new one. Refuses nothing.
// CHOICE[TALK-session-age]: the 12 h age of a session is not carried; a session ends by its quiet or by a close.
pub fn open_session(standing: &Standing, at: Moment, idle_after_ms: u64) -> Option<Id> {
    let last = standing.turns.iter().filter(|turn| turn.live).max_by_key(|turn| (turn.row.at, turn.id))?;
    let quiet = at.0.saturating_sub(last.row.at.0);
    (!standing.closed_sessions.contains(&last.row.session) && quiet <= idle_after_ms).then_some(last.row.session)
}

/// The id of the turn an act writes, and of the `index`-th message that act writes. Both are made from the ACT:
/// never from a count of the messages a machine holds, so two machines that go on with one turn make two ids.
pub fn turn_id(act: Id) -> Id {
    Id::of(PURPOSE_TURN, &[act.to_stored().as_slice()])
}
pub fn message_id(act: Id, index: u32) -> Id {
    Id::of(PURPOSE_MESSAGE, &[act.to_stored().as_slice(), index.to_be_bytes().as_slice()])
}

fn shape_of(standing: &Standing) -> Result<ConversationShape, PlanRefused> {
    ConversationShape::new(standing.turns.iter().map(|turn| ShapeRecord {
        id: turn.id,
        parent: turn.row.follows.filter(|_| !standing.chain_cut.contains(&turn.id)),
        thread: turn.row.thread.is_some(),
        live: turn.live,
        placement: Some(SessionPlacement::Ordinary { session: turn.row.session }),
        at: turn.row.at.0,
    }))
    .map_err(PlanRefused::Shape)
}

/// For a wrong head when this act is not shown the room's head either.
const HEAD_NOT_SHOWN: &str = "head names no turn this act is shown in this room; a post with no head goes on from this machine's head";

/// The one text of a post with no head (or a stream's whose named head is not shown) while this machine's head is a
/// turn this act is not shown: it names the way off, never that turn's id or whether it stands.
const HEAD_HIDDEN: &str = "the room's head is a turn this post is not shown; move the head with talk.head.move from none (or from the head your read names) onto a turn you are shown, then post naming it as the head";

fn message_in_turn_field(field: &str, message: &Quotable) -> PlanRefused {
    PlanRefused::Link(
        format!(
            "{field} names a message; it takes a turn. That message's turn: {}.",
            message.turn.to_hex()
        )
        .into(),
    )
}

/// One refusal for a turn that stands unseen, was erased or never was.
fn standing_turn<'a>(
    standing: &'a Standing,
    id: Id,
    field: &str,
    missing: &'static str,
) -> Result<&'a StandingTurn, PlanRefused> {
    match standing.shown_link(id) {
        ShownLink::Turn(turn) => Ok(turn),
        ShownLink::Message(message) => Err(message_in_turn_field(field, message)),
        ShownLink::Neither => Err(PlanRefused::Link(missing.into())),
    }
}

fn standing_message<'a>(
    standing: &'a Standing,
    id: Id,
    field: &str,
    missing: &'static str,
) -> Result<&'a Quotable, Cow<'static, str>> {
    let turn = match standing.shown_link(id) {
        ShownLink::Message(message) => return Ok(message),
        ShownLink::Neither => return Err(missing.into()),
        ShownLink::Turn(turn) => turn,
    };
    let messages: Vec<_> = standing.shown_messages(turn).collect();
    let prefix = format!("{field} names a turn; it takes a message.");
    let Some(last) = messages.last() else {
        return Err(format!("{prefix} That turn holds no message.").into());
    };
    const LIMIT: usize = 8;
    let mut list = messages
        .iter()
        .take(LIMIT)
        .map(Id::to_hex)
        .collect::<Vec<_>>()
        .join(", ");
    if messages.len() > LIMIT {
        list.push_str(&format!(" and {} more", messages.len() - LIMIT));
    }
    Err(format!(
        "{prefix} The messages of that turn: {list}. Its last: {}.",
        last.to_hex()
    )
    .into())
}

fn complete_turn(standing: &Standing, turn: &StandingTurn) -> PlanRefused {
    let prefix = "continues names a turn that is complete. It takes the writer's own turn \
                  that ended Incomplete. To say more, post a new turn";
    let reason = match standing.shown_messages(turn).next_back() {
        Some(last) => format!(
            "{prefix}: leave continues out, and set answers to {} to answer that turn.",
            last.to_hex()
        ),
        None => format!("{prefix} and leave continues out."),
    };
    PlanRefused::Link(reason.into())
}

/// The texts of the messages one part becomes: its text split at the bound. A part with no text becomes no message,
/// save one that quotes: its one message of no text carries the quote.
pub fn pieces_of(part: &PartArgs, split_at: usize) -> Vec<&str> {
    if part.text.is_empty() && part.quote.is_some() {
        return vec![""];
    }
    split_text(&part.text, split_at)
}

/// How many messages [`pieces_of`] makes of a part, with none of the texts collected.
pub fn pieces_count(part: &PartArgs, split_at: usize) -> usize {
    if part.text.is_empty() && part.quote.is_some() {
        return 1;
    }
    split_text_count(&part.text, split_at)
}

/// The messages a write gives a turn: each part's pieces ([`pieces_of`]), each going on from the one before; a
/// part's quote sits on its first piece, and the last message carries the end. A message's `order` is its place in
/// the turn as the writer's machine read it (`first_order` on); readers order a turn's messages by order, then id.
fn plan_messages(ask: &PostAsk, answers: Option<Id>, turn: Id, first_order: u32, mut parent: Option<Id>, split_at: usize) -> Vec<PlannedMessage> {
    let mut messages: Vec<PlannedMessage> = Vec::new();
    for part in &ask.parts {
        for (piece_of_part, text) in pieces_of(part, split_at).into_iter().enumerate() {
            let index = messages.len() as u32;
            let id = message_id(ask.act, index);
            let row = Message { turn, order: first_order.saturating_add(index), parent, answers, quote: part.quote.filter(|_| piece_of_part == 0), end: None };
            messages.push(PlannedMessage { id, row, text: text.to_string() });
            parent = Some(id);
        }
    }
    // A post of files alone: one message of no text holds its place in the turn, and is what an answer to it names.
    if messages.is_empty() && ask.asks_again.is_none() {
        let id = message_id(ask.act, 0);
        let row = Message { turn, order: first_order, parent, answers, quote: None, end: None };
        messages.push(PlannedMessage { id, row, text: String::new() });
    }
    if let Some(last) = messages.last_mut() {
        last.row.end = Some(ask.end);
    }
    messages
}

fn check_quotes(ask: &PostAsk, placing: &TurnPlacing, standing: &Standing, shape: &ConversationShape) -> Result<(), PlanRefused> {
    for quote in ask.parts.iter().filter_map(|part| part.quote) {
        let quoted = standing_message(
            standing,
            quote.message,
            "quote",
            "quote names no message the writer reads in this room",
        )
        .map_err(PlanRefused::Quote)?;
        if quote.end > quoted.scalars {
            return Err(PlanRefused::Quote(
                "quote span is outside the quoted text".into(),
            ));
        }
        if quoted.private_thread.is_some() && quoted.private_thread != placing.thread {
            return Err(PlanRefused::Quote(
                "a private thread's message is quoted only inside that thread".into(),
            ));
        }
        if !shape
            .branch_reads(placing.head, quoted.turn)
            .map_err(PlanRefused::Shape)?
        {
            return Err(PlanRefused::Quote(
                "quote names a message on a branch this turn does not read from".into(),
            ));
        }
    }
    Ok(())
}

/// The root of the thread a post appends to: it names a `thread` and no `head`, so it follows that thread's tip. A post
/// that goes on with a turn follows nothing, and one that makes a turn again names what it follows.
pub(crate) fn thread_appended_to(placing: &TurnPlacing) -> Option<Id> {
    placing.thread.filter(|_| {
        placing.head.is_none() && placing.continues.is_none() && placing.regenerates.is_none()
    })
}

/// The plan of one post: every check in order, then every row it writes. `standing` is read as it stood at the
/// act's moment; the batch that carries the plan expects every row of `expects_rows` as it was read (the head it
/// moves, the stream it ends or flushes, the tail of a turn it goes on with) and no row under `expects_no_answer`.
pub fn plan_post(standing: &Standing, ask: &PostAsk, limits: Limits) -> Result<PostPlan, PlanRefused> {
    // A trunk post with no head, by a writer not shown this machine's head, goes on from that head: so nobody is
    // told an id they were not shown, and nobody is stuck. A head the input names is one this act is shown. A
    // stream's begin does not judge its head. At hand-over, when this act is not shown it
    // (unseen, erased or never there alike), the saved text goes on from this machine's head.
    // THE STRICT LINE (the lead's ruling, talk-7 line 2): a post never follows a head this act is not shown when the
    // act is shown a turn of the trunk to move the head onto. It is refused before the commit, alike for a head that
    // stands unseen and one that was erased, so the commit never tells which. Only an act shown NO turn of the trunk
    // (a room after a member joined from now on) goes on from this machine's head: else no post could ever land.
    let mut placing = ask.placing.clone();
    // Resolve before checking the parent and the branch read by quotes. A wrong-kind or
    // unseen thread still reaches the usual link and shape checks below.
    if let Some(anchor) = thread_appended_to(&placing)
        && let ShownLink::Turn(root) = standing.shown_link(anchor)
        && root.row.thread.is_none()
    {
        placing.head = Some(standing.thread_tip(anchor));
    }
    let named_head = placing.head.map(|id| standing.shown_link(id));
    let named_not_shown = placing.head.is_some() && !matches!(named_head, Some(ShownLink::Turn(_)));
    // A stream with no head goes on from this machine's head, shown or not (else, in a room
    // whose head is shown, both its ends met "a nonempty conversation requires a parent" for ever).
    let take_the_machines = (placing.head.is_none() && (standing.head_shown().is_none() || ask.from_stream.is_some())) || (named_not_shown && ask.from_stream.is_some());
    let shown_a_trunk_turn = standing.turns.iter().any(|turn| turn.live && turn.row.thread.is_none() && !standing.unseen.contains(&turn.id));
    let on_a_head_not_shown = placing.thread.is_none() && take_the_machines && standing.head.is_some() && standing.head_shown().is_none() && shown_a_trunk_turn;
    if placing.thread.is_none() && take_the_machines {
        placing.head = standing.head;
    }
    // A stream's begin reads no message either: an answered message this act is not shown at the hand-over is left
    // off its turn (a post by hand that names one is refused below).
    if ask.from_stream.is_some() && placing.answers.is_some_and(|message| !standing.quotable.contains_key(&message)) {
        placing.answers = None;
    }
    let placing = &placing;
    // A post by hand: the plan judges no permission. The Gate judged the writer's power at the room's place, and
    // Scope narrows what the act reads; the roster is read for the people ADDRESSED alone.
    // NEED[ROSTER]: a stream's saved text is different. It was written down earlier, by a writer who may have left
    // the room's roster since (the Gate judges the POWER of `finish`, `cancel` and `append` at the room's place,
    // not the roster), and `talk.stream.end_idle` is the pack's own act, where no writer is judged at all. So for
    // these the roster is read as a value, first of all checks, and a writer who is no longer of the room posts
    // nothing (`plan_hand_over` says what becomes of the text).
    if ask.from_stream.is_some() && !standing.roster.iter().any(|member| member.person == ask.writer) {
        return Err(PlanRefused::WriterLeftRoom(ask.writer));
    }
    check_ask(&ask.placing, &ask.parts, ask.may_be_empty, limits.ceilings)?;
    if named_not_shown && ask.from_stream.is_none() {
        if let Some(ShownLink::Message(message)) = named_head {
            return Err(message_in_turn_field("head", message));
        }
        let reason = match standing.head_shown() {
            Some(head) => format!(
                "head names no turn this act is shown in this room. The room's head now: {}.",
                head.to_hex()
            )
            .into(),
            None => HEAD_NOT_SHOWN.into(),
        };
        return Err(PlanRefused::Link(reason));
    }
    if on_a_head_not_shown {
        return Err(PlanRefused::HeadHidden);
    }
    if let Some(message) = placing.answers {
        standing_message(
            standing,
            message,
            "answers",
            "answers names no message this act is shown in this room",
        )
        .map_err(PlanRefused::Link)?;
    }
    let mut expects_rows: Vec<ExpectedRow> = ask.from_stream.map(ExpectedRow::Stream).into_iter().collect();
    let addressed_to = resolve_addressed_with_aliases(
        &standing.roster,
        &standing.roster_aliases,
        &placing.addressed,
    )?;
    let shape = shape_of(standing)?;
    check_quotes(ask, placing, standing, &shape)?;

    if let Some(continued) = placing.continues {
        // Further messages of the SAME turn: the writer's own, still incomplete; no turn, no head move, no session.
        let turn = standing_turn(standing, continued, "continues", CONTINUED_NOT_SHOWN)?;
        check_continued_address(&turn.row, &addressed_to)?;
        if turn.end == End::Complete {
            return Err(complete_turn(standing, turn));
        }
        // The next order is the tail's last + 1 when a tail stands: a message this act is not shown keeps its order.
        let shown = u32::try_from(turn.messages.len()).unwrap_or(u32::MAX);
        let first_order = turn.tail.map_or(shown, |tail| tail.last_order.saturating_add(1).max(shown));
        let messages = plan_messages(ask, placing.answers, turn.id, first_order, turn.messages.last().copied(), limits.split_at);
        let held = BTreeSet::new();
        for message in &messages {
            let join = MessageJoin { writer: ask.writer, turn: turn.id, turn_author: Some(turn.row.author), parent_turn: message.row.parent.map(|_| Some(turn.id)), order: message.row.order };
            check_message_joins_turn(&join, &held).map_err(PlanRefused::Message)?;
        }
        // The ONE row two posts that go on with this turn meet in: each puts the tail and expects it as it read it.
        expects_rows.push(ExpectedRow::Tail { turn: turn.id, version: turn.tail.map(|tail| tail.version) });
        let tail = Some(PlannedTail { turn: turn.id, last_order: messages.last().map_or(first_order.saturating_sub(1), |message| message.row.order) });
        return Ok(PostPlan { turn: turn.id, new_turn: None, messages, session: turn.row.session, session_opens: false, conversation_opens: false, head: standing.head, head_moved: false, main_child: None, thread_gained: None, expects_no_answer: Vec::new(), expects_rows, tail, word: receipts::CONTINUED });
    }

    if let Some(old) = placing.regenerates {
        // TALK-I7: a retry never replaces. The old turn stays; only its own author makes it again.
        let old = standing_turn(
            standing,
            old,
            "regenerates",
            "regenerates names no turn this act is shown in this room",
        )?;
        if old.row.author != ask.writer {
            return Err(PlanRefused::Link(
                "a turn is made again by its own author".into(),
            ));
        }
        // Kept from the old turn actions: on the trunk the new turn is a sibling of the old one at ITS parent; in a
        // thread it hangs off the old turn, in that thread.
        let (parent, thread) = if old.row.thread.is_some() { (Some(old.id), old.row.thread) } else { (old.row.follows, None) };
        if placing.head != parent || placing.thread != thread {
            return Err(PlanRefused::Link(
                "a turn made again follows the old turn's parent (in a thread: the old turn, in its thread)".into(),
            ));
        }
    }
    let mut expects_no_answer = Vec::new();
    if let Some(once) = placing.once_for {
        standing_turn(
            standing,
            once.turn,
            "once_for.turn",
            "once_for names no turn this act is shown in this room",
        )?;
        if let Some(first) = first_answer(&standing.turns, once, ask.writer) {
            return Err(PlanRefused::AlreadyAnswered { first });
        }
        expects_no_answer.push(OnceKey::ByAuthor { answered: once.turn, author: ask.writer });
        if once.scope == OnceScope::All {
            expects_no_answer.push(OnceKey::InAll { answered: once.turn });
        }
    }
    if let Some(anchor) = placing.thread {
        // A thread hangs off a trunk turn, and a reply in it follows that turn or a turn of the same thread.
        let root = standing_turn(
            standing,
            anchor,
            "thread",
            "thread names no turn this act is shown in this room",
        )?;
        if root.row.thread.is_some() {
            return Err(PlanRefused::Shape(ShapeRefused::ThreadOffTrunk));
        }
        let follows = placing.head.ok_or(PlanRefused::Shape(ShapeRefused::ParentRequired))?;
        if follows != anchor {
            let Some(ShownLink::Turn(parent)) = named_head else {
                return Err(PlanRefused::Link(HEAD_NOT_SHOWN.into()));
            };
            if parent.row.thread != Some(anchor) {
                return Err(PlanRefused::Shape(ShapeRefused::ReplyOffThread));
            }
        }
    }

    // A stream's turn is the one its row names from the begin on; any other turn is named from its act.
    let turn = ask.from_stream.map_or_else(|| turn_id(ask.act), |read| read.turn);
    let (session, session_opens) = match open_session(standing, ask.at, limits.session_idle_after_ms) {
        Some(session) => (session, false),
        None => (Id::of(PURPOSE_SESSION, &[turn.to_stored().as_slice()]), true),
    };
    // TALK-I2: the trunk's head moves only from the head the writer read, and a thread never moves it. A post on
    // an older head is a second child of that turn (TALK-I1) and moves nothing.
    // Kept from the old turn actions: a retry's turn and a request to go on or to make again leave the head where
    // it is; the reader moves it with `talk.head.move`.
    let advance = placing.thread.is_none() && placing.head == standing.head && placing.regenerates.is_none() && ask.asks_again.is_none();
    let append = AppendAsk { id: turn, parent: placing.head, thread: placing.thread.is_some(), advance, head: standing.head, placement: Some(SessionPlacement::Ordinary { session }) };
    if placing.head.is_none()
        && placing.thread.is_none()
        && placing.continues.is_none()
        && placing.regenerates.is_none()
        && ask.from_stream.is_none()
        && let Some(head) = standing.head_shown()
    {
        return Err(PlanRefused::MissingHead { head });
    }
    let appended = shape.plan_append(&append).map_err(PlanRefused::Shape)?;
    if advance {
        expects_rows.push(ExpectedRow::Head { room: placing.room, version: standing.head_version });
    }
    let messages = plan_messages(ask, placing.answers, turn, 0, None, limits.split_at);
    let row = Turn {
        room: placing.room,
        session,
        author: ask.writer,
        at: ask.at,
        follows: placing.head,
        thread: placing.thread,
        answers: placing.answers,
        addressed_to,
        once_for: placing.once_for,
        regenerates: placing.regenerates,
        asks_again: ask.asks_again,
        started_session: placing.started_session,
        end: ask.end,
        mark: ask.mark,
    };
    let word = if ask.asks_again.is_some() {
        receipts::ASKED_AGAIN
    } else if placing.regenerates.is_some() {
        receipts::REGENERATED
    } else if ask.end == End::Incomplete {
        receipts::INCOMPLETE
    } else {
        receipts::POSTED
    };
    Ok(PostPlan { turn, new_turn: Some(row), messages, session, session_opens, conversation_opens: standing.turns.is_empty(), head: appended.head, head_moved: advance, main_child: appended.mark, thread_gained: placing.thread, expects_no_answer, expects_rows, tail: None, word })
}

/// What `talk.head.move` writes: this machine's head, and the main child of each parent on the way to it that the
/// act is shown (`talk.line`). The head moves only from the head the writer read (TALK-I2), to a live turn of the trunk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeadMovePlan {
    pub head: Id,
    pub main_children: Vec<(Id, Id)>,
    /// The version of this machine's head row the plan read (`None`: none stood): the batch expects the row at
    /// `head_key` exactly so, and of two moves planned from one reading the Store lets one land.
    pub head_version_read: Option<Id>,
    /// Every mark of the main line to `head` is in `main_children`: none was left unwritten under a parent the act is
    /// not shown (q117 of row m3-talk-other-verbs-flat-in-old-vault: the next move may then write only what differs).
    pub line_whole: bool,
}

/// A head move requires the head the writer read, a shown turn and a valid main line.
pub fn plan_head_move(
    standing: &Standing,
    from: Option<Id>,
    to: Id,
) -> Result<HeadMovePlan, (Name, String)> {
    // The head as this act reads it: `None` when its turn is not shown, so a move from none is the way off it.
    if standing.head_shown() != from {
        return Err((words::STALE_HEAD, ShapeRefused::StaleHead.reason().into()));
    }
    let shape = shape_of(standing).map_err(|refused| {
        (
            refused.word(),
            "the conversation's records do not make a shape".into(),
        )
    })?;
    let turn = standing_turn(
        standing,
        to,
        "head.move",
        "head.move names no turn this act is shown in this room",
    )
    .map_err(|refused| (refused.word(), refused.reason()))?;
    if turn.row.thread.is_some() {
        return Err((
            words::SHAPE_REFUSED,
            ShapeRefused::HeadEntersThread.reason().into(),
        ));
    }
    let line = shape
        .main_line_to(to)
        .map_err(|refused| (words::SHAPE_REFUSED, refused.reason().into()))?;
    // The line is this act's own view: no mark under a parent it is not shown (it stands unseen or was erased
    // alike), so the move lands the same for both and writes nothing under a turn its mover cannot read.
    let marks = line.marks.len();
    let main_children: Vec<(Id, Id)> = line.marks.into_iter().filter(|(parent, _)| !standing.unseen.contains(parent)).collect();
    let line_whole = main_children.len() == marks;
    Ok(HeadMovePlan { head: to, main_children, head_version_read: standing.head_version, line_whole })
}

/// The request turn of `talk.turn.ask_again`: no text; it follows the head the caller's machine reads, sits in
/// the old turn's thread and addresses the old turn's author. It calls nobody: the author's seat hears it. It
/// moves no head (the old turn actions queued an attempt and left the head where it was).
pub fn ask_again(standing: &Standing, writer: Id, at: Moment, act: Id, room: Id, ask: AskAgain) -> Result<PostAsk, PlanRefused> {
    let old = standing_turn(
        standing,
        ask.turn,
        "ask_again",
        "ask_again names no turn this act is shown in this room",
    )?;
    // Kept from the old turn actions: the turn holds a reply (a request turn holds none), and only an incomplete
    // reply is gone on with.
    if old.messages.is_empty() {
        return Err(PlanRefused::Link(
            "the turn holds no reply to go on with or to make again".into(),
        ));
    }
    if ask.how == AskHow::GoOn && old.end == End::Complete {
        return Err(PlanRefused::Link(
            "the reply is complete; only a retry acts on it".into(),
        ));
    }
    let placing = TurnPlacing {
        room,
        thread: old.row.thread,
        head: old.row.thread.map(|anchor| standing.thread_tip(anchor)).or(standing.head_shown()),
        answers: old.messages.last().copied(),
        addressed: vec![Addressed::Person(old.row.author)],
        once_for: None,
        continues: None,
        regenerates: None,
        started_session: None,
    };
    Ok(PostAsk { writer, at, act, placing, parts: Vec::new(), end: End::Complete, asks_again: Some(ask), may_be_empty: true, mark: None, from_stream: None })
}

#[cfg(test)]
mod link_refusal_tests {
    use super::*;
    use crate::forms::QuoteArgs;
    use crate::tests::{LIMITS, ask, id, placing, posted, room};
    use proptest::prelude::*;

    type Failure = (Name, String);

    fn failure(why: PlanRefused) -> Failure {
        (why.word(), why.reason())
    }

    fn refused(standing: &Standing, placing: TurnPlacing) -> PlanRefused {
        plan_post(standing, &ask(1, 9, 10, placing, "more"), LIMITS).unwrap_err()
    }

    fn message_fields(standing: &Standing, target: Id) -> [(&'static str, Failure); 2] {
        let mut answer = placing(None);
        answer.answers = Some(target);
        let mut quote = ask(1, 9, 10, placing(None), "look");
        quote.parts[0].quote = Some(QuoteArgs {
            message: target,
            start: 0,
            end: 1,
        });
        [
            ("answers", failure(refused(standing, answer))),
            (
                "quote",
                failure(plan_post(standing, &quote, LIMITS).unwrap_err()),
            ),
        ]
    }

    fn turn_fields(standing: &Standing, target: Id) -> [(&'static str, Failure); 7] {
        let post = |placing| failure(refused(standing, placing));
        let once = OnceFor {
            turn: target,
            scope: OnceScope::All,
        };
        let again = AskAgain {
            turn: target,
            how: AskHow::MakeAgain,
        };
        let request = ask_again(
            standing,
            id(1),
            Moment(10),
            id(99),
            placing(None).room,
            again,
        );
        let moved = plan_head_move(standing, standing.head_shown(), target);
        [
            ("head", post(placing(Some(target)))),
            (
                "continues",
                post(TurnPlacing {
                    continues: Some(target),
                    ..placing(None)
                }),
            ),
            (
                "regenerates",
                post(TurnPlacing {
                    regenerates: Some(target),
                    ..placing(None)
                }),
            ),
            (
                "once_for.turn",
                post(TurnPlacing {
                    once_for: Some(once),
                    ..placing(None)
                }),
            ),
            (
                "thread",
                post(TurnPlacing {
                    thread: Some(target),
                    ..placing(None)
                }),
            ),
            ("ask_again", failure(request.unwrap_err())),
            ("head.move", moved.unwrap_err()),
        ]
    }

    #[test]
    fn answers_and_quote_given_turn_id_list_shown_messages_and_last() {
        let mut standing = room();
        let mut post = ask(1, 1, 1, placing(None), "part");
        post.parts = vec![post.parts[0].clone(); 10];
        let said = posted(&mut standing, &post);
        let again = AskAgain {
            turn: said.turn,
            how: AskHow::MakeAgain,
        };
        let request = ask_again(
            &standing,
            id(2),
            Moment(2),
            id(99),
            post.placing.room,
            again,
        )
        .unwrap();
        let empty = posted(&mut standing, &request);
        let first = said.messages[..8]
            .iter()
            .map(|m| m.id.to_hex())
            .collect::<Vec<_>>()
            .join(", ");
        let last = said.messages[9].id.to_hex();
        let list = format!("The messages of that turn: {first} and 2 more. Its last: {last}.");
        for (turn, detail) in [
            (said.turn, list.as_str()),
            (empty.turn, "That turn holds no message."),
        ] {
            for (field, (word, why)) in message_fields(&standing, turn) {
                let expected = if field == "answers" {
                    "talk.link_refused"
                } else {
                    "talk.quote_refused"
                };
                assert_eq!(word.as_str(), expected);
                assert_eq!(
                    why,
                    format!("{field} names a turn; it takes a message. {detail}")
                );
            }
        }
    }

    #[test]
    fn turn_fields_given_message_id_name_the_owning_turn() {
        let mut standing = room();
        let said = posted(&mut standing, &ask(1, 1, 1, placing(None), "first"));
        posted(
            &mut standing,
            &ask(1, 2, 2, placing(Some(said.turn)), "new head"),
        );
        for (field, (word, why)) in turn_fields(&standing, said.messages[0].id) {
            assert_eq!(word.as_str(), "talk.link_refused");
            assert_eq!(
                why,
                format!(
                    "{field} names a message; it takes a turn. That message's turn: {}.",
                    said.turn.to_hex()
                )
            );
        }
    }

    #[test]
    fn continues_on_complete_turn_names_last_message_and_advises_new_turn() {
        let mut standing = room();
        let mut post = ask(1, 1, 1, placing(None), "part");
        post.parts = vec![post.parts[0].clone(); 3];
        let said = posted(&mut standing, &post);
        let mut more = placing(None);
        more.continues = Some(said.turn);
        standing.quotable.remove(&said.messages[2].id);
        let why = refused(&standing, more.clone());
        assert_eq!(why.word().as_str(), "talk.link_refused");
        assert_eq!(
            why.reason(),
            format!(
                "continues names a turn that is complete. It takes the writer's own turn that ended Incomplete. To say more, post a new turn: leave continues out, and set answers to {} to answer that turn.",
                said.messages[1].id.to_hex()
            )
        );
        standing.quotable.clear();
        let why = refused(&standing, more);
        assert_eq!(why.word().as_str(), "talk.link_refused");
        assert_eq!(
            why.reason(),
            "continues names a turn that is complete. It takes the writer's own turn that ended Incomplete. To say more, post a new turn and leave continues out."
        );
    }

    #[test]
    fn missing_or_wrong_head_names_shown_head_and_omits_misleading_advice() {
        let mut standing = room();
        let head = posted(&mut standing, &ask(1, 1, 1, placing(None), "root")).turn;
        let missing = refused(&standing, placing(None));
        assert_eq!(missing, PlanRefused::MissingHead { head });
        assert_eq!(missing.word().as_str(), "talk.shape_refused");
        assert_eq!(
            missing.reason(),
            format!(
                "head is left out and the room holds turns: head takes the turn this post follows. The room's head now: {} (talk.read.room gives it as head).",
                head.to_hex()
            )
        );
        let thread = TurnPlacing {
            thread: Some(head),
            ..placing(None)
        };
        let plan = plan_post(&standing, &ask(1, 9, 10, thread, "more"), LIMITS).unwrap();
        assert_eq!(plan.new_turn.unwrap().follows, Some(head));
        let wrong = placing(Some(id(77)));
        let why = refused(&standing, wrong.clone());
        assert_eq!(why.word().as_str(), "talk.link_refused");
        assert_eq!(
            why.reason(),
            format!(
                "head names no turn this act is shown in this room. The room's head now: {}.",
                head.to_hex()
            )
        );
        standing.unseen.insert(head);
        let why = refused(&standing, wrong.clone());
        assert_eq!(why.word().as_str(), "talk.link_refused");
        assert_eq!(
            why.reason(),
            "head names no turn this act is shown in this room; a post with no head goes on from this machine's head"
        );
        standing.unseen.clear();
        standing.turns[0].live = false;
        assert_eq!(refused(&standing, wrong), why);
    }

    proptest! {
        #[test]
        fn link_refusals_never_leak_unseen_or_erased_ids(
            shown in prop::collection::vec(any::<bool>(), 1..14)
        ) {
            let mut standing = room();
            let hidden = posted(&mut standing, &ask(1, 1, 1, placing(None), "unseen"));
            let old = ask(1, 2, 2, placing(Some(hidden.turn)), "erased");
            let erased = posted(&mut standing, &old);
            let mut post = ask(1, 3, 3, placing(Some(erased.turn)), "shown");
            post.parts = vec![post.parts[0].clone(); shown.len()];
            let live = posted(&mut standing, &post);
            // Even a lingering message entry cannot reveal a hidden or dead owner.
            standing.unseen.insert(hidden.turn);
            standing.turns[1].live = false;
            let mut allowed = vec![live.turn.to_hex()];
            for (message, visible) in live.messages.iter().zip(shown) {
                if visible {
                    allowed.push(message.id.to_hex());
                } else {
                    standing.quotable.remove(&message.id);
                }
            }
            let unknown = id(77);
            let turns = turn_fields(&standing, unknown);
            let messages = message_fields(&standing, unknown);
            for target in [hidden.turn, erased.turn, hidden.messages[0].id, erased.messages[0].id] {
                prop_assert_eq!(&turn_fields(&standing, target), &turns);
                prop_assert_eq!(&message_fields(&standing, target), &messages);
            }
            let more = TurnPlacing { continues: Some(live.turn), ..placing(None) };
            let reasons = turns.into_iter()
                .chain(messages)
                .chain(message_fields(&standing, live.turn))
                .chain(turn_fields(&standing, live.messages[0].id))
                .map(|(_, (_, why))| why)
                .chain([
                    refused(&standing, more).reason(),
                    refused(&standing, placing(None)).reason(),
                ]);
            for why in reasons {
                for hex in why.split(|c: char| !c.is_ascii_hexdigit()) {
                    if hex.len() == allowed[0].len() {
                        prop_assert!(allowed.iter().any(|id| id == hex), "unknown id in {}", why);
                    }
                }
            }
        }
    }
}
