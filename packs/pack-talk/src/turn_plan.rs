//! What a post writes, as values: what stands (the conversation's turns, this machine's head, the roster) comes in,
//! the planned rows and head moves come out, or the refusal with its word. Nothing here reads a row or a clock.
//!
//! REWRITTEN FROM crates/oneiron/src/conversation/turn_actions.rs and session.rs, and the batch of
//! crates/oneiron/src/conversation_dag/writes.rs @ fc850abbb26 (the checks of the append itself are the ported
//! `conversation_shape::plan_append` and `turn_messages::check_message_joins_turn`): no queue of attempts and no
//! worker; a retry is a post that `regenerates`, a go-on a post that `continues`, a session ends by its quiet.

use crate::conversation_shape::{AppendAsk, ConversationShape, SessionPlacement, ShapeRecord, ShapeRefused};
use crate::forms::{Addressed, AskAgain, AskHow, End, Message, OnceFor, OnceScope, PartArgs, Turn, TurnPlacing};
use crate::stream_text::split_text;
use crate::turn_messages::{MessageJoin, MessageRefused, check_message_joins_turn};
use crate::{keys, receipts, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Expected, RowKey};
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

/// The key of a turn's tail row: the turn's stored key, then `/tail`, so the row goes with an erase of the turn.
// NEED[G50]: the keeper's forms name the turn row's stored key (today: the turn id's stored bytes). If they give
// the turn row a count of its own, that row replaces this one.
pub fn tail_key(turn: Id) -> RowKey {
    RowKey::new(crate::kinds::TURN_TAIL, [turn.to_stored().as_slice(), b"/tail"].concat())
}

/// The key of this machine's head row for one room's conversation.
pub fn head_key(room: Id) -> RowKey {
    RowKey::new(crate::kinds::HEAD, room.to_stored().to_vec())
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
    /// Sessions ended by `talk.session.close`.
    pub closed_sessions: BTreeSet<Id>,
    pub quotable: BTreeMap<Id, Quotable>,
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
    /// A cancel by a writer who is no longer of the room: every row of the stream is deleted, nothing is posted.
    Dropped,
    /// The idle firing found its writer off the roster: the same deadline is armed again at
    /// `talk.stream.idle_after`, so the text is posted at the first firing after the writer is of the room again.
    Waits,
}

