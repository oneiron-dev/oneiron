//! The ONE place where a verb's plan meets the rows of a conversation. Every verb does first what needs no stored
//! turn (it decodes its form, runs the checks of the input alone, reads the pack's own rows) and hands its ask here.
//! The rows are the core's four kinds (need G50, landed): this pack fills `memory.conversation_keeper`, and each
//! row is born once in the batch of the act that writes it.

use super::{Call, done, refuse};
use crate::forms::{AnsweredLink, LastActivities, ReadLastActivityArgs, RoomLastActivity};
use crate::forms::{
    AskAgainArgs, End, HeadMoveArgs, HeadMoved, Message, MessageSeen, OpenAsk, OpenAsks, Posted,
    QuoteStrip, ReactionArgs, ReadRepliesArgs, ReadRoomInput, ReadSpanArgs, ReadThreadInput,
    ReadTurnArgs, ReadTurnModelsArgs, RepliesPage, RoomAfter, RoomFrom, RoomOrder, RoomPage,
    RootThreadSummary, SessionCloseArgs, SessionClosed, SpanRead, StreamEnded, StripState,
    ThreadPage, Turn, TurnHeader, TurnMark, TurnModel, TurnModels, TurnSeen,
};
use crate::kept_forms::{
    conversation_of, conversation_prefix, conversation_prefix_of, conversation_row_key,
    message_body_ended, message_ended_of, message_of, message_row_key, message_row_key_in, own_id,
    stamped_level, turn_body_with_participants, turn_of, turn_of_in, turn_row_key, turn_row_key_in,
};
use crate::turn_files::{FileNamed, PlacedFile};
use crate::turn_plan::{
    self, HandedOver, Limits, PlanRefused, PostAsk, PostPlan, Quotable, RosterMember, Standing,
    StandingTurn, TailRead, WrittenOn,
};
use crate::{keys, kinds, receipts, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::conversation::{
    ConversationBody, ConversationId, SessionBody, SessionId, TABLE_CONVERSATION, TABLE_MESSAGE,
    TABLE_SESSION, TABLE_TURN, Within, session_key,
};
use core_pack_api::rows::scope::{Moment, Place, Window};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, InnerCall, READ_ROSTER, ScopeRoster, ScopeRosterQuery,
};
use std::collections::{BTreeMap, BTreeSet};

#[path = "owner_words.rs"]
pub(crate) mod owner_words;

#[path = "house_access.rs"]
mod house_access;
pub(super) use self::house_access::prefix_upper_bound;

/// The index of a room's turns by time (row hole-room-read-flat): a read of a room costs what it returns.
#[path = "room_index.rs"]
mod room_index;
pub(crate) use self::room_index::{
    AnsweringTurn, IndexedAsk, IndexedJobEnd, IndexedRoom, asks_by_index,
};
pub(super) use self::room_index::{
    answer_end, message_kept, of_oldest_suffix, place_oldest_prefix, relay_ask_candidates,
    relay_message_answered, turn_kept, turn_message_rows, turn_of_message,
};

#[path = "board_section.rs"]
pub(super) mod board_section;

/// The threads of a room, and the turn a project's home room was born from.
#[path = "room_threads.rs"]
pub(super) mod room_threads;

/// What a verb asks of the kept rows: one a call, so its size costs one move. [`Ask::AskAgain`] is named by its verb.
#[allow(clippy::large_enum_variant, clippy::enum_variant_names)]
pub(crate) enum Ask {
    /// A turn to write, or further messages of one. `stream`: the post hands over a stream's saved text. `files`: what
    /// it puts between its texts. `host_ended`: the words it ends the turn with are the host's own.
    Post {
        ask: Box<PostAsk>,
        stream: Option<StreamRows>,
        stated: Option<u8>,
        files: Vec<PlacedFile>,
        host_ended: bool,
    },
    /// A carried answer (`talk.turn.carry_answer`, q84): a post addressed to `asker` alone, the author of the ask the
    /// act's view showed in this room. The room's roster is NOT read by the core's `scope.read_roster`: that read is
    /// under `memory.read`, which a carrier's Grant never holds; the one person addressed is the ask's own writer.
    Carry {
        ask: Box<PostAsk>,
        asker: Id,
    },
    /// A bound job end (`talk.turn.job_end`): addressed to the sole verified `lead` without calling `roster_now`.
    Bound {
        ask: Box<PostAsk>,
        lead: Id,
    },
    /// A verified relay press (`talk.relay.press`): addressed to `lead` without calling `roster_now`,
    /// guarded by the choice card's single-winner row.
    Press {
        ask: Box<PostAsk>,
        lead: Id,
        choice_turn: Id,
    },
    AskAgain(AskAgainArgs),
    /// The caller's mark on a turn or a message: put, or (`put` false) taken back.
    React {
        args: ReactionArgs,
        put: bool,
    },
    /// A file part the turn is to show no more.
    TakeOut(FileNamed),
    HeadMove(HeadMoveArgs),
    SessionClose(SessionCloseArgs),
    /// One of the six reads, with the rows of a page it is served at (the Setting's value, already judged).
    Read(ReadAsk, usize),
}

/// The six reads.
pub(crate) enum ReadAsk {
    Room(ReadRoomInput),
    Thread(ReadThreadInput),
    Replies(ReadRepliesArgs),
    Turn(ReadTurnArgs),
    Span(ReadSpanArgs),
    TurnModels(ReadTurnModelsArgs),
}

impl ReadAsk {
    fn room(&self) -> Id {
        match self {
            ReadAsk::Room(a) => a.room,
            ReadAsk::Thread(a) => a.room,
            ReadAsk::Replies(a) => a.room,
            ReadAsk::Turn(a) => a.room,
            ReadAsk::Span(a) => a.room,
            ReadAsk::TurnModels(a) => a.room,
        }
    }
}

/// What the batch of a post that hands over a stream's saved text does with the stream's own rows, in the SAME
/// commit as the turn's rows. An end drops them all and disarms the deadline; a flush drops the saved parts, puts
/// the stream's row and its one kept part again, and arms the deadline again.
pub(crate) struct StreamRows {
    /// The stream row's own place: the turn is written there, never at a caller's wider place.
    pub place: Place,
    pub dropping: Vec<RowKey>,
    pub putting: Vec<Draft>,
    pub disarming: Option<RowKey>,
    pub arming: Option<(RowKey, Moment)>,
    /// The answer IN PLACE of the post when `turn_plan::plan_hand_over` says `Dropped` (a cancel: the stream's rows
    /// deleted, nothing posted) or `Waits` (the idle firing: the same deadline armed again). `None` for a finish
    /// and a flush, which the plan refuses.
    pub writer_left: Option<Answer>,
    /// The output of a flush (the append's `StreamSeen`); `None`: an end, whose output is `StreamEnded`.
    pub flushed: Option<Vec<u8>>,
}

impl Ask {
    /// The ask of `talk.turn.post` (`mark` None) and of `talk.turn.job_end` (`mark` JobEnd): the writer is the proved
    /// actor, the moment the act's. A job's end is a turn of its own: it goes on with no earlier turn.
    pub(crate) fn post(
        cx: &ActContext,
        args: &crate::forms::PostArgs,
        ceilings: turn_plan::Ceilings,
        mark: Option<crate::forms::TurnMark>,
    ) -> Result<Ask, Refusal> {
        Ask::post_with_files(cx, args, ceilings, mark, Vec::new(), false)
    }

    /// The same ask of a post that puts `files` between its texts: with a file it needs no text. `host_ended`: as
    /// [`Ask::Post`] has it.
    pub(crate) fn post_with_files(
        cx: &ActContext,
        args: &crate::forms::PostArgs,
        ceilings: turn_plan::Ceilings,
        mark: Option<crate::forms::TurnMark>,
        files: Vec<PlacedFile>,
        host_ended: bool,
    ) -> Result<Ask, Refusal> {
        let may_be_empty = !files.is_empty();
        turn_plan::check_ask(&args.placing, &args.parts, may_be_empty, ceilings)
            .map_err(refused)?;
        if mark.is_some() && args.placing.continues.is_some() {
            return Err(refuse(words::LINK_REFUSED, "a job's end is a turn of its own: it does not go on with (continues) an earlier turn".into()));
        }
        let ask = PostAsk {
            writer: cx.actor.id,
            at: cx.at,
            act: cx.act,
            placing: args.placing.clone(),
            parts: args.parts.clone(),
            end: args.end,
            asks_again: None,
            may_be_empty,
            mark,
            from_stream: None,
        };
        Ok(Ask::Post {
            ask: Box::new(ask),
            stream: None,
            stated: args.level,
            files,
            host_ended,
        })
    }
}

/// A plan's refusal, as the body answers it: the declared word and the rule's text.
pub(crate) fn refused(refusal: PlanRefused) -> Refusal {
    refuse(refusal.word(), refusal.reason())
}

fn form_refused(what: &str, e: impl std::fmt::Display) -> Refusal {
    refuse(
        words::INPUT_UNREADABLE,
        format!("{what} does not encode as its form: {e}"),
    )
}

/// The purpose of the closed session an unseen turn stands in, in a plan.
const PURPOSE_UNSEEN: core_pack_api::base::fingerprint::Purpose =
    core_pack_api::base::fingerprint::Purpose::new("talk.unseen");

/// The closed session an unseen turn stands in, in a plan.
fn unseen_session(turn: Id) -> Id {
    Id::of(PURPOSE_UNSEEN, &[turn.to_stored().as_slice()])
}

/// The conversation of the room last asked for. The turns of a page are of one room, so its id is hashed once for
/// them all.
#[derive(Default)]
pub(super) struct LastConversation(Option<(Id, ConversationId)>);

impl LastConversation {
    pub(super) fn of(&mut self, room: Id) -> ConversationId {
        match self.0 {
            Some((held, conversation)) if held == room => conversation,
            _ => {
                let conversation = conversation_of(room);
                self.0 = Some((room, conversation));
                conversation
            }
        }
    }
}

/// A message the view gave, with its text, and whether the words of the end it holds are the host's own.
type Held = (Message, String, bool);

/// What one act read of a room's conversation: what stands for a plan (with `Standing::unseen`: the turns a shown
/// turn or the head names that this act is not shown, ids alone that no read gives and no input may name) and the
/// texts its view gave.
#[derive(Default)]
struct Read {
    standing: Standing,
    /// Positions of visible turns only, never the unseen placeholders used for planning.
    shown: BTreeMap<Id, usize>,
    /// The sessions of the visible turns.
    shown_sessions: BTreeSet<Id>,
    messages: BTreeMap<Id, Held>,
    /// The place of each turn's and each message's row, as a whole read for a write scanned them: the post that
    /// completes the room's index reads none of them again.
    turn_places: BTreeMap<Id, Place>,
    message_places: BTreeMap<Id, Place>,
}

impl Read {
    /// The place a turn's row stands at, when this act is shown the row.
    fn turn_place(&self, call: &Call<'_>, conv: ConversationId, turn: Id) -> Option<Place> {
        let scanned = self.turn_places.get(&turn).copied();
        let read = || Some(call.view.get(&turn_row_key_in(conv, turn))?.place);
        scanned.or_else(read)
    }

    /// [`Read::turn_place`] of a message of `turn`.
    fn message_place(
        &self,
        call: &Call<'_>,
        conv: ConversationId,
        turn: Id,
        message: Id,
    ) -> Option<Place> {
        let scanned = self.message_places.get(&message).copied();
        let read = || {
            Some(
                call.view
                    .get(&message_row_key_in(conv, turn, message))?
                    .place,
            )
        };
        scanned.or_else(read)
    }
}

/// Reads the room's conversation through the act's view: the view gives only the turns this reader is shown (the
/// core's one read rule: a room's or private thread's roster now, and the Owner), so nothing here widens a read.
/// `roster`: read the room's roster through the core's scoped read (for the people a post addresses, and for the
/// writer of a stream's saved text), with the names its members carry when a typed handle is addressed.
fn read_room(call: &Call<'_>, room: Id, roster: Roster) -> Result<Read, Refusal> {
    read_room_mode(call, room, roster, RoomRead::Write)
}

/// [`read_room`] for an answer that plans no write: what only a plan asks (each turn's tail row, the closed sessions,
/// the length of each text, the place of each row) is not read.
fn read_room_for_read(call: &Call<'_>, room: Id) -> Result<Read, Refusal> {
    read_room_mode(call, room, Roster::Unread, RoomRead::Whole)
}

enum RoomRead {
    Write,
    Whole,
    Roots,
}