/// The plan of a hand-over: `plan_post`, but a writer who is no longer of the room drops the text with a cancel
/// and leaves it waiting at the idle firing. A finish and a flush are refused, and the text stays saved.
pub fn plan_hand_over(standing: &Standing, ask: &PostAsk, limits: Limits) -> Result<HandedOver, PlanRefused> {
    match (plan_post(standing, ask, limits), ask.from_stream.map(|read| read.by)) {
        (Err(PlanRefused::WriterLeftRoom(_)), Some(HandOver::Cancel)) => Ok(HandedOver::Dropped),
        (Err(PlanRefused::WriterLeftRoom(_)), Some(HandOver::IdleFiring)) => Ok(HandedOver::Waits),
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
    /// The Store's expectation this stands for: the row's key, and the version read or `Absent`.
    pub fn in_the_store(&self) -> (RowKey, Expected) {
        let at = |version: &Option<Id>| version.map_or(Expected::Absent, Expected::Version);
        match self {
            ExpectedRow::Stream(read) => (crate::stream_text::stream_key(read.writer, read.stream), Expected::Version(read.version)),
            ExpectedRow::Head { room, version } => (head_key(*room), at(version)),
            ExpectedRow::Tail { turn, version } => (tail_key(*turn), at(version)),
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
    /// A stream's end and a request turn may hold no text; a post by hand may not.
    pub may_be_empty: bool,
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
    Link(&'static str),
    NotInRoom(Id),
    /// The writer of a stream's saved text is no longer of the room when the stream's end or flush would post it.
    WriterLeftRoom(Id),
    AlreadyAnswered { first: Id },
    Shape(ShapeRefused),
    Message(MessageRefused),
    Quote(&'static str),
    /// A count over the value of a Setting: the key that would let the act through, its value, what is counted.
    TooMany { key: Name, most: usize, what: &'static str },
}

impl PlanRefused {
    /// The declared word of the refusal.
    pub fn word(&self) -> Name {
        match self {
            PlanRefused::NothingToPost => words::NOTHING_TO_POST,
            PlanRefused::Link(_) | PlanRefused::Message(_) => words::LINK_REFUSED,
            PlanRefused::NotInRoom(_) | PlanRefused::WriterLeftRoom(_) => words::NOT_IN_ROOM,
            PlanRefused::AlreadyAnswered { .. } => words::ALREADY_ANSWERED,
            PlanRefused::Shape(_) => words::SHAPE_REFUSED,
            PlanRefused::Quote(_) => words::QUOTE_REFUSED,
            PlanRefused::TooMany { .. } => words::TOO_MANY,
        }
    }
    /// The refusal's text. For `talk.already_answered` the first answer's id is the text after the last space.
    pub fn reason(&self) -> String {
        match self {
            PlanRefused::NothingToPost => "a post holds at least one part with text".into(),
            PlanRefused::Link(why) | PlanRefused::Quote(why) => (*why).into(),
            PlanRefused::TooMany { key, most, what } => format!("{what} at most {most}: the Setting {key} holds that number"),
            PlanRefused::NotInRoom(person) => format!("a person addressed by id is not on the roster of the room: {}", person.to_hex()),
            PlanRefused::WriterLeftRoom(person) => format!("the writer of a stream's saved text is no longer on the roster of the room, so the text is not posted; it stays saved under its writer, who drops it with talk.stream.cancel: {}", person.to_hex()),
            PlanRefused::AlreadyAnswered { first } => format!("the turn already has its one answer: {}", first.to_hex()),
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
        return Err(PlanRefused::Link("a post goes on with a turn or makes one again, not both"));
    }
    if placing.continues.is_some() && placing.once_for.is_some() {
        return Err(PlanRefused::Link("a post that goes on with a turn writes no turn and carries no once_for"));
    }
    if !may_be_empty && (parts.is_empty() || parts.iter().any(|part| part.text.is_empty())) {
        return Err(PlanRefused::NothingToPost);
    }
    if parts.iter().filter_map(|part| part.quote).any(|quote| quote.start >= quote.end) {
        return Err(PlanRefused::Quote("quote span is empty or reversed"));
    }
    Ok(())
}

/// The people a turn addresses, resolved under the roster: a person named by id is on it or the post is refused;
/// a typed handle names the member who carries it (a leading `@` is not part of it), and nobody when none does.
/// Each person once, in the order first named.
pub fn resolve_addressed(roster: &[RosterMember], addressed: &[Addressed]) -> Result<Vec<Id>, PlanRefused> {
    let mut people = Vec::new();
    for one in addressed {
        let person = match one {
            Addressed::Person(person) => Some(roster.iter().find(|member| member.person == *person).map(|member| member.person).ok_or(PlanRefused::NotInRoom(*person))?),
            Addressed::Handle(typed) => {
                let handle = typed.strip_prefix('@').unwrap_or(typed);
                roster.iter().find(|member| member.handles.iter().any(|held| held == handle)).map(|member| member.person)
            }
        };
        if let Some(person) = person.filter(|person| !people.contains(person)) {
            people.push(person);
        }
    }
    Ok(people)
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
        parent: turn.row.follows,
        thread: turn.row.thread.is_some(),
        live: turn.live,
        placement: Some(SessionPlacement::Ordinary { session: turn.row.session }),
        at: turn.row.at.0,
    }))
    .map_err(PlanRefused::Shape)
}

fn standing_turn<'a>(standing: &'a Standing, turn: Id, why: &'static str) -> Result<&'a StandingTurn, PlanRefused> {
    standing.turns.iter().find(|held| held.id == turn && held.live).ok_or(PlanRefused::Link(why))
}

/// The messages a write gives a turn: each part's text split at the bound, each going on from the one before; a
/// part's quote sits on its first piece, and the last message carries the end. A message's `order` is its place in
/// the turn as the writer's machine read it (`first_order` on); readers order a turn's messages by order, then id.
fn plan_messages(ask: &PostAsk, turn: Id, first_order: u32, mut parent: Option<Id>, split_at: usize) -> Vec<PlannedMessage> {
    let mut messages: Vec<PlannedMessage> = Vec::new();
    for part in &ask.parts {
        for (piece_of_part, text) in split_text(&part.text, split_at).into_iter().enumerate() {
            let index = messages.len() as u32;
            let id = message_id(ask.act, index);
            let row = Message { turn, order: first_order.saturating_add(index), parent, answers: ask.placing.answers, quote: part.quote.filter(|_| piece_of_part == 0), end: None };
            messages.push(PlannedMessage { id, row, text: text.to_string() });
            parent = Some(id);
        }
    }
    if let Some(last) = messages.last_mut() {
        last.row.end = Some(ask.end);
    }
    messages
}

fn check_quotes(ask: &PostAsk, standing: &Standing, shape: &ConversationShape) -> Result<(), PlanRefused> {
    for quote in ask.parts.iter().filter_map(|part| part.quote) {
        let quoted = standing.quotable.get(&quote.message).ok_or(PlanRefused::Quote("quote names no message the writer reads in this room"))?;
        if quote.end > quoted.scalars {
            return Err(PlanRefused::Quote("quote span is outside the quoted text"));
        }
        if quoted.private_thread.is_some() && quoted.private_thread != ask.placing.thread {
            return Err(PlanRefused::Quote("a private thread's message is quoted only inside that thread"));
        }
        if !shape.branch_reads(ask.placing.head, quoted.turn).map_err(PlanRefused::Shape)? {
            return Err(PlanRefused::Quote("quote names a message on a branch this turn does not read from"));
        }
    }
    Ok(())
}

/// The plan of one post: every check in order, then every row it writes. `standing` is read as it stood at the
/// act's moment; the batch that carries the plan expects every row of `expects_rows` as it was read (the head it
/// moves, the stream it ends or flushes, the tail of a turn it goes on with) and no row under `expects_no_answer`.
pub fn plan_post(standing: &Standing, ask: &PostAsk, limits: Limits) -> Result<PostPlan, PlanRefused> {
    let placing = &ask.placing;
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
    let mut expects_rows: Vec<ExpectedRow> = ask.from_stream.map(ExpectedRow::Stream).into_iter().collect();
    let addressed_to = resolve_addressed(&standing.roster, &placing.addressed)?;
    let shape = shape_of(standing)?;
    check_quotes(ask, standing, &shape)?;

    if let Some(continued) = placing.continues {
        // Further messages of the SAME turn: the writer's own, still incomplete; no turn, no head move, no session.
        let turn = standing_turn(standing, continued, "continues names no turn of this room")?;
        if turn.end == End::Complete {
            return Err(PlanRefused::Link("continues names a turn that is complete"));
        }
        let first_order = turn.messages.len() as u32;
        let messages = plan_messages(ask, turn.id, first_order, turn.messages.last().copied(), limits.split_at);
        let held: BTreeSet<u32> = (0..first_order).collect();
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
        let old = standing_turn(standing, old, "regenerates names no turn of this room")?;
        if old.row.author != ask.writer {
            return Err(PlanRefused::Link("a turn is made again by its own author"));
        }
        // Kept from the old turn actions: on the trunk the new turn is a sibling of the old one at ITS parent; in a
        // thread it hangs off the old turn, in that thread.
        let (parent, thread) = if old.row.thread.is_some() { (Some(old.id), old.row.thread) } else { (old.row.follows, None) };
        if placing.head != parent || placing.thread != thread {
            return Err(PlanRefused::Link("a turn made again follows the old turn's parent (in a thread: the old turn, in its thread)"));
        }
    }
    let mut expects_no_answer = Vec::new();
    if let Some(once) = placing.once_for {
        standing_turn(standing, once.turn, "once_for names no turn of this room")?;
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
        if standing_turn(standing, anchor, "thread names no turn of this room")?.row.thread.is_some() {
            return Err(PlanRefused::Shape(ShapeRefused::ThreadContinuationOffThread));
        }
        let follows = placing.head.ok_or(PlanRefused::Shape(ShapeRefused::ParentRequired))?;
        if follows != anchor && standing_turn(standing, follows, "head names no turn of this room")?.row.thread != Some(anchor) {
            return Err(PlanRefused::Shape(ShapeRefused::ThreadContinuationOffThread));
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
    let appended = shape.plan_append(&append).map_err(PlanRefused::Shape)?;
    if advance {
        expects_rows.push(ExpectedRow::Head { room: placing.room, version: standing.head_version });
    }
    let messages = plan_messages(ask, turn, 0, None, limits.split_at);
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

/// What `talk.head.move` writes: this machine's head, and the main child of each parent on the way to it
/// (`talk.line`). The head moves only from the head the writer read (TALK-I2), to a live turn of the trunk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeadMovePlan {
    pub head: Id,
    pub main_children: Vec<(Id, Id)>,
    /// The version of this machine's head row the plan read (`None`: none stood): the batch expects the row at
    /// `head_key` exactly so, and of two moves planned from one reading the Store lets one land.
    pub head_version_read: Option<Id>,
}

/// Why a head move is refused: the head is not the one the writer read (`talk.stale_head`), or the shape refuses.
pub fn plan_head_move(standing: &Standing, from: Option<Id>, to: Id) -> Result<HeadMovePlan, (Name, &'static str)> {
    if standing.head != from {
        return Err((words::STALE_HEAD, ShapeRefused::StaleHead.reason()));
    }
    let shape = shape_of(standing).map_err(|refused| (refused.word(), "the conversation's records do not make a shape"))?;
    let turn = standing.turns.iter().find(|turn| turn.id == to && turn.live).ok_or((words::SHAPE_REFUSED, ShapeRefused::NotInConversation.reason()))?;
    if turn.row.thread.is_some() {
        return Err((words::SHAPE_REFUSED, ShapeRefused::HeadEntersThread.reason()));
    }
    let line = shape.main_line_to(to).map_err(|refused| (words::SHAPE_REFUSED, refused.reason()))?;
    Ok(HeadMovePlan { head: to, main_children: line.marks, head_version_read: standing.head_version })
}

/// The request turn of `talk.turn.ask_again`: no text; it follows the head the caller's machine reads, sits in
/// the old turn's thread and addresses the old turn's author. It calls nobody: the author's seat hears it. It
/// moves no head (the old turn actions queued an attempt and left the head where it was).
pub fn ask_again(standing: &Standing, writer: Id, at: Moment, act: Id, room: Id, ask: AskAgain) -> Result<PostAsk, PlanRefused> {
    let old = standing_turn(standing, ask.turn, "ask_again names no turn of this room")?;
    // Kept from the old turn actions: the turn holds a reply (a request turn holds none), and only an incomplete
    // reply is gone on with.
    if old.messages.is_empty() {
        return Err(PlanRefused::Link("the turn holds no reply to go on with or to make again"));
    }
    if ask.how == AskHow::GoOn && old.end == End::Complete {
        return Err(PlanRefused::Link("the reply is complete; only a retry acts on it"));
    }
    let thread_tip = |anchor: Id| standing.turns.iter().filter(|turn| turn.live && turn.row.thread == Some(anchor)).max_by_key(|turn| (turn.row.at, turn.id)).map_or(anchor, |turn| turn.id);
    let placing = TurnPlacing {
        room,
        thread: old.row.thread,
        head: old.row.thread.map(thread_tip).or(standing.head),
        answers: old.messages.last().copied(),
        addressed: vec![Addressed::Person(old.row.author)],
        once_for: None,
        continues: None,
        regenerates: None,
        started_session: None,
    };
    Ok(PostAsk { writer, at, act, placing, parts: Vec::new(), end: End::Complete, asks_again: Some(ask), may_be_empty: true, from_stream: None })
}