fn read_room_mode(
    call: &Call<'_>,
    room: Id,
    roster: Roster,
    mode: RoomRead,
) -> Result<Read, Refusal> {
    let for_write = matches!(mode, RoomRead::Write);
    let conv = conversation_of(room);
    let prefix = conversation_prefix_of(conv);
    let mut by_turn: BTreeMap<Id, Vec<(u32, Id, End)>> = BTreeMap::new();
    let mut messages = BTreeMap::new();
    let mut message_places = BTreeMap::new();
    // Without the index, use the shown turn keys as message prefixes. A room-wide
    // message scan would fetch the contents of every unopened thread.
    let scan_turns = || call.view.scan(&TABLE_TURN, &prefix);
    let turn_rows = matches!(mode, RoomRead::Roots).then(scan_turns);
    let message_rows = match &turn_rows {
        Some(turns) => turns
            .iter()
            .filter(|(_, row)| {
                row.field_in_form::<Option<core_pack_api::rows::conversation::TurnId>>("thread")
                    .is_ok_and(|thread| thread.is_none())
            })
            .flat_map(|(key, _)| call.view.scan(&TABLE_MESSAGE, key))
            .collect(),
        None => call.view.scan(&TABLE_MESSAGE, &prefix),
    };
    for (key, row) in message_rows {
        let (Some(id), Some((message, text, host_ended, _))) =
            (own_id(&key), message_ended_of(&row))
        else {
            continue;
        };
        by_turn.entry(message.turn).or_default().push((
            message.order,
            id,
            message.end.unwrap_or(End::Incomplete),
        ));
        messages.insert(id, (message, text, host_ended));
        if for_write {
            message_places.insert(id, row.place);
        }
    }
    let mut standing = Standing::default();
    let mut shown = BTreeMap::new();
    let mut shown_sessions = BTreeSet::new();
    let mut turn_places = BTreeMap::new();
    let mut written = BTreeMap::new();
    for (key, row) in turn_rows.unwrap_or_else(scan_turns) {
        let (Some(id), Some((turn, _own_text, _))) = (own_id(&key), turn_of_in(&row, room, conv))
        else {
            continue;
        };
        shown.insert(id, standing.turns.len());
        shown_sessions.insert(turn.session);
        if for_write {
            turn_places.insert(id, row.place);
        }
        written.insert(
            id,
            WrittenOn {
                machine: row.stamp.machine,
                when: row.stamp.when,
            },
        );
        let mut held = by_turn.remove(&id).unwrap_or_default();
        held.sort_by_key(|(order, id, _)| (*order, *id));
        let end = held.last().map_or(turn.end, |(_, _, end)| *end);
        // A turn written at a place narrower than the act's sits in a private thread: its words are quoted only there.
        let private_thread = turn.thread.filter(|_| row.place != call.cx.place);
        for (_, message, _) in &held {
            let scalars = if for_write {
                messages[message].1.chars().count()
            } else {
                0
            };
            standing.quotable.insert(
                *message,
                Quotable {
                    turn: id,
                    scalars: u32::try_from(scalars).unwrap_or(u32::MAX),
                    private_thread,
                },
            );
        }
        let tail = for_write.then(|| tail_of(call, room, id)).flatten();
        standing.turns.push(StandingTurn {
            id,
            row: turn,
            live: true,
            messages: held.into_iter().map(|(_, id, ..)| id).collect(),
            end,
            tail,
        });
    }
    if for_write {
        standing.closed_sessions = closed_among(call, room, &shown_sessions);
    }
    let mut head_row = None;
    if let Some(row) = call.view.get(&turn_plan::head_key(room)) {
        standing.head = postcard::from_bytes(&row.body).ok();
        standing.head_version = Some(row.version());
        head_row = Some(row);
    }
    // This machine's head as the turns stand on it now: a machine that holds the room's turns from another machine
    // and no head row of its own reads the newest of them, and turns another machine wrote on this machine's line
    // carry its head on. Read from the shown turns alone, before any unseen id joins them. An unreadable head row is
    // read as it was.
    if head_row.is_none() || standing.head.is_some() {
        let set = head_row.as_ref().zip(standing.head).map(|(row, head)| {
            (
                head,
                WrittenOn {
                    machine: row.stamp.machine,
                    when: row.stamp.when,
                },
            )
        });
        standing.head = turn_plan::head_on_this_machine(&standing.turns, set, &written);
    }
    // An id a shown turn or the head names, whose turn this act is not shown: a trunk turn of an unseen session in
    // the shape alone. No input names it (the plan refuses it as it refuses an id that never was); a post with no
    // head goes on from it when it is this machine's head, and the commit checks that it stands.
    let named = standing
        .turns
        .iter()
        .flat_map(|t| [t.row.follows, t.row.thread])
        .chain([standing.head])
        .flatten()
        .collect::<BTreeSet<Id>>();
    let unseen: BTreeSet<Id> = named
        .into_iter()
        .filter(|id| !shown.contains_key(id))
        .collect();
    for id in &unseen {
        let session = unseen_session(*id);
        standing.closed_sessions.insert(session);
        let row = Turn {
            room,
            session,
            author: *id,
            at: Moment(0),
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
        standing.turns.push(StandingTurn {
            id: *id,
            row,
            live: true,
            messages: Vec::new(),
            end: End::Complete,
            tail: None,
        });
    }
    if roster != Roster::Unread {
        let (members, aliases) = roster_now(call, room, roster == Roster::WithHandles)?;
        standing.roster = members;
        standing.roster_aliases = aliases;
    }
    standing.unseen = unseen;
    Ok(Read {
        standing,
        shown,
        shown_sessions,
        messages,
        turn_places,
        message_places,
    })
}

/// The tail row of `turn`, as a plan reads it.
fn tail_of(call: &Call<'_>, room: Id, turn: Id) -> Option<TailRead> {
    let row = call.view.get(&turn_plan::tail_key(room, turn))?;
    Some(TailRead {
        last_order: postcard::from_bytes(&row.body).ok()?,
        version: row.version(),
    })
}

/// Those of `sessions` that `talk.session.close` ended.
fn closed_among(call: &Call<'_>, room: Id, sessions: &BTreeSet<Id>) -> BTreeSet<Id> {
    let mut closed = sessions.clone();
    closed.retain(|session| {
        let key = turn_plan::closed_key(room, *session);
        call.view.get(&key).is_some()
    });
    closed
}

/// Reads a private thread's turns at `call.cx.place` (bounded by the view's `kept_rows_from`),
/// plus the single trunk `anchor_row` already point-read from the room's place (when shown to this
/// act). Reads NO room-level row beside `anchor_row`: no head row, no room index markers, no
/// anchor messages, no anchor session close, and no other trunk turns (TALK-N10).
/// TALK-N10: checks a non-stream thread post's anchor first by point read. When the anchor is
/// absent or sits outside `call.cx.place` (a private thread at its own place), returns the
/// minimal private-thread read (only this place's turns plus that one anchor row).
fn try_read_private_thread_post(
    call: &Call<'_>,
    ask: &PostAsk,
    from_stream_rows: bool,
    roster: Roster,
) -> Result<Option<Read>, Refusal> {
    if from_stream_rows || ask.from_stream.is_some() || ask.asks_again.is_some() {
        return Ok(None);
    }
    let Some(anchor) = ask.placing.thread else {
        return Ok(None);
    };
    let at_private_thread = call
        .cx
        .actor
        .person_id()
        .is_some_and(|p| call.core.private_thread_has_member(ask.placing.room, p));
    let anchor_row = call.view.get(&turn_row_key(ask.placing.room, anchor));
    if !at_private_thread
        && anchor_row
            .as_ref()
            .is_some_and(|row| call.cx.place.is_inside(&row.place))
    {
        return Ok(None);
    }
    read_private_thread(call, ask.placing.room, anchor, anchor_row, roster).map(Some)
}

fn read_private_thread(
    call: &Call<'_>,
    room: Id,
    anchor: Id,
    anchor_row: Option<core_pack_api::rows::store::Row>,
    roster: Roster,
) -> Result<Read, Refusal> {
    let conv = conversation_of(room);
    let prefix = conversation_prefix_of(conv);
    let mut by_turn: BTreeMap<Id, Vec<(u32, Id, End)>> = BTreeMap::new();
    let mut messages = BTreeMap::new();
    for (key, row) in call.view.scan(&TABLE_MESSAGE, &prefix) {
        let (Some(id), Some((message, text, host_ended, _))) =
            (own_id(&key), message_ended_of(&row))
        else {
            continue;
        };
        by_turn.entry(message.turn).or_default().push((
            message.order,
            id,
            message.end.unwrap_or(End::Incomplete),
        ));
        messages.insert(id, (message, text, host_ended));
    }
    let mut standing = Standing::default();
    let mut shown = BTreeMap::new();
    let mut shown_sessions = BTreeSet::new();
    for (key, row) in call.view.scan(&TABLE_TURN, &prefix) {
        let (Some(id), Some((turn, _own_text, _))) = (own_id(&key), turn_of_in(&row, room, conv))
        else {
            continue;
        };
        shown.insert(id, standing.turns.len());
        shown_sessions.insert(turn.session);
        let mut held = by_turn.remove(&id).unwrap_or_default();
        held.sort_by_key(|(order, id, _)| (*order, *id));
        let end = held.last().map_or(turn.end, |(_, _, end)| *end);
        let private_thread = turn.thread.filter(|_| row.place != call.cx.place);
        for (_, message, _) in &held {
            let scalars = messages
                .get(message)
                .map_or(0, |(_, text, _): &Held| text.chars().count());
            standing.quotable.insert(
                *message,
                Quotable {
                    turn: id,
                    scalars: u32::try_from(scalars).unwrap_or(u32::MAX),
                    private_thread,
                },
            );
        }
        let tail = tail_of(call, room, id);
        standing.turns.push(StandingTurn {
            id,
            row: turn,
            live: true,
            messages: held.into_iter().map(|(_, id, ..)| id).collect(),
            end,
            tail,
        });
    }
    standing.closed_sessions = closed_among(call, room, &shown_sessions);
    let named: BTreeSet<Id> = standing
        .turns
        .iter()
        .flat_map(|t| [t.row.follows, t.row.thread])
        .flatten()
        .collect();
    if let Some(row) = anchor_row
        && let Some((turn, _own_text, _)) = turn_of(&row)
        && turn.room == room
        && !shown.contains_key(&anchor)
    {
        standing.closed_sessions.insert(turn.session);
        standing.chain_cut.insert(anchor);
        shown.insert(anchor, standing.turns.len());
        shown_sessions.insert(turn.session);
        standing.turns.push(StandingTurn {
            id: anchor,
            end: turn.end,
            row: turn,
            live: true,
            messages: Vec::new(),
            tail: None,
        });
    }
    let unseen: BTreeSet<Id> = named
        .into_iter()
        .filter(|id| !shown.contains_key(id))
        .collect();
    for id in &unseen {
        let session = unseen_session(*id);
        standing.closed_sessions.insert(session);
        let row = Turn {
            room,
            session,
            author: *id,
            at: Moment(0),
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
        standing.turns.push(StandingTurn {
            id: *id,
            row,
            live: true,
            messages: Vec::new(),
            end: End::Complete,
            tail: None,
        });
    }
    if roster != Roster::Unread {
        let (members, aliases) = roster_now(call, room, roster == Roster::WithHandles)?;
        standing.roster = members;
        standing.roster_aliases = aliases;
    }
    standing.unseen = unseen;
    Ok(Read {
        standing,
        shown,
        shown_sessions,
        messages,
        ..Read::default()
    })
}

/// What of the room's roster a read takes: none, its people, or its people with the names they carry (People's rows
/// are read only for a post that addresses a typed handle, so no other act is shown them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Roster {
    Unread,
    People,
    WithHandles,
}

impl Roster {
    fn of(read: bool, handles: bool) -> Roster {
        match (read, handles) {
            (false, _) => Roster::Unread,
            (true, false) => Roster::People,
            (true, true) => Roster::WithHandles,
        }
    }
}

/// True when the core's scoped roster read at the act's place answers that this actor may read no roster of `room`
/// (no such room here, or one it is not in and not the Owner of). Any other answer (a refusal, a hold) is false: the
/// read then answers as it did before.
pub(super) fn roster_out_of_sight(call: &Call<'_>, room: Id) -> bool {
    let args = postcard::to_allocvec(&ScopeRosterQuery {
        of: room,
        within: Window::ALWAYS,
        labels: false,
    })
    .expect("plain data");
    call.view.inner_read();
    match call.core.call_verb(
        &READ_ROSTER,
        &ActInput {
            args,
            ..ActInput::default()
        }
        .encode(),
    ) {
        InnerCall::Done(bytes) => matches!(
            postcard::from_bytes::<Option<ScopeRoster>>(&bytes),
            Ok(None)
        ),
        _ => false,
    }
}

/// The people in a room now, and the aliases they are called by.
type People = (Vec<RosterMember>, Vec<(Id, String)>);

/// The people in the room now, through the core's scoped roster read at the act's place. A roster out of sight
/// reads as an empty one: nobody addressed by id stands on it, and a stream's writer is not of the room. A member's
/// shown handle is `label`, and their aliases come from `roster.aliases` for current members only when `labels` is true.
fn roster_now(call: &Call<'_>, room: Id, labels: bool) -> Result<People, Refusal> {
    let args = postcard::to_allocvec(&ScopeRosterQuery {
        of: room,
        within: Window::ALWAYS,
        labels,
    })
    .expect("plain data");
    // The core's read takes the act's own place: its frame names none. The core counts what it read in the act's
    // band (the keeper's third run, BAND), so a turn this act writes is stamped no lower.
    call.view.inner_read();
    let seen: Option<ScopeRoster> = match call.core.call_verb(
        &READ_ROSTER,
        &ActInput {
            args,
            ..ActInput::default()
        }
        .encode(),
    ) {
        InnerCall::Done(bytes) => postcard::from_bytes(&bytes).map_err(|_| {
            refuse(
                words::INPUT_UNREADABLE,
                "the roster's answer does not decode".into(),
            )
        })?,
        InnerCall::Refused(refusal) => return Err(refusal),
        _ => None,
    };
    Ok(seen
        .map(|roster| {
            let members: Vec<RosterMember> = roster
                .members
                .into_iter()
                .filter(|m| m.in_now)
                .map(|m| RosterMember {
                    person: m.who,
                    handles: m.label.into_iter().collect(),
                })
                .collect();
            let here: BTreeSet<Id> = members.iter().map(|m| m.person).collect();
            let aliases: Vec<(Id, String)> = roster
                .aliases
                .into_iter()
                .filter(|(who, _)| here.contains(who))
                .collect();
            (members, aliases)
        })
        .unwrap_or_default())
}

pub(super) fn limits(call: &Call<'_>) -> Result<Limits, Refusal> {
    let cx = call.cx;
    Ok(Limits {
        split_at: usize::try_from(call.body.int(cx, &keys::MESSAGE_SPLIT_AT)?)
            .unwrap_or(usize::MAX),
        // The key holds SECONDS; a moment is in milliseconds.
        session_idle_after_ms: u64::try_from(call.body.int(cx, &keys::SESSION_IDLE_AFTER)?)
            .unwrap_or(0)
            .saturating_mul(1_000),
        ceilings: call.body.ceilings(cx)?,
    })
}

/// The rows of a conversation, read and written.
pub(crate) fn keep(call: &Call<'_>, ask: Ask) -> Result<Answer, Refusal> {
    house_access::guard(call, ask, keep_inner)
}

/// By-id edits and history must respect the same conversation ownership as a turn read.
pub(super) fn matches_room(call: &Call<'_>, room: Id) -> bool {
    house_access::conversation_match(call, room) != house_access::ConversationMatch::Mismatch
}

/// This room's visible head for internal callers (`carrier`, `inward`, `job_end`) without
/// assembling or round-tripping a `RoomPage`.
pub(crate) fn room_head(call: &Call<'_>, room: Id) -> Result<Option<Id>, Refusal> {
    if house_access::conversation_match(call, room) == house_access::ConversationMatch::Mismatch {
        return Ok(None);
    }
    if let Some(head) = room_index::head_for_room(call, room) {
        return Ok(head);
    }
    Ok(read_room_for_read(call, room)?.standing.head_shown())
}

/// Streams visible turns after `after` in oldest-first order for `wake_batch` when indexed.
/// Returns `Ok(None)` when the room is not indexed so `wake_batch` falls back to paged reads.
pub(crate) fn walk_room_for_wake(
    call: &Call<'_>,
    room: Id,
    after: Option<RoomAfter>,
    page: usize,
    on_turn: impl FnMut(Id, Turn),
) -> Result<Option<Option<RoomAfter>>, Refusal> {
    if house_access::conversation_match(call, room) == house_access::ConversationMatch::Mismatch {
        return Ok(Some(after));
    }
    match room_index::walk_for_wake(call, room, after, page, on_turn) {
        Some(Ok(read_on)) => Ok(Some(read_on)),
        Some(Err(err)) => Err(err),
        None => Ok(None),
    }
}

fn keep_inner(call: &Call<'_>, ask: Ask) -> Result<(Answer, bool), Refusal> {
    let write_ok = |res: Result<Answer, Refusal>| res.map(|answer| (answer, false));
    match ask {
        Ask::Post {
            ask,
            stream,
            stated,
            files,
            host_ended,
        } => {
            let files = super::turn_files::looked_for(call, files)?;
            let handles = ask
                .placing
                .addressed
                .iter()
                .any(|one| matches!(one, crate::forms::Addressed::Handle(_)));
            let roster = Roster::of(
                !ask.placing.addressed.is_empty() || ask.from_stream.is_some(),
                handles,
            );
            let origin = if stream.is_some()
                || ask.from_stream.is_some()
                || ask.mark.is_some()
                || ask.asks_again.is_some()
            {
                ChoiceOrigin::Forbidden
            } else {
                ChoiceOrigin::Direct
            };
            if let Some(read) = try_read_private_thread_post(call, &ask, stream.is_some(), roster)?
            {
                return write_ok(write_post(
                    call, &read, &ask, None, stated, origin, true, &files, host_ended,
                ));
            }
            // A plain or streaming post at its stream's exact place in an indexed room reads what
            // it names, not the room (row m3-talk-turn-plan-flat-in-old-vault).
            let stream_at_act_place = stream.as_ref().is_none_or(|s| s.place == call.cx.place);
            let read = match room_index::read_for_post(call, &ask).filter(|_| stream_at_act_place) {
                Some(mut read) => {
                    if roster != Roster::Unread {
                        let (members, aliases) =
                            roster_now(call, ask.placing.room, roster == Roster::WithHandles)?;
                        read.standing.roster = members;
                        read.standing.roster_aliases = aliases;
                    }
                    read
                }
                None => read_room(call, ask.placing.room, roster)?,
            };
            write_ok(write_post(
                call, &read, &ask, stream, stated, origin, false, &files, host_ended,
            ))
        }
        Ask::Carry { ask, asker } => {
            // In an indexed room a carried answer reads what it names, as a plain post does (row
            // m3-asks-read-flat-in-old-vault): its head, the newest turn and the ask's message, not the whole room.
            let mut read = match room_index::read_for_post(call, &ask) {
                Some(read) => read,
                None => read_room(call, ask.placing.room, Roster::Unread)?,
            };
            read.standing.roster = vec![RosterMember {
                person: asker,
                handles: Vec::new(),
            }];
            write_ok(write_post(
                call,
                &read,
                &ask,
                None,
                None,
                ChoiceOrigin::Forbidden,
                false,
                &[],
                false,
            ))
        }
        Ask::Bound { ask, lead } => {
            let mut read = match room_index::read_for_post(call, &ask) {
                Some(read) => read,
                None => read_room(call, ask.placing.room, Roster::Unread)?,
            };
            read.standing.roster = vec![RosterMember {
                person: lead,
                handles: Vec::new(),
            }];
            write_ok(write_post(
                call,
                &read,
                &ask,
                None,
                None,
                ChoiceOrigin::Forbidden,
                false,
                &[],
                false,
            ))
        }
        Ask::Press {
            ask,
            lead,
            choice_turn,
        } => {
            let mut read = match room_index::read_for_post(call, &ask) {
                Some(read) => read,
                None => read_room(call, ask.placing.room, Roster::Unread)?,
            };
            read.standing.roster = vec![RosterMember {
                person: lead,
                handles: Vec::new(),
            }];
            write_ok(write_post(
                call,
                &read,
                &ask,
                None,
                None,
                ChoiceOrigin::Press(choice_turn),
                false,
                &[],
                false,
            ))
        }
        Ask::AskAgain(args) => {
            // By the index when the turn asked about is on the trunk (row m3-talk-other-verbs-flat-in-old-vault): the
            // request follows the head and answers the turn's last message; a thread turn's request follows the
            // thread's newest turn, which only the whole room's read finds.
            // A thread turn's request follows its thread's newest turn: read by the family by thread.
            let tip = |read: &Read| -> Option<Option<(Id, Id)>> {
                let anchor = read
                    .standing
                    .turns
                    .iter()
                    .find(|turn| turn.id == args.ask.turn)?
                    .row
                    .thread;
                match anchor {
                    None => Some(None),
                    Some(anchor) => Some(
                        room_index::thread_tip(call, args.room, anchor)?.map(|tip| (anchor, tip)),
                    ),
                }
            };
            let indexed =
                room_index::read_named_for_ask_again(call, args.room, args.ask.turn, None, None)
                    .and_then(|read| match tip(&read)? {
                        None => Some(read),
                        Some((anchor, tip)) => room_index::read_named_for_ask_again(
                            call,
                            args.room,
                            args.ask.turn,
                            Some(anchor),
                            Some(tip),
                        ),
                    });
            let read = match indexed {
                Some(mut read) => {
                    let (members, aliases) = roster_now(call, args.room, false)?;
                    read.standing.roster = members;
                    read.standing.roster_aliases = aliases;
                    read
                }
                None => read_room(call, args.room, Roster::People)?,
            };
            let cx = call.cx;
            let ask = turn_plan::ask_again(
                &read.standing,
                cx.actor.id,
                cx.at,
                cx.act,
                args.room,
                args.ask,
            )
            .map_err(refused)?;
            write_ok(write_post(
                call,
                &read,
                &ask,
                None,
                None,
                ChoiceOrigin::Forbidden,
                false,
                &[],
                false,
            ))
        }
        Ask::React { args, put } => write_ok(super::reactions::react(call, args, put)),
        Ask::TakeOut(named) => write_ok(super::turn_files::take_out(call, named)),
        Ask::HeadMove(args) => {
            // By the index when this machine's line stands whole (q117 of row m3-talk-other-verbs-flat-in-old-vault):
            // only the marks from the first turn the head and `to` share down to `to` that differ. Else the room is
            // read and the line written whole, as before, and the move says whether it left a mark unwritten.
            let (head, head_version_read, main_children, line_state) =
                match room_index::head_move_marks(call, args.room, args.from, args.to) {
                    Some((version, marks)) => (args.to, version, marks, None),
                    None => {
                        let read = read_room(call, args.room, Roster::Unread)?;
                        let plan = turn_plan::plan_head_move(&read.standing, args.from, args.to)
                            .map_err(|(word, why)| refuse(word, why))?;
                        let state = if plan.line_whole {
                            room_index::LINE_WHOLE
                        } else {
                            room_index::LINE_OWED
                        };
                        let held = call
                            .view
                            .get(&room_index::line_state_key(args.room))
                            .is_some_and(|row| row.body.as_slice() == state);
                        (
                            plan.head,
                            plan.head_version_read,
                            plan.main_children,
                            Some(state).filter(|_| !held && crate::room_index_written()),
                        )
                    }
                };
            let mut batch = Batch::new().expect(
                turn_plan::head_key(args.room),
                head_version_read.map_or(Expected::Absent, Expected::Version),
            );
            batch = batch.put(head_row(call.cx.place, args.room, head)?);
            for (parent, child) in &main_children {
                batch = batch.put(line_row(call.cx.place, args.room, *parent, *child)?);
            }
            if let Some(state) = line_state {
                batch = batch.put(Draft::new(
                    room_index::line_state_key(args.room),
                    kinds::HEAD,
                    call.cx.place,
                    state.to_vec(),
                ));
            }
            Ok((
                done(&HeadMoved { head }, batch).ending_in(receipts::HEAD_MOVED),
                false,
            ))
        }
        Ask::SessionClose(args) => {
            // The room's open session (`turn_plan::open_session`) ends: one row under its key, born once. The next turn
            // opens a new session; nothing brings the closed one back.
            // The open session is the newest turn's: read by the index when the room has one (row
            // m3-talk-other-verbs-flat-in-old-vault).
            let read = match room_index::read_named(call, args.room, &[], &[], None) {
                Some(read) => read,
                None => read_room(call, args.room, Roster::Unread)?,
            };
            let session = turn_plan::open_session(
                &read.standing,
                call.cx.at,
                limits(call)?.session_idle_after_ms,
            );
            let batch = match session {
                Some(session) => {
                    let key = turn_plan::closed_key(args.room, session);
                    Batch::new()
                        .expect(key.clone(), Expected::Absent)
                        .put(Draft::new(
                            key,
                            kinds::SESSION_CLOSED,
                            call.cx.place,
                            Vec::from(*b"closed"),
                        ))
                }
                None => Batch::new(),
            };
            Ok((done(&SessionClosed { session }, batch), false))
        }
        Ask::Read(read_ask, rows) => {
            // A room whose index is complete is read by it: a page costs its own turns, not the room's length. A room
            // written before the index (no marker this act is shown) is read whole, as before.
            if let Some(answer) = room_index::read(call, &read_ask, rows) {
                return answer;
            }
            // `talk.thread.fresh_for` holds seconds: how long a quiet thread shows as live.
            let fresh_for_ms = match read_ask {
                ReadAsk::Thread(_) => {
                    u64::try_from(call.body.int(call.cx, &keys::THREAD_FRESH_FOR)?)
                        .unwrap_or(0)
                        .saturating_mul(1_000)
                }
                _ => 0,
            };
            let read = match &read_ask {
                ReadAsk::Room(args) if args.roots_only => {
                    read_room_mode(call, args.room, Roster::Unread, RoomRead::Roots)?
                }
                _ => read_room_for_read(call, read_ask.room())?,
            };
            // A thread, a turn or a span of a room this reader is shown no turn of here and whose roster it may not read
            // here (no such room at this place, or not its room) is refused by name, not answered as an empty page. The
            // room's own read still answers its empty page there (the keeper tests pin it, TALK-N10: the core's roster
            // read cannot tell a room of the reader's at another place from one not its own).
            if !matches!(read_ask, ReadAsk::Room(_))
                && read
                    .standing
                    .turns
                    .iter()
                    .all(|t| read.standing.unseen.contains(&t.id))
                && roster_out_of_sight(call, read_ask.room())
            {
                return Err(refuse(
                    words::NOT_IN_ROOM,
                    format!(
                        "room {} is not a room this reader is in at this place: it reads no turn and no roster of it here",
                        read_ask.room()
                    ),
                ));
            }
            let fresh = Freshness {
                now: call.cx.at,
                fresh_for_ms,
            };
            answer_read(call, &read, read_ask, rows, fresh)
        }
    }
}

/// The pack's own rows a post or a head move writes: this machine's head, and a parent's main child.
fn head_row(place: Place, room: Id, head: Id) -> Result<Draft, Refusal> {
    Ok(Draft::new(
        turn_plan::head_key(room),
        kinds::HEAD,
        place,
        postcard::to_allocvec(&head).map_err(|e| form_refused("the head", e))?,
    ))
}
fn line_row(place: Place, room: Id, parent: Id, child: Id) -> Result<Draft, Refusal> {
    Ok(Draft::new(
        turn_plan::line_key(room, parent),
        kinds::LINE,
        place,
        postcard::to_allocvec(&child).map_err(|e| form_refused("the line", e))?,
    ))
}

#[derive(Clone, Copy)]
enum ChoiceOrigin {
    Direct,
    Press(Id),
    Forbidden,
}

fn guard_choice(
    call: &Call<'_>,
    read: &Read,
    ask: &PostAsk,
    origin: ChoiceOrigin,
    place: Place,
) -> Result<Option<RowKey>, Refusal> {
    let room = ask.placing.room;
    if let Some(regen) = ask.placing.regenerates
        && call
            .view
            .get(&super::choice::choice_key(room, regen))
            .is_some()
    {
        return Err(refuse(
            words::RELAY_DENIED,
            "a choice card cannot be regenerated".into(),
        ));
    }
    let answered_turn = ask
        .placing
        .answers
        .and_then(|mid| read.standing.quotable.get(&mid).map(|q| q.turn));
    if let Some(once) = ask.placing.once_for
        && call
            .view
            .get(&super::choice::choice_key(room, once.turn))
            .is_some()
        && answered_turn != Some(once.turn)
    {
        return Err(refuse(
            words::RELAY_DENIED,
            "a choice card cannot be linked without answering it".into(),
        ));
    }
    match (origin, answered_turn) {
        (ChoiceOrigin::Press(choice_turn), _) => {
            if answered_turn != Some(choice_turn) {
                return Err(super::relay::denied());
            }
            let winner_key = super::choice::choice_winner_key(room, choice_turn);
            if call.view.get(&winner_key).is_some() {
                return Err(refuse(
                    words::RELAY_CLOSED,
                    "choice is already closed".into(),
                ));
            }
            Ok(Some(winner_key))
        }
        (ChoiceOrigin::Direct, Some(target_turn)) => {
            let Some(choice_row) = call.view.get(&super::choice::choice_key(room, target_turn))
            else {
                return Ok(None);
            };
            let stored: super::choice::StoredChoice = choice_row
                .read_in_form()
                .map_err(|_| super::relay::denied())?;
            let is_owner = call
                .core
                .owners()
                .is_ok_and(|owners| owners.contains(&ask.writer));
            if ask.end != End::Complete
                || ask.placing.continues.is_some()
                || ask.placing.regenerates.is_some()
                || ask.asks_again.is_some()
                || ask.mark.is_some()
                || ask.from_stream.is_some()
                || choice_row.place != place
                || ask.writer != stored.owner
                || !is_owner
            {
                return Err(refuse(
                    words::RELAY_DENIED,
                    "only the intended Owner or a valid press may settle a choice".into(),
                ));
            }
            let winner_key = super::choice::choice_winner_key(room, target_turn);
            if call.view.get(&winner_key).is_some() {
                return Err(refuse(
                    words::RELAY_CLOSED,
                    "choice is already closed".into(),
                ));
            }
            Ok(Some(winner_key))
        }
        (ChoiceOrigin::Forbidden, Some(target_turn)) => {
            if call
                .view
                .get(&super::choice::choice_key(room, target_turn))
                .is_some()
            {
                return Err(refuse(
                    words::RELAY_DENIED,
                    "a choice card can only be settled by the intended Owner or a valid press"
                        .into(),
                ));
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

/// A private post already sees just its thread and the permitted anchor. A full
/// public read also checks each qualifying turn's place before naming its author.
fn standing_participants(
    read: &Read,
    room: Id,
    root: Id,
    author: Id,
    here: impl Fn(Id) -> bool,
) -> BTreeSet<Id> {
    let mut authors = BTreeSet::new();
    for prior in &read.standing.turns {
        if prior.row.author != author
            && prior.end == End::Complete
            && prior.row.room == room
            && (prior.id == root || prior.row.thread == Some(root))
            && !read.standing.unseen.contains(&prior.id)
            && here(prior.id)
        {
            authors.insert(prior.row.author);
        }
    }
    authors
}

fn plan_thread_root(read: &Read, plan: &PostPlan) -> Option<Id> {
    plan.new_turn.as_ref().and_then(|t| t.thread).or_else(|| {
        read.shown
            .get(&plan.turn)
            .and_then(|&i| read.standing.turns[i].row.thread)
    })
}

fn is_public_thread_places(
    private_thread: bool,
    conversation_place: Option<Place>,
    anchor_place: Option<Place>,
    place: Place,
) -> bool {
    !private_thread && conversation_place == Some(place) && anchor_place == Some(place)
}

/// True only when a thread post stands at the room's own public place: not marked
/// `private_thread`, with both the room's conversation row (`conversation_place`) and the
/// thread's trunk anchor turn visible and standing at `place`.
fn is_public_thread_at_place(
    call: &Call<'_>,
    room: Id,
    place: Place,
    root: Id,
    private_thread: bool,
    conversation_place: Option<Place>,
) -> bool {
    if private_thread || conversation_place != Some(place) {
        return false;
    }
    let anchor_place = call
        .view
        .get(&turn_row_key(room, root))
        .map(|row| row.place);
    is_public_thread_places(private_thread, conversation_place, anchor_place, place)
}

/// Only the writer sees earlier turns. The hearing gets just this set of prior authors.
/// Addressed replies and completions join the index but need no list of their own.
#[allow(clippy::too_many_arguments)]
fn thread_participants(
    call: &Call<'_>,
    read: &Read,
    plan: &PostPlan,
    place: Place,
    indexing: bool,
    private_thread: bool,
    conversation_place: Option<Place>,
    mut batch: Batch,
) -> Result<(Batch, Vec<Id>), Refusal> {
    let turn = match &plan.new_turn {
        Some(turn) if turn.end == End::Complete => turn,
        None if indexing
            && !private_thread
            && plan.messages.last().and_then(|m| m.row.end) == Some(End::Complete) =>
        {
            let Some(&i) = read.shown.get(&plan.turn) else {
                return Ok((batch, Vec::new()));
            };
            &read.standing.turns[i].row
        }
        _ => return Ok((batch, Vec::new())),
    };
    let Some(root) = turn.thread else {
        return Ok((batch, Vec::new()));
    };
    let room = turn.room;
    let public_thread =
        is_public_thread_at_place(call, room, place, root, private_thread, conversation_place);
    let public_thread_index = indexing && public_thread;
    let (authors, author_indexed) = if plan.new_turn.is_none() || !turn.addressed_to.is_empty() {
        let indexed = public_thread_index
            && call
                .view
                .get(&room_index::participant_key(room, root, turn.author))
                .is_some_and(|row| row.place == place);
        (BTreeSet::new(), indexed)
    } else if !public_thread_index {
        let authors = if private_thread {
            standing_participants(read, room, root, turn.author, |_| true)
        } else {
            let here = |id| {
                (id == root && !public_thread)
                    || call
                        .view
                        .get(&turn_row_key(room, id))
                        .is_some_and(|row| row.place == place)
            };
            standing_participants(read, room, root, turn.author, here)
        };
        (authors, false)
    } else {
        room_index::thread_participants_for_post(call, read, room, place, root, turn.author)
    };
    if public_thread_index && !author_indexed {
        batch = batch.put(room_index::participant_row(
            room,
            place,
            root,
            turn.author,
            plan.turn,
        )?);
    }
    Ok((batch, authors.into_iter().take(4096).collect()))
}

/// The write of one planned post: the conversation's, the session's, the turn's and each message's rows, each born
/// once (expected absent), stamped at the band `stamped_level` gives; this pack's head, line and tail rows; and a row
/// for each of `files`. `host_ended` is kept beside the end, on the message that holds it.
#[allow(clippy::too_many_arguments)]
fn write_post(
    call: &Call<'_>,
    read: &Read,
    ask: &PostAsk,
    stream: Option<StreamRows>,
    stated: Option<u8>,
    origin: ChoiceOrigin,
    private_thread: bool,
    files: &[super::turn_files::Looked],
    host_ended: bool,
) -> Result<Answer, Refusal> {
    let cx = call.cx;
    let room = ask.placing.room;
    // A thread's words are written at the place the act was judged at (the thread's, for a private thread); a
    // stream's at its row's own place. Never at a place the input names.
    let place = stream.as_ref().map_or(cx.place, |s| s.place);
    let choice_winner = if ask.from_stream.is_none() {
        guard_choice(call, read, ask, origin, place)?
    } else {
        None
    };
    let mut plan = match turn_plan::plan_hand_over(&read.standing, ask, limits(call)?) {
        Ok(HandedOver::Posted(plan)) => plan,
        // A drop says so in the answer's word; the idle firing's wait arms the deadline again.
        Ok(over @ (HandedOver::Dropped | HandedOver::Waits)) => {
            let answer = stream
                .and_then(|s| s.writer_left)
                .ok_or_else(|| refused(PlanRefused::WriterLeftRoom(ask.writer)))?;
            return Ok(if over == HandedOver::Dropped {
                answer.ending_in(receipts::DROPPED)
            } else {
                answer
            });
        }
        Err(refusal) => return Err(refused(refusal)),
    };
    let choice_winner = match choice_winner {
        Some(key) => Some(key),
        None if ask.from_stream.is_some() => guard_choice(call, read, ask, origin, place)?,
        None => None,
    };
    // This pack's rows first: the once-for guard is read there. Then the band: no lower than the strictest band of
    // every row this act was served (the core's commit refuses a kept row below it).
    let mut batch = pack_rows(call, read, &plan, room, place, Batch::new())?;
    if let Some(winner_key) = choice_winner {
        let winner = super::choice::ChoiceWinner { turn: plan.turn };
        let draft = Draft::in_form(winner_key.clone(), kinds::CHOICE_WINNER, place, &winner)
            .map_err(|e| form_refused("the choice winner", e))?;
        batch = batch.expect(winner_key, Expected::Absent).put(draft);
    }
    // A private thread implies its conversation already stands at the room's place; never read
    // that room-place conversation row (or any room-wide index marker) from a private thread post.
    let indexing = crate::room_index_written();
    let needs_thread_place_row = indexing
        && private_thread
        && plan.new_turn.is_some()
        && call
            .view
            .get(&room_index::place_key(room, &place)?)
            .is_none();
    let conversation_place = (!private_thread)
        .then(|| {
            call.view
                .get(&conversation_row_key(room))
                .map(|row| row.place)
        })
        .flatten();
    let conversation_stands = private_thread || conversation_place.is_some();
    let (mut batch, participants) = thread_participants(
        call,
        read,
        &plan,
        place,
        indexing,
        private_thread,
        conversation_place,
        batch,
    )?;
    let band = stamped_level(stated, call.view.strictest());
    let born =
        |batch: Batch, draft: Draft| batch.expect(draft.key.clone(), Expected::Absent).put(draft);
    let conversation = conversation_of(room);
    if !conversation_stands && read.standing.turns.is_empty() {
        // The room's roster reads the conversation and every row under it (keeper-4's `within`).
        let body = ConversationBody {
            person: ask.writer,
            at: ask.at,
            level: band,
            within: Some(Within::Room(room)),
            kept: Vec::new(),
        };
        batch = born(
            batch,
            Draft::in_form(conversation_row_key(room), TABLE_CONVERSATION, place, &body)
                .map_err(|e| form_refused("the conversation", e))?,
        );
    }
    if plan.session_opens {
        let body = SessionBody {
            conversation,
            at: ask.at,
            anchor: None,
            seated: None,
            level: band,
            kept: Vec::new(),
        };
        batch = born(
            batch,
            Draft::in_form(
                session_key(conversation, SessionId(plan.session)),
                TABLE_SESSION,
                place,
                &body,
            )
            .map_err(|e| form_refused("the session", e))?,
        );
    }
    batch = index_post_markers(
        call,
        read,
        room,
        place,
        &plan,
        indexing,
        private_thread,
        conversation_place,
        needs_thread_place_row,
        batch,
    )?;
    if let Some(turn) = &plan.new_turn {
        let body = turn_body_with_participants(turn, String::new(), band, participants)
            .map_err(|e| form_refused("the turn", e))?;
        batch = born(
            batch,
            Draft::in_form(turn_row_key(room, plan.turn), TABLE_TURN, place, &body)
                .map_err(|e| form_refused("the turn", e))?,
        );
        for draft in room_index::turn_rows(room, place, turn.at, plan.turn, turn.session)?
            .into_iter()
            .filter(|_| indexing && !private_thread)
        {
            batch = born(batch, draft);
        }
        for draft in room_index::place_turn_rows(room, place, turn.at, plan.turn)?
            .into_iter()
            .filter(|_| indexing)
        {
            batch = born(batch, draft);
        }
        for draft in room_index::link_rows(room, place, turn, plan.turn)?
            .into_iter()
            .filter(|_| indexing && !private_thread)
        {
            batch = born(batch, draft);
        }
        for draft in room_index::ask_rows(room, place, turn, plan.turn)?
            .into_iter()
            .filter(|_| indexing && !private_thread)
        {
            batch = born(batch, draft);
        }
    }
    for message in &mut plan.messages {
        let host_ended = host_ended && message.row.end.is_some();
        // The plan's text is moved into its row: what follows takes the messages' ids and orders alone.
        let text = std::mem::take(&mut message.text);
        let body = message_body_ended(room, &message.row, text, band, host_ended)
            .map_err(|e| form_refused("a message", e))?;
        batch = born(
            batch,
            Draft::in_form(
                message_row_key(room, plan.turn, message.id),
                TABLE_MESSAGE,
                place,
                &body,
            )
            .map_err(|e| form_refused("a message", e))?,
        );
        if indexing && !private_thread {
            batch = born(
                batch,
                room_index::message_row(room, place, message.id, plan.turn)?,
            );
            if let Some(draft) =
                room_index::answering_message_row(room, place, &message.row, message.id)?
            {
                batch = born(batch, draft);
            }
        }
    }
    for draft in super::turn_files::rows(call, room, place, &plan, &ask.parts, files)? {
        batch = born(batch, draft);
    }
    // The head after the act is named only when this act is shown its turn (or it is the turn just written).
    let head = plan
        .head
        .filter(|head| *head == plan.turn || !read.standing.unseen.contains(head));
    let posted = Posted {
        turn: plan.turn,
        messages: plan.messages.iter().map(|m| m.id).collect(),
        session: plan.session,
        head,
        head_moved: plan.head_moved,
        end: ask.end,
    };
    let Some(stream) = stream else {
        return Ok(done(&posted, batch).ending_in(plan.word));
    };
    let batch = stream.dropping.iter().cloned().fold(batch, Batch::delete);
    let batch = stream.putting.into_iter().fold(batch, Batch::put);
    let mut answer = match stream.flushed {
        Some(output) => Answer {
            output,
            batch,
            ..Answer::default()
        }
        .ending_in(receipts::ARRIVING),
        None => done(
            &StreamEnded {
                posted: Some(posted),
            },
            batch,
        )
        .ending_in(plan.word),
    };
    if let Some(key) = stream.disarming {
        answer = answer.disarming(verbs::STREAM_END_IDLE, key);
    }
    if let Some((key, at)) = stream.arming {
        answer = answer.arming(verbs::STREAM_END_IDLE, key, at);
    }
    Ok(answer)
}

/// Completes room-level index markers on a public post, or writes only this private thread's own
/// `ROOM_BY_PLACE` place row on a private thread post (never touching room-wide markers).
#[allow(clippy::too_many_arguments)]
fn index_post_markers(
    call: &Call<'_>,
    read: &Read,
    room: Id,
    place: Place,
    plan: &PostPlan,
    indexing: bool,
    private_thread: bool,
    conversation_place: Option<Place>,
    needs_thread_place_row: bool,
    mut batch: Batch,
) -> Result<Batch, Refusal> {
    if !indexing {
        return Ok(batch);
    }
    if private_thread {
        if needs_thread_place_row {
            batch = batch.put(room_index::place_row(room, place)?);
        }
        return Ok(batch);
    }
    if call.view.get(&room_index::marker_key(room)).is_none() {
        batch = room_index::complete(call, read, room, place, batch)?;
    }
    if call.view.get(&room_index::place_marker_key(room)).is_none() {
        batch = room_index::complete_by_place(call, read, room, place, batch)?;
    } else if plan.new_turn.is_some()
        && call
            .view
            .get(&room_index::place_key(room, &place)?)
            .is_none()
    {
        batch = batch.put(room_index::place_row(room, place)?);
    }
    if call.view.get(&room_index::links_marker_key(room)).is_none() {
        batch = room_index::complete_links(call, read, room, place, batch)?;
    }
    if let Some(root) = plan_thread_root(read, plan)
        && !private_thread
        && conversation_place == Some(place)
        && call
            .view
            .get(&room_index::participants_marker_key(room))
            .is_none()
        && is_public_thread_at_place(call, room, place, root, private_thread, conversation_place)
    {
        batch = room_index::complete_participants(call, read, room, place, batch)?;
    }
    room_index::index_asks(call, read, room, place, plan, batch)
}

/// This pack's rows of a post: the rows the plan expects as it read them, the head it moves, the line it marks, the
/// tail of a turn it goes on with, and the once-for guard of TALK-I5.
fn pack_rows(
    call: &Call<'_>,
    read: &Read,
    plan: &PostPlan,
    room: Id,
    place: Place,
    mut batch: Batch,
) -> Result<Batch, Refusal> {
    for expected in &plan.expects_rows {
        let (key, is) = expected.in_the_store(room);
        batch = batch.expect(key, is);
    }
    if plan.head_moved {
        batch = batch.put(head_row(place, room, plan.head.unwrap_or(plan.turn))?);
    }
    if let Some((parent, child)) = plan.main_child {
        batch = batch.put(line_row(place, room, parent, child)?);
    }
    if let Some(tail) = plan.tail {
        batch = batch.put(Draft::new(
            turn_plan::tail_key(room, tail.turn),
            kinds::TURN_TAIL,
            place,
            postcard::to_allocvec(&tail.last_order).map_err(|e| form_refused("the tail", e))?,
        ));
    }
    // TALK-I5: the guard hangs on the ANSWER (a row under its key: it goes with the answer's erase), and one lock for
    // each once-for key under the ANSWERED turn names it. While a lock's answer stands, a second answer is refused:
    // naming the first when this act is shown it, naming no id when not. A lock whose answer was erased is passed
    // over, never written again: the post takes the next generation, and of two posts that read the same generation
    // absent the Store lets one land.
    for once in &plan.expects_no_answer {
        let mut generation = 0u32;
        let key = loop {
            let key = turn_plan::once_key(room, *once, generation);
            let Some(row) = call.view.get(&key) else {
                break key;
            };
            match postcard::from_bytes::<Id>(&row.body) {
                Ok(first)
                    if call
                        .view
                        .get(&turn_plan::answer_guard_key(room, first))
                        .is_some() =>
                {
                    return Err(refused(if read.turn_shown(&first) {
                        PlanRefused::AlreadyAnswered { first }
                    } else {
                        PlanRefused::AnsweredOutOfSight
                    }));
                }
                _ => generation = generation.saturating_add(1),
            }
        };
        batch = batch.expect(key.clone(), Expected::Absent).put(Draft::new(
            key,
            kinds::TURN_ONCE,
            place,
            postcard::to_allocvec(&plan.turn).map_err(|e| form_refused("the once-for lock", e))?,
        ));
    }
    if !plan.expects_no_answer.is_empty() {
        let key = turn_plan::answer_guard_key(room, plan.turn);
        batch = batch.expect(key.clone(), Expected::Absent).put(Draft::new(
            key,
            kinds::TURN_ONCE,
            place,
            Vec::from(*b"answers"),
        ));
    }
    Ok(batch)
}

/// What a link of a served row may name: a turn, a message or a session this act is shown. The whole room's read
/// answers from what it read; the index's read by point reads of the rows named (`room_index`).
trait Sight {
    fn shown_turn(&self, id: Id) -> Option<Turn>;
    fn message_turn(&self, message: &Id) -> Option<Id>;
    fn session_shown(&self, id: &Id) -> bool;

    fn turn_shown(&self, id: &Id) -> bool {
        self.shown_turn(*id).is_some()
    }

    // Follow the filtered message to its actual turn, not the thread root or parent.
    fn answered(&self, reply: &Turn) -> Option<AnsweredLink> {
        let message = reply.answers?;
        let turn = self.message_turn(&message)?;
        let ask = self.shown_turn(turn)?;
        // The ask index also holds addressed job ends and carried replies to requests.
        if ask.room != reply.room || !room_index::is_ask(&ask) || ask.mark.is_some() {
            return None;
        }
        Some(AnsweredLink {
            message,
            turn,
            author: ask.author,
        })
    }
}

impl Sight for Read {
    fn shown_turn(&self, id: Id) -> Option<Turn> {
        Some(self.standing.turns[*self.shown.get(&id)?].row.clone())
    }
    fn turn_shown(&self, id: &Id) -> bool {
        self.shown.contains_key(id)
    }
    fn message_turn(&self, message: &Id) -> Option<Id> {
        self.standing.quotable.get(message).map(|m| m.turn)
    }
    fn session_shown(&self, id: &Id) -> bool {
        self.shown_sessions.contains(id)
    }
}

/// A turn as a read serves it: its row and its messages in order, each with its text as the view gave it. ONE rule
/// for every link field: an id of a turn or a message this act is not shown (it stands unseen, was erased, or never
/// was) is cleared before the row is served, so no served row names it. ONE end for a turn: the row is served with the
/// turn's newest end (on its last message), so a turn a later post completed reads Complete on its row too, and with
/// the mark `HostEnded` when that end's words are the host's own; the stored row is not rewritten.
/// `sight` judges links; `messages` supplies the texts.
fn seen_by(sight: &dyn Sight, messages: &BTreeMap<Id, Held>, turn: &StandingTurn) -> TurnSeen {
    let turn_shown = |id: &Id| sight.turn_shown(id);
    let message_shown = |id: &Id| sight.message_turn(id).is_some();
    let session_shown = |id: &Id| sight.session_shown(id);
    let mut row = turn.row.clone();
    row.follows = row.follows.filter(turn_shown);
    row.thread = row.thread.filter(turn_shown);
    row.regenerates = row.regenerates.filter(turn_shown);
    row.once_for = row.once_for.filter(|once| turn_shown(&once.turn));
    row.asks_again = row.asks_again.filter(|ask| turn_shown(&ask.turn));
    row.answers = row.answers.filter(message_shown);
    row.started_session = row.started_session.filter(session_shown);
    row.end = turn.end;
    let last = turn.messages.last().and_then(|id| messages.get(id));
    if last.is_some_and(|(_, _, host_ended)| *host_ended) {
        row.mark = row.mark.or(Some(TurnMark::HostEnded));
    }
    let message = |id: &Id, (row, text, _): &Held| {
        let mut row = row.clone();
        row.parent = row.parent.filter(message_shown);
        row.answers = row.answers.filter(message_shown);
        row.quote = row.quote.filter(|quote| message_shown(&quote.message));
        MessageSeen {
            message: *id,
            row,
            text: Some(text.clone()),
            // The marks are read last, on the turns a read serves (`reactions::mark`).
            reactions: Vec::new(),
        }
    };
    TurnSeen {
        turn: turn.id,
        answered: sight.answered(&row),
        row,
        messages: turn
            .messages
            .iter()
            .filter_map(|id| messages.get(id).map(|held| message(id, held)))
            .collect(),
        end: turn.end,
        reactions: Vec::new(),
    }
}

/// The strip of one quote, under the READER's own view: the quoted words while the quoted message is shown (a message
/// is born once, so it never reads stale); `Withheld`, with no word, when it is not shown, erased or out of sight
/// alike, so the strip tells its reader nothing of which, and names no id of it.
fn strip(read: &Read, by_message: Id, quote: crate::forms::QuoteArgs) -> QuoteStrip {
    match read.messages.get(&quote.message) {
        Some((_, text, _)) => {
            let words = text
                .chars()
                .skip(quote.start as usize)
                .take(quote.end.saturating_sub(quote.start) as usize)
                .collect();
            QuoteStrip {
                by_message,
                quote: Some(quote),
                state: StripState::Fresh,
                text: Some(words),
            }
        }
        None => QuoteStrip {
            by_message,
            quote: None,
            state: StripState::Withheld,
            text: None,
        },
    }
}

fn page_refused(refused: crate::room_pages::PageRefused) -> Refusal {
    refuse(words::PAGE_REFUSED, refused.reason().into())
}

/// When a thread shows as live: the act's moment, and `talk.thread.fresh_for` in milliseconds.
#[derive(Clone, Copy)]
struct Freshness {
    now: Moment,
    fresh_for_ms: u64,
}

/// Apply edits only to the reader's messages, before deriving headers, views or exchanges.
fn finish_turns(call: &Call<'_>, turns: &mut [TurnSeen]) -> Vec<crate::turn_files::TurnFiles> {
    super::edits::lay_over(call, turns);
    super::reactions::mark(call, turns);
    super::turn_files::beside(call, turns)
}

/// The single-turn read adds marks, files and relay evidence in `inward::read`.
fn read_turn(call: &Call<'_>, mut turn: Option<TurnSeen>) -> (Answer, bool) {
    super::edits::lay_over(call, turn.as_mut_slice());
    let empty = turn.is_none();
    (super::inward::read(call, turn), empty)
}

/// Both histories supply visible reply metadata in (time, id) order. Keep only
/// the roots on this page, then emit in page order, not reply or key order.
fn thread_summaries(
    turns: &[TurnSeen],
    replies: impl Iterator<Item = (Id, Moment, Id)>,
) -> Vec<RootThreadSummary> {
    let mut roots: BTreeMap<_, _> = turns.iter().map(|t| (t.turn, None)).collect();
    for (root_turn, at, author) in replies {
        let Some(slot) = roots.get_mut(&root_turn) else {
            continue;
        };
        let summary = slot.get_or_insert_with(|| RootThreadSummary {
            root_turn,
            reply_count: 0,
            latest_reply_at: at,
            participants: Vec::new(),
        });
        summary.reply_count = summary.reply_count.saturating_add(1);
        summary.latest_reply_at = summary.latest_reply_at.max(at);
        if summary.participants.len() < 8 && !summary.participants.contains(&author) {
            summary.participants.push(author);
        }
    }
    turns
        .iter()
        .filter_map(|t| roots.remove(&t.turn).flatten())
        .collect()
}

/// Both the indexed read and the whole-room read have now cut the page to the
/// reader's view. Judge its sources before discarding any of the bodies.
fn room_page(
    call: &Call<'_>,
    args: &ReadRoomInput,
    mut turns: Vec<TurnSeen>,
    next_after: Option<RoomAfter>,
    head: Option<Id>,
    read_on: Option<RoomAfter>,
    thread_summaries: Vec<RootThreadSummary>,
) -> Answer {
    super::imported::link_page(call, &mut turns);
    // Before the cut to headers and the exchanges: each form of the page is made from these turns.
    let turn_files = finish_turns(call, &mut turns);
    let word_sources = owner_words::sources(call, call.cx.actor.id, &turns);
    let include_exchange = args.exchange && args.limit.is_none();
    let exchanges = crate::exchange::of_page(&mut turns, args.speech_only, include_exchange);
    let (turns, turn_headers) = match args.limit {
        Some(limit) => {
            let headers = turns.into_iter().map(|t| TurnHeader::from_seen(t, limit));
            (Vec::new(), headers.collect())
        }
        None => (turns, Vec::new()),
    };
    let page = RoomPage {
        turns,
        next_after,
        head,
        read_on,
        turn_headers,
    };
    done(
        &crate::forms::RoomPageWithFiles {
            page: crate::forms::RoomPageWithSources {
                page,
                word_sources,
                exchanges,
            },
            turn_files,
            thread_summaries,
        },
        Batch::new(),
    )
}

/// The six reads, cut from what the act's view gave.
fn answer_read(
    call: &Call<'_>,
    read: &Read,
    ask: ReadAsk,
    rows: usize,
    fresh: Freshness,
) -> Result<(Answer, bool), Refusal> {
    let mut by_time: Vec<&StandingTurn> = read
        .standing
        .turns
        .iter()
        .filter(|t| !read.standing.unseen.contains(&t.id))
        .collect();
    by_time.sort_by_key(|t| (t.row.at, t.id));
    // A read's subject this act is not shown names nothing: its replies, its thread and a span from it answer as for
    // an id that never was, so no read tells a link that `seen_by` clears.
    let shown = |id: Id| read.turn_shown(&id);
    // A thread's trunk anchor may sit at the room's own place outside a private thread's place:
    // when visible turns at this place hang off `anchor`, point-read that trunk anchor directly.
    let thread_anchor_shown = |room: Id, anchor: Id| -> bool {
        shown(anchor)
            || (by_time.iter().any(|t| t.row.thread == Some(anchor))
                && call
                    .view
                    .get(&turn_row_key(room, anchor))
                    .and_then(|row| turn_of(&row))
                    .is_some_and(|(turn, ..)| turn.room == room && turn.thread.is_none()))
    };
    let page = |list: &[&StandingTurn],
                after: Option<Id>|
     -> Result<(Vec<TurnSeen>, Option<Id>), Refusal> {
        let cut =
            crate::room_pages::cut_page_after(list, |t| t.id, after, rows).map_err(page_refused)?;
        Ok((
            list[cut.start..cut.end]
                .iter()
                .map(|t| seen_by(read, &read.messages, t))
                .collect(),
            cut.next_after,
        ))
    };
    let answer = match ask {
        ReadAsk::Room(args) => {
            // In the order asked: newest first is the same list read from its end, so `after` a turn is the turns
            // before it, and a page's last turn is where the next page of that order starts.
            let mut ordered = by_time.clone();
            if args.roots_only {
                ordered.retain(|t| t.row.thread.is_none());
            }
            if args.order == Some(RoomOrder::NewestFirst) {
                ordered.reverse();
            }
            let after = args.after.map(RoomFrom::turn);
            let (turns, next) = page(&ordered, after)?;
            let at_of = |id: Id| {
                read.shown.get(&id).map(|&i| RoomAfter {
                    at: read.standing.turns[i].row.at,
                    turn: id,
                })
            };
            let next_after = next.and_then(at_of);
            // Where to read on from, more following now or not: the page's last turn, or the turn it was handed.
            let read_on = turns.last().map(|t| t.turn).or(after).and_then(at_of);
            // The head's id only when its turn is shown to this act: a reader not shown it posts and moves the head
            // with none (the plan takes this machine's head), and learns no id and no turn's standing.
            let head = read.standing.head_shown();
            let summaries = if args.roots_only {
                let replies = by_time
                    .iter()
                    .filter_map(|t| Some((t.row.thread?, t.row.at, t.row.author)));
                thread_summaries(&turns, replies)
            } else {
                Vec::new()
            };
            (
                room_page(call, &args, turns, next_after, head, read_on, summaries),
                false,
            )
        }
        ReadAsk::Thread(args) => {
            let anchor_shown = thread_anchor_shown(args.room, args.thread);
            // Only messages shown on the root or a reply are targets. A private
            // thread can be shown without the root's messages at this place.
            let mut targets = BTreeSet::<Id>::new();
            if anchor_shown && args.include_answers {
                for t in &by_time {
                    if t.id == args.thread || t.row.thread == Some(args.thread) {
                        targets.extend(t.messages.iter().copied());
                    }
                }
            }
            let mut list: Vec<&StandingTurn> = by_time
                .iter()
                .copied()
                .filter(|t| {
                    anchor_shown
                        && (t.row.thread == Some(args.thread)
                            || (args.include_answers
                                && t.id != args.thread
                                && t.row.answers.is_some_and(|id| targets.contains(&id))))
                })
                .collect();
            let mut last_at = list.last().map(|t| t.row.at);
            if args.order == Some(RoomOrder::NewestFirst) {
                list.reverse();
                // A private thread can name an anchor outside this place. Only
                // include the root when it is itself in the visible history.
                if let Some(&i) = read.shown.get(&args.thread) {
                    let root = &read.standing.turns[i];
                    if root.row.thread.is_none() {
                        last_at = last_at.max(Some(root.row.at));
                        list.push(root);
                    }
                }
            }
            let (mut turns, next_after) = page(&list, args.after)?;
            let turn_files = finish_turns(call, &mut turns);
            let live =
                last_at.is_some_and(|at| fresh.now.0.saturating_sub(at.0) <= fresh.fresh_for_ms);
            let empty = turns.is_empty();
            (
                done(
                    &ThreadPage {
                        turns,
                        next_after,
                        count: list.len() as u64,
                        last_at,
                        live,
                        turn_files,
                    },
                    Batch::new(),
                ),
                empty,
            )
        }
        ReadAsk::Replies(args) => {
            let list: Vec<&StandingTurn> = by_time
                .iter()
                .copied()
                .filter(|t| shown(args.turn) && t.row.follows == Some(args.turn))
                .collect();
            let (mut replies, next_after) = page(&list, args.after)?;
            let turn_files = finish_turns(call, &mut replies);
            // From the rows as stored: a served row's quote of a message not shown is cleared, its strip says Withheld.
            let strips = replies
                .iter()
                .flat_map(|reply| reply.messages.iter())
                .filter_map(|message| {
                    read.messages
                        .get(&message.message)
                        .and_then(|(row, ..)| row.quote)
                        .map(|quote| strip(read, message.message, quote))
                })
                .collect();
            let empty = replies.is_empty();
            (
                done(
                    &RepliesPage {
                        replies,
                        strips,
                        next_after,
                        turn_files,
                    },
                    Batch::new(),
                ),
                empty,
            )
        }
        ReadAsk::Turn(args) => {
            let turn = read
                .shown
                .get(&args.turn)
                .map(|&i| seen_by(read, &read.messages, &read.standing.turns[i]));
            read_turn(call, turn)
        }
        ReadAsk::Span(args) => {
            if !shown(args.after) || !shown(args.through) {
                return Err(refuse(
                    words::SHAPE_REFUSED,
                    crate::conversation_shape::ShapeRefused::NotInConversation
                        .reason()
                        .into(),
                ));
            }
            let mut turns: Vec<TurnSeen> = span(read, &args)?
                .iter()
                .map(|t| seen_by(read, &read.messages, t))
                .collect();
            let turn_files = finish_turns(call, &mut turns);
            let empty = turns.is_empty();
            (done(&SpanRead { turns, turn_files }, Batch::new()), empty)
        }
        ReadAsk::TurnModels(args) => {
            let list = match args.thread {
                Some(anchor) if thread_anchor_shown(args.room, anchor) => by_time
                    .into_iter()
                    .filter(|t| t.row.thread == Some(anchor))
                    .collect(),
                Some(_) => Vec::new(),
                None => main_line(read)?,
            };
            let cut = crate::room_pages::cut_page_after(&list, |t| t.id, args.after, rows)
                .map_err(page_refused)?;
            let turns: Vec<_> = list[cut.start..cut.end]
                .iter()
                .map(|t| TurnModel {
                    turn: t.id,
                    model: call.core.turn_making_model(&turn_row_key(args.room, t.id)),
                })
                .collect();
            let empty = turns.is_empty();
            (
                done(
                    &TurnModels {
                        turns,
                        next_after: cut.next_after,
                    },
                    Batch::new(),
                ),
                empty,
            )
        }
    };
    Ok(answer)
}

fn shape(read: &Read) -> Result<crate::conversation_shape::ConversationShape, Refusal> {
    use crate::conversation_shape::{ConversationShape, SessionPlacement, ShapeRecord};

    ConversationShape::new(read.standing.turns.iter().map(|t| ShapeRecord {
        id: t.id,
        parent: t.row.follows,
        thread: t.row.thread.is_some(),
        live: true,
        placement: Some(SessionPlacement::Ordinary {
            session: t.row.session,
        }),
        at: t.row.at.0,
    }))
    .map_err(|r| refuse(words::SHAPE_REFUSED, r.reason().into()))
}

fn shown_path<'a>(read: &'a Read, ids: &[Id]) -> Vec<&'a StandingTurn> {
    ids.iter()
        .filter_map(|id| read.shown.get(id))
        .map(|&i| &read.standing.turns[i])
        .collect()
}

fn main_line(read: &Read) -> Result<Vec<&StandingTurn>, Refusal> {
    let Some(head) = read.standing.head_shown() else {
        return Ok(Vec::new());
    };
    let line = shape(read)?
        .main_line_to(head)
        .map_err(|r| refuse(words::SHAPE_REFUSED, r.reason().into()))?;
    Ok(shown_path(read, &line.path))
}

/// `talk.read.span`: the turns after `after` through `through`. On the trunk it is the MAIN LINE (each turn the
/// one the next follows: the window of a model call and a fold read the log through it); in a thread it is the
/// exact reply chain, under every rule of `conversation_shape::branch_span` (a span that leaves a worker
/// sub-session is refused `SpanExitsWorker`).
fn span<'a>(read: &'a Read, args: &ReadSpanArgs) -> Result<Vec<&'a StandingTurn>, Refusal> {
    let shape = shape(read)?;
    let path = shape
        .chain_to_root(args.through)
        .map_err(|r| refuse(words::SHAPE_REFUSED, r.reason().into()))?;
    let shown = |id: &Id| read.shown.get(id).map(|&i| &read.standing.turns[i].row);
    let on_trunk = |id: &Id| shown(id).is_some_and(|row| row.thread.is_none());
    let ids = if on_trunk(&args.through) && on_trunk(&args.after) {
        if args.include_forks {
            return Err(refuse(
                words::SHAPE_REFUSED,
                crate::conversation_shape::ShapeRefused::SpanHasForks
                    .reason()
                    .into(),
            ));
        }
        let from = path
            .iter()
            .position(|id| *id == args.after)
            .ok_or_else(|| {
                refuse(
                    words::SHAPE_REFUSED,
                    crate::conversation_shape::ShapeRefused::SpanAnchorNotAncestor
                        .reason()
                        .into(),
                )
            })?;
        let line = path[from + 1..].to_vec();
        let session = |id: &Id| shown(id).map_or_else(|| unseen_session(*id), |row| row.session);
        if args
            .session
            .is_some_and(|s| line.iter().any(|id| session(id) != s))
        {
            return Err(refuse(
                words::SHAPE_REFUSED,
                crate::conversation_shape::ShapeRefused::SpanOtherSession
                    .reason()
                    .into(),
            ));
        }
        line
    } else {
        shape
            .branch_span(args.after, args.through, args.session, args.include_forks)
            .map_err(|r| refuse(words::SHAPE_REFUSED, r.reason().into()))?
    };
    Ok(shown_path(read, &ids))
}

/// Minimal `TurnSeen` for `wake_batch` / `owner_words::sources` on an unindexed room: skips
/// unrelated `Sight` checks and returns `None` for incomplete turns.
fn wake_seen_from_standing(
    read: &Read,
    messages: &BTreeMap<Id, Held>,
    turn: &StandingTurn,
) -> Option<TurnSeen> {
    if turn.end != End::Complete {
        return None;
    }
    let mut row = turn.row.clone();
    row.asks_again = row.asks_again.filter(|ask| read.turn_shown(&ask.turn));
    row.end = turn.end;
    let last = turn.messages.last().and_then(|id| messages.get(id));
    if last.is_some_and(|(_, _, host_ended)| *host_ended) {
        row.mark = row.mark.or(Some(TurnMark::HostEnded));
    }
    let messages = turn
        .messages
        .iter()
        .filter_map(|id| {
            let (mrow, text, _) = messages.get(id)?;
            Some(MessageSeen {
                message: *id,
                row: mrow.clone(),
                text: Some(text.clone()),
                reactions: Vec::new(),
            })
        })
        .collect();
    Some(TurnSeen {
        turn: turn.id,
        answered: None,
        row,
        messages,
        end: turn.end,
        reactions: Vec::new(),
    })
}

/// Direct room walk for `wake_batch::since`: checks `house_access::conversation_match`, reuses
/// one `Points` (or one `read_room` fallback) across all pages, skips `head_for_read()`,
/// unrelated enrichers, lead/taken turn message scans, and postcard encode+decode round-trips.
pub(super) fn for_each_wake_page(
    call: &Call<'_>,
    room: Id,
    lead: Id,
    mut read_on: Option<RoomAfter>,
    page: usize,
    taken: &impl Fn(Id) -> bool,
    mut on_page: impl FnMut(usize, Vec<TurnSeen>),
) -> Result<Option<RoomAfter>, Refusal> {
    if house_access::conversation_match(call, room) == house_access::ConversationMatch::Mismatch {
        return Ok(read_on);
    }
    let page = page.max(1);
    let read = read_room_for_read(call, room)?;
    let mut by_time: Vec<&StandingTurn> = read
        .standing
        .turns
        .iter()
        .filter(|t| !read.standing.unseen.contains(&t.id))
        .collect();
    by_time.sort_by_key(|t| (t.row.at, t.id));
    let mut start = match read_on {
        Some(after) => {
            let pos = by_time
                .iter()
                .position(|t| t.id == after.turn)
                .ok_or_else(|| page_refused(crate::room_pages::PageRefused::CursorNotInList))?;
            read_on = Some(RoomAfter {
                at: by_time[pos].row.at,
                turn: by_time[pos].id,
            });
            pos + 1
        }
        None => 0,
    };
    loop {
        let end = start.saturating_add(page).min(by_time.len());
        let slice = &by_time[start..end];
        let mut turns = Vec::new();
        for t in slice {
            if t.row.author == lead || taken(t.id) {
                continue;
            }
            if let Some(seen) = wake_seen_from_standing(&read, &read.messages, t) {
                turns.push(seen);
            }
        }
        let page_read_on = slice.last().map(|t| RoomAfter {
            at: t.row.at,
            turn: t.id,
        });
        on_page(slice.len(), turns);
        read_on = page_read_on.or(read_on);
        if end >= by_time.len() {
            break;
        }
        start = end;
    }
    Ok(read_on)
}

/// `talk.read.asks`: the reader's open asks in every room its view gives at the act's place. An ask is a turn that
/// addresses the reader and answers no message; it is open while no turn (or message) the reader is shown answers one
/// of its messages. An answer (a turn that names a message it answers) is not an ask, though it addresses the asker,
/// as the room kit's answer does (tools/m2/attach.sh, M2_ANSWER): it closes the ask and opens none.
/// An answer sits in the ask's own room (a post's `answers` names a message of its room), so the messages are read
/// only for the rooms that hold an ask.
/// A request of `talk.turn.ask_again` holds no message, so nothing can name one of its messages: it is open until the
/// turn it asks about is made again (a turn that `regenerates` it, written no earlier than the request) or gone on
/// with (a message of that turn after the one the request answers, the reply's last message when it was asked).
pub(crate) fn open_asks(call: &Call<'_>) -> Result<Answer, Refusal> {
    let me = call.cx.actor.id;
    let mut asks_by_room: BTreeMap<Id, Vec<(Id, Turn)>> = BTreeMap::new();
    let mut answered: BTreeSet<Id> = BTreeSet::new();
    // Each turn made again: when the last turn that `regenerates` it was written.
    let mut remade: BTreeMap<Id, Moment> = BTreeMap::new();
    let mut conv_cache: BTreeMap<Id, core_pack_api::rows::conversation::ConversationId> =
        BTreeMap::new();
    // Single place shared by every visible turn in a room (`None` once turns span >1 place).
    let mut room_place: BTreeMap<Id, Option<Place>> = BTreeMap::new();
    for (key, row) in call.view.scan(&TABLE_TURN, &[]) {
        let (Some(id), Some(kept)) = (own_id(&key), room_index::turn_kept(&row)) else {
            continue;
        };
        let conv = *conv_cache
            .entry(kept.room)
            .or_insert_with(|| conversation_of(kept.room));
        let conv_ok = (key.len() == 66 && key[..33] == conv.0.to_stored())
            || row
                .field_in_form::<core_pack_api::rows::conversation::ConversationId>("conversation")
                .ok()
                == Some(conv);
        if !conv_ok {
            continue;
        }
        room_place
            .entry(kept.room)
            .and_modify(|p| {
                if *p != Some(row.place) {
                    *p = None;
                }
            })
            .or_insert(Some(row.place));
        answered.extend(kept.answers);
        if let Some(old) = kept.regenerates
            && let Ok(at) = row.field_in_form::<Moment>("at")
        {
            let last = remade.entry(old).or_insert(at);
            *last = at.max(*last);
        }
        // A request of `talk.turn.ask_again` names the reply's last message as its `answers` and is an ask all the same.
        let is_answer = kept.answers.is_some() && kept.asks_again.is_none();
        if kept.addressed_to.contains(&me)
            && !is_answer
            && let Some((turn, _, _)) = turn_of(&row)
        {
            asks_by_room.entry(turn.room).or_default().push((id, turn));
        }
    }
    let gone_on = |conv: ConversationId, again_turn: Id, last: Id| -> bool {
        let mut last_order = None;
        let mut max_order = 0u32;
        for (mid, row) in room_index::turn_message_rows(call, conv, again_turn) {
            if room_index::message_kept(&row).is_none() {
                continue;
            }
            let Ok(order) = row.field_in_form::<u32>("order") else {
                continue;
            };
            if mid == last {
                last_order = Some(order);
            }
            max_order = max_order.max(order);
        }
        last_order.is_some_and(|order| max_order > order)
    };
    let served = |conv: ConversationId, turn: &Turn| {
        let Some(again) = turn.asks_again else {
            return false;
        };
        let made_again = remade.get(&again.turn).is_some_and(|at| *at >= turn.at);
        made_again
            || turn
                .answers
                .is_some_and(|last| gone_on(conv, again.turn, last))
    };
    let mut open: Vec<OpenAsk> = Vec::new();
    for (room, room_asks) in asks_by_room {
        let conv = conversation_of(room);
        let prefix = conversation_prefix_of(conv);
        let end = prefix_upper_bound(&prefix);
        let has_winners = !call
            .view
            .scan_range(&kinds::CHOICE_WINNER, &prefix, end.as_deref(), 1)
            .is_empty();
        let chosen = |id: Id| {
            let winner = super::choice::choice_winner_key(room, id);
            has_winners && call.view.get(&winner).is_some()
        };
        let candidates: Vec<(Id, Turn)> = room_asks
            .into_iter()
            .filter(|(id, turn)| !served(conv, turn) && !chosen(*id))
            .collect();
        if candidates.is_empty() {
            continue;
        }
        // TALK-N10: the families of a place this act does not stand at are no proof of what it is shown. A private
        // thread's answers, and a trunk's asked about from inside a thread, are read from the messages themselves.
        let asks_indexed = call
            .view
            .get(&room_index::asks_marker_key(room))
            .is_some_and(|m| {
                m.place == call.cx.place && room_place.get(&room) == Some(&Some(m.place))
            });
        if asks_indexed {
            for (id, turn) in candidates {
                let rows = room_index::turn_message_rows(call, conv, id);
                if rows.iter().any(|(mid, _)| {
                    answered.contains(mid)
                        || room_index::message_answered_by_message(call, conv, *mid)
                }) {
                    continue;
                }
                let mut held: Vec<(u32, Id, String)> = rows
                    .into_iter()
                    .filter_map(|(mid, row)| {
                        let (message, text, _) = message_of(&row)?;
                        (message.turn == id).then_some((message.order, mid, text))
                    })
                    .collect();
                held.sort_by_key(|(order, mid, _)| (*order, *mid));
                open.push(OpenAsk {
                    turn: id,
                    room: turn.room,
                    thread: turn.thread,
                    asker: turn.author,
                    at: turn.at,
                    messages: held.iter().map(|(_, mid, _)| *mid).collect(),
                    text: held.into_iter().map(|(_, _, text)| text).collect(),
                });
            }
        } else {
            let candidate_ids: BTreeSet<Id> = candidates.iter().map(|(id, _)| *id).collect();
            let mut ask_rows: BTreeMap<Id, Vec<(Id, core_pack_api::rows::store::Row)>> =
                BTreeMap::new();
            for (key, row) in call.view.scan(&TABLE_MESSAGE, &prefix) {
                let (Some(mid), Some(mk)) = (own_id(&key), room_index::message_kept(&row)) else {
                    continue;
                };
                answered.extend(mk.answers);
                let turn_id = (key.len() == 99)
                    .then(|| Id::from_stored(&key[33..66]))
                    .flatten()
                    .or_else(|| {
                        row.field_in_form::<core_pack_api::rows::conversation::TurnId>("turn")
                            .ok()
                            .map(|t| t.0)
                    });
                if let Some(tid) = turn_id
                    && candidate_ids.contains(&tid)
                {
                    ask_rows.entry(tid).or_default().push((mid, row));
                }
            }
            for (id, turn) in candidates {
                let rows = ask_rows.remove(&id).unwrap_or_default();
                if rows.iter().any(|(mid, _)| answered.contains(mid)) {
                    continue;
                }
                let mut held: Vec<(u32, Id, String)> = rows
                    .into_iter()
                    .filter_map(|(mid, row)| {
                        let (message, text, _) = message_of(&row)?;
                        (message.turn == id).then_some((message.order, mid, text))
                    })
                    .collect();
                held.sort_by_key(|(order, mid, _)| (*order, *mid));
                open.push(OpenAsk {
                    turn: id,
                    room: turn.room,
                    thread: turn.thread,
                    asker: turn.author,
                    at: turn.at,
                    messages: held.iter().map(|(_, mid, _)| *mid).collect(),
                    text: held.into_iter().map(|(_, _, text)| text).collect(),
                });
            }
        }
    }
    open.sort_by_key(|ask| (ask.at, ask.turn));
    Ok(done(&OpenAsks { asks: open }, Batch::new()))
}

/// `talk.read.last_activity` (row talk-rooms-give-last-visible-turn-time): for each room
/// asked, in the order asked and once for each id, the moment of the newest turn this act is
/// shown in it. Only turns count; it writes nothing and gives no word of a turn. A room this
/// act is shown no turn of (an empty room, one it cannot read, no such room) gives `None`,
/// never a moment.
pub(crate) fn last_activity(call: &Call<'_>, args: ReadLastActivityArgs) -> Answer {
    let mut cache: BTreeMap<Id, Option<Moment>> = BTreeMap::new();
    let rooms = args
        .rooms
        .into_iter()
        .map(|room| {
            let last_activity_at = *cache
                .entry(room)
                .or_insert_with(|| newest_shown(call, room));
            RoomLastActivity {
                room,
                last_activity_at,
            }
        })
        .collect();
    done(&LastActivities { rooms }, Batch::new())
}

/// The moment of the newest turn of `room` this act is shown: by the room's index when this
/// act is shown its marker ([`room_index::newest_turn_at`]); else, for a room written before
/// the index, the greatest moment of the turns the view gives of it. Nothing is stored for
/// it, so no room waits to be filled in.
fn newest_shown(call: &Call<'_>, room: Id) -> Option<Moment> {
    room_index::newest_turn_at(call, room).unwrap_or_else(|| {
        let turns = call.view.scan(&TABLE_TURN, &conversation_prefix(room));
        turns
            .iter()
            .filter_map(|(_, row)| {
                room_index::turn_kept(row)
                    .filter(|k| k.room == room)
                    .and_then(|_| row.field_in_form::<Moment>("at").ok())
            })
            .max()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::{Served, TalkBody};
    use crate::kept_forms::turn_body;
    use crate::turn_plan::PlannedMessage;
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::base::register::Name;
    use core_pack_api::decls::grant::Holder;
    use core_pack_api::rows::scope::{Axis, ScopeValue, level};
    use core_pack_api::rows::store::{BlobHash, ByteRange, Row, Stamp, Want};
    use core_pack_api::{BoundEnvelope, CoreCalls, PortAnswer, PortCall};
    use proptest::prelude::*;
    use std::cell::Cell;

    fn test_id(tag: &str) -> Id {
        Id::of(Purpose::new("test.talk.kept"), &[tag.as_bytes()])
    }

    fn test_place(kind: u8) -> Place {
        let world = Id::of(Purpose::new("test.talk.kept"), &[b"world"]);
        let root = Place::whole_world(world);
        match kind {
            0 => root,
            1 => Place {
                relationship: Axis::One(Id::of(Purpose::new("test.talk.kept"), &[b"room"])),
                ..root
            },
            2 => Place {
                relationship: Axis::One(Id::of(Purpose::new("test.talk.kept"), &[b"private"])),
                ..root
            },
            _ => Place {
                relationship: Axis::One(Id::of(Purpose::new("test.talk.kept"), &[b"other"])),
                ..root
            },
        }
    }

    #[derive(Clone, Default)]
    struct MapView {
        rows: BTreeMap<RowKey, Row>,
    }

    impl MapView {
        fn insert(&mut self, draft: Draft, who: Id, at: Moment) {
            let stamp = Stamp {
                who,
                when: at,
                basis: test_id("basis"),
                machine: test_id("machine"),
            };
            let (key, row) = draft.stamped(&stamp);
            self.rows.insert(key, row);
        }

        fn put_conversation(&mut self, room: Id, owner: Id, place: Place, at: Moment) {
            let body = ConversationBody {
                person: owner,
                at,
                level: level::PRIVATE,
                within: None,
                kept: Vec::new(),
            };
            let draft =
                Draft::in_form(conversation_row_key(room), TABLE_CONVERSATION, place, &body)
                    .unwrap();
            self.insert(draft, owner, at);
        }

        fn put_turn(&mut self, room: Id, turn_id: Id, turn: &Turn, place: Place) {
            let body = turn_body(turn, String::new(), level::PRIVATE).unwrap();
            let draft =
                Draft::in_form(turn_row_key(room, turn_id), TABLE_TURN, place, &body).unwrap();
            self.insert(draft, turn.author, turn.at);
        }

        fn put_participant(&mut self, room: Id, root: Id, author: Id, turn_id: Id, place: Place) {
            let draft = room_index::participant_row(room, place, root, author, turn_id).unwrap();
            self.insert(draft, author, Moment(1));
        }
    }

    impl View for MapView {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.rows.get(key).cloned()
        }

        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.rows
                .iter()
                .filter(|(k, _)| &k.table == table && k.key.starts_with(prefix))
                .map(|(k, r)| (k.key.clone(), r.clone()))
                .collect()
        }

        fn seq(&self) -> u64 {
            1
        }
    }

    struct NoCalls;

    impl CoreCalls for NoCalls {
        fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
            InnerCall::Refused(Refusal::new(
                words::NO_SUCH_ENTRY,
                format!("no core in this test answers {verb}"),
            ))
        }

        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }

        fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            PortAnswer::Refused(Refusal::new(
                words::NO_SUCH_ENTRY,
                format!("no core in this test answers {}", call.port),
            ))
        }

        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            Err(Refusal::new(
                words::NO_SUCH_ENTRY,
                "no core in this test stages bytes",
            ))
        }

        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &BlobHash,
            _: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(
                words::NO_SUCH_ENTRY,
                "no core in this test reads bytes",
            ))
        }

        fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
            unreachable!("unit test does not call Memory")
        }
    }

    fn test_context(actor: Id, place: Place, at: Moment) -> ActContext {
        ActContext {
            actor: Holder::person(actor),
            for_whom: Holder::person(actor),
            place,
            settings: BTreeMap::new(),
            at,
            act: test_id("act"),
            scope: ScopeValue::nothing(actor, at),
        }
    }

    fn test_call<'a>(
        body: &'a TalkBody,
        verb: &'a Name,
        cx: &'a ActContext,
        served: &'a Served<'a>,
        core: &'a dyn CoreCalls,
    ) -> Call<'a> {
        Call {
            body,
            verb,
            cx,
            view: served,
            core,
            views: &[],
            headers_only: false,
        }
    }

    fn make_turn(
        room: Id,
        session: Id,
        author: Id,
        at: Moment,
        thread: Option<Id>,
        end: End,
    ) -> Turn {
        Turn {
            room,
            session,
            author,
            at,
            follows: thread,
            thread,
            answers: None,
            addressed_to: Vec::new(),
            once_for: None,
            regenerates: None,
            asks_again: None,
            started_session: None,
            end,
            mark: None,
        }
    }

    fn standing_turn(id: Id, row: Turn, end: End) -> StandingTurn {
        StandingTurn {
            id,
            row,
            live: true,
            messages: Vec::new(),
            end,
            tail: None,
        }
    }

    fn make_read(turns: Vec<StandingTurn>) -> Read {
        let shown = turns
            .iter()
            .enumerate()
            .map(|(idx, turn)| (turn.id, idx))
            .collect();
        Read {
            standing: Standing {
                turns,
                ..Standing::default()
            },
            shown,
            ..Read::default()
        }
    }

    fn make_plan(turn: Id, session: Id, new_turn: Option<Turn>, end: Option<End>) -> PostPlan {
        PostPlan {
            turn,
            new_turn,
            messages: vec![PlannedMessage {
                id: test_id("msg"),
                row: Message {
                    turn,
                    order: 0,
                    parent: None,
                    answers: None,
                    quote: None,
                    end,
                },
                text: String::new(),
            }],
            session,
            session_opens: false,
            conversation_opens: false,
            head: None,
            head_moved: false,
            main_child: None,
            thread_gained: None,
            expects_no_answer: Vec::new(),
            expects_rows: Vec::new(),
            tail: None,
            word: receipts::POSTED,
        }
    }

    fn participant_drafts(batch: &Batch, room: Id) -> Vec<&Draft> {
        let prefix = [conversation_row_key(room).key.as_slice(), b"/index/p/"].concat();
        batch
            .wants
            .iter()
            .filter_map(|want| match want {
                Want::Put(draft)
                    if draft.key.table == kinds::ROOM_INDEX
                        && draft.key.key.starts_with(&prefix) =>
                {
                    Some(draft)
                }
                _ => None,
            })
            .collect()
    }

    fn participants_marker_drafts(batch: &Batch, room: Id) -> Vec<&Draft> {
        let marker = room_index::participants_marker_key(room);
        batch
            .wants
            .iter()
            .filter_map(|want| match want {
                Want::Put(draft) if draft.key == marker => Some(draft),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn thread_participants_and_index_post_markers_skip_indexing_for_non_public_place_continuation()
    {
        let room = test_id("room");
        let session = test_id("session");
        let owner = test_id("owner");
        let agent_b = test_id("agent-b");
        let root = test_id("root");
        let priv_turn = test_id("priv-turn");
        let room_place = test_place(1);
        let private_place = test_place(2);

        let root_row = make_turn(room, session, owner, Moment(10), None, End::Complete);
        let priv_row = make_turn(
            room,
            session,
            agent_b,
            Moment(20),
            Some(root),
            End::Incomplete,
        );

        let mut view = MapView::default();
        view.put_conversation(room, owner, room_place, Moment(10));
        view.put_turn(room, root, &root_row, room_place);
        view.put_turn(room, priv_turn, &priv_row, private_place);

        let read = make_read(vec![
            standing_turn(root, root_row, End::Complete),
            standing_turn(priv_turn, priv_row, End::Incomplete),
        ]);
        let plan = make_plan(priv_turn, session, None, Some(End::Complete));

        assert_eq!(plan_thread_root(&read, &plan), Some(root));

        let body = TalkBody::new();
        let verb = verbs::TURN_POST;
        let cx = test_context(agent_b, private_place, Moment(30));
        let core = NoCalls;
        let served = Served {
            view: &view,
            strictest: Cell::new(None),
            track_strictest: true,
        };
        let call = test_call(&body, &verb, &cx, &served, &core);

        assert!(!is_public_thread_at_place(
            &call,
            room,
            room_place,
            root,
            true,
            Some(room_place),
        ));

        for conversation_place in [Some(room_place), Some(private_place), None] {
            assert!(!is_public_thread_at_place(
                &call,
                room,
                private_place,
                root,
                false,
                conversation_place,
            ));
            let (tp_batch, participants) = thread_participants(
                &call,
                &read,
                &plan,
                private_place,
                true,
                false,
                conversation_place,
                Batch::new(),
            )
            .unwrap();
            assert!(participants.is_empty());
            assert!(participant_drafts(&tp_batch, room).is_empty());
            assert!(participants_marker_drafts(&tp_batch, room).is_empty());

            let idx_batch = index_post_markers(
                &call,
                &read,
                room,
                private_place,
                &plan,
                true,
                false,
                conversation_place,
                false,
                Batch::new(),
            )
            .unwrap();
            assert!(participant_drafts(&idx_batch, room).is_empty());
            assert!(participants_marker_drafts(&idx_batch, room).is_empty());
        }

        // Anchor turn absent from View must also prevent indexing even if conversation_place == Some(place).
        let mut view_without_root = view.clone();
        view_without_root.rows.remove(&turn_row_key(room, root));
        let served_without_root = Served {
            view: &view_without_root,
            strictest: Cell::new(None),
            track_strictest: true,
        };
        let call_without_root = test_call(&body, &verb, &cx, &served_without_root, &core);
        assert!(!is_public_thread_at_place(
            &call_without_root,
            room,
            private_place,
            root,
            false,
            Some(private_place),
        ));
        let (tp_batch, participants) = thread_participants(
            &call_without_root,
            &read,
            &plan,
            private_place,
            true,
            false,
            Some(private_place),
            Batch::new(),
        )
        .unwrap();
        assert!(participants.is_empty());
        assert!(participant_drafts(&tp_batch, room).is_empty());
        assert!(participants_marker_drafts(&tp_batch, room).is_empty());

        let idx_batch = index_post_markers(
            &call_without_root,
            &read,
            room,
            private_place,
            &plan,
            true,
            false,
            Some(private_place),
            false,
            Batch::new(),
        )
        .unwrap();
        assert!(participant_drafts(&idx_batch, room).is_empty());
        assert!(participants_marker_drafts(&idx_batch, room).is_empty());

        // An unseen continuation target is not in read.shown: plan_thread_root returns None
        // and thread_participants exits cleanly without panicking or writing index rows.
        let mut unseen_read = read;
        unseen_read.shown.remove(&priv_turn);
        unseen_read.standing.unseen.insert(priv_turn);
        assert_eq!(plan_thread_root(&unseen_read, &plan), None);
        let (unseen_batch, unseen_participants) = thread_participants(
            &call,
            &unseen_read,
            &plan,
            room_place,
            true,
            false,
            Some(room_place),
            Batch::new(),
        )
        .unwrap();
        assert!(unseen_participants.is_empty());
        assert!(participant_drafts(&unseen_batch, room).is_empty());
    }

    #[test]
    fn thread_participants_and_index_post_markers_skip_indexing_for_non_public_place_new_turn() {
        let room = test_id("room");
        let session = test_id("session");
        let owner = test_id("owner");
        let agent_a = test_id("agent-a");
        let agent_b = test_id("agent-b");
        let agent_c = test_id("agent-c");
        let root = test_id("root");
        let prior_public = test_id("prior-public");
        let prior_private = test_id("prior-private");
        let new_turn_id = test_id("new-priv-turn");
        let room_place = test_place(1);
        let private_place = test_place(2);

        let root_row = make_turn(room, session, owner, Moment(10), None, End::Complete);
        let prior_public_row = make_turn(
            room,
            session,
            agent_a,
            Moment(20),
            Some(root),
            End::Complete,
        );
        let prior_private_row = make_turn(
            room,
            session,
            agent_c,
            Moment(30),
            Some(root),
            End::Complete,
        );
        let new_turn = make_turn(
            room,
            session,
            agent_b,
            Moment(40),
            Some(root),
            End::Complete,
        );

        let mut view = MapView::default();
        view.put_conversation(room, owner, room_place, Moment(10));
        view.put_turn(room, root, &root_row, room_place);
        view.put_turn(room, prior_public, &prior_public_row, room_place);
        view.put_turn(room, prior_private, &prior_private_row, private_place);

        let read = make_read(vec![
            standing_turn(root, root_row, End::Complete),
            standing_turn(prior_public, prior_public_row, End::Complete),
            standing_turn(prior_private, prior_private_row, End::Complete),
        ]);
        let plan = make_plan(new_turn_id, session, Some(new_turn), Some(End::Complete));

        assert_eq!(plan_thread_root(&read, &plan), Some(root));

        let body = TalkBody::new();
        let verb = verbs::TURN_POST;
        let cx = test_context(agent_b, private_place, Moment(40));
        let core = NoCalls;
        let served = Served {
            view: &view,
            strictest: Cell::new(None),
            track_strictest: true,
        };
        let call = test_call(&body, &verb, &cx, &served, &core);

        for conversation_place in [Some(room_place), Some(private_place), None] {
            assert!(!is_public_thread_at_place(
                &call,
                room,
                private_place,
                root,
                false,
                conversation_place,
            ));
            let (tp_batch, participants) = thread_participants(
                &call,
                &read,
                &plan,
                private_place,
                true,
                false,
                conversation_place,
                Batch::new(),
            )
            .unwrap();
            assert!(participant_drafts(&tp_batch, room).is_empty());
            assert!(participants_marker_drafts(&tp_batch, room).is_empty());
            assert_eq!(
                participants.into_iter().collect::<BTreeSet<_>>(),
                BTreeSet::from([owner, agent_c]),
            );

            let idx_batch = index_post_markers(
                &call,
                &read,
                room,
                private_place,
                &plan,
                true,
                false,
                conversation_place,
                false,
                Batch::new(),
            )
            .unwrap();
            assert!(participant_drafts(&idx_batch, room).is_empty());
            assert!(participants_marker_drafts(&idx_batch, room).is_empty());
        }
    }

    #[test]
    fn thread_participants_and_index_post_markers_index_public_thread_at_room_place() {
        let room = test_id("room");
        let session = test_id("session");
        let owner = test_id("owner");
        let agent_a = test_id("agent-a");
        let agent_b = test_id("agent-b");
        let agent_c = test_id("agent-c");
        let root = test_id("root");
        let prior_public = test_id("prior-public");
        let prior_private = test_id("prior-private");
        let pub_new = test_id("pub-new");
        let pub_cont = test_id("pub-cont");
        let room_place = test_place(1);
        let private_place = test_place(2);

        let root_row = make_turn(room, session, owner, Moment(10), None, End::Complete);
        let prior_public_row = make_turn(
            room,
            session,
            agent_a,
            Moment(20),
            Some(root),
            End::Complete,
        );
        let prior_private_row = make_turn(
            room,
            session,
            agent_c,
            Moment(25),
            Some(root),
            End::Complete,
        );
        let pub_cont_row = make_turn(
            room,
            session,
            agent_b,
            Moment(30),
            Some(root),
            End::Incomplete,
        );
        let pub_new_row = make_turn(
            room,
            session,
            agent_b,
            Moment(40),
            Some(root),
            End::Complete,
        );

        let mut view = MapView::default();
        view.put_conversation(room, owner, room_place, Moment(10));
        view.put_turn(room, root, &root_row, room_place);
        view.put_turn(room, prior_public, &prior_public_row, room_place);
        view.put_turn(room, prior_private, &prior_private_row, private_place);
        view.put_turn(room, pub_cont, &pub_cont_row, room_place);
        // A foreign-place PARTICIPANT row for agent_b must not suppress indexing at room_place.
        view.put_participant(room, root, agent_b, prior_private, private_place);

        let read = make_read(vec![
            standing_turn(root, root_row, End::Complete),
            standing_turn(prior_public, prior_public_row, End::Complete),
            standing_turn(prior_private, prior_private_row, End::Complete),
            standing_turn(pub_cont, pub_cont_row, End::Incomplete),
        ]);

        let body = TalkBody::new();
        let verb = verbs::TURN_POST;
        let cx = test_context(agent_b, room_place, Moment(40));
        let core = NoCalls;
        let served = Served {
            view: &view,
            strictest: Cell::new(None),
            track_strictest: true,
        };
        let call = test_call(&body, &verb, &cx, &served, &core);

        assert!(is_public_thread_at_place(
            &call,
            room,
            room_place,
            root,
            false,
            Some(room_place),
        ));

        // Positive control 1: new public thread turn at room_place.
        let new_plan = make_plan(pub_new, session, Some(pub_new_row), Some(End::Complete));
        assert_eq!(plan_thread_root(&read, &new_plan), Some(root));
        let (tp_batch, participants) = thread_participants(
            &call,
            &read,
            &new_plan,
            room_place,
            true,
            false,
            Some(room_place),
            Batch::new(),
        )
        .unwrap();
        assert_eq!(
            participants.into_iter().collect::<BTreeSet<_>>(),
            BTreeSet::from([owner, agent_a]),
        );
        let tp_rows = participant_drafts(&tp_batch, room);
        assert_eq!(tp_rows.len(), 1);
        assert_eq!(
            tp_rows[0].key,
            room_index::participant_key(room, root, agent_b)
        );
        assert_eq!(tp_rows[0].place, room_place);

        let idx_new_batch = index_post_markers(
            &call,
            &read,
            room,
            room_place,
            &new_plan,
            true,
            false,
            Some(room_place),
            false,
            Batch::new(),
        )
        .unwrap();
        let markers_new = participants_marker_drafts(&idx_new_batch, room);
        assert_eq!(markers_new.len(), 1);
        assert_eq!(markers_new[0].place, room_place);

        // Positive control 2: public continuation (plan.new_turn = None) at room_place.
        let cont_plan = make_plan(pub_cont, session, None, Some(End::Complete));
        assert_eq!(plan_thread_root(&read, &cont_plan), Some(root));
        let (tp_cont_batch, cont_participants) = thread_participants(
            &call,
            &read,
            &cont_plan,
            room_place,
            true,
            false,
            Some(room_place),
            Batch::new(),
        )
        .unwrap();
        assert!(cont_participants.is_empty());
        let cont_rows = participant_drafts(&tp_cont_batch, room);
        assert_eq!(cont_rows.len(), 1);
        assert_eq!(
            cont_rows[0].key,
            room_index::participant_key(room, root, agent_b)
        );
        assert_eq!(cont_rows[0].place, room_place);

        let idx_cont_batch = index_post_markers(
            &call,
            &read,
            room,
            room_place,
            &cont_plan,
            true,
            false,
            Some(room_place),
            false,
            Batch::new(),
        )
        .unwrap();
        let markers_cont = participants_marker_drafts(&idx_cont_batch, room);
        assert_eq!(markers_cont.len(), 1);
        assert_eq!(markers_cont[0].place, room_place);

        // Same-place PARTICIPANT row already present in View suppresses duplicate emission.
        let mut view_indexed = view;
        view_indexed.put_participant(room, root, agent_b, pub_cont, room_place);
        let served_indexed = Served {
            view: &view_indexed,
            strictest: Cell::new(None),
            track_strictest: true,
        };
        let call_indexed = test_call(&body, &verb, &cx, &served_indexed, &core);
        let (tp_dup_batch, _) = thread_participants(
            &call_indexed,
            &read,
            &cont_plan,
            room_place,
            true,
            false,
            Some(room_place),
            Batch::new(),
        )
        .unwrap();
        assert!(participant_drafts(&tp_dup_batch, room).is_empty());
    }

    proptest! {
        #[test]
        fn public_thread_places_requires_not_private_and_matching_conversation_and_anchor(
            private_thread in any::<bool>(),
            conv_place in prop::option::of(0u8..4),
            anchor_place in prop::option::of(0u8..4),
            post_place in 0u8..4,
        ) {
            let conv = conv_place.map(test_place);
            let anchor = anchor_place.map(test_place);
            let place = test_place(post_place);
            let expected = !private_thread && conv == Some(place) && anchor == Some(place);
            prop_assert_eq!(
                is_public_thread_places(private_thread, conv, anchor, place),
                expected
            );
        }
    }
}
