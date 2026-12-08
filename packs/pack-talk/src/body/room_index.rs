//! A room's turns by time, written at post (row hole-room-read-flat), so a read of a room costs what it returns, not
//! the room's length. Under the conversation's kept key, `/index`: the marker (the index is complete: every turn of
//! the room has its rows), and four families of rows that hold ids and moments, no word of content:
//! `/a/` the turns oldest first (the moment, then the id), `/d/` the same turns newest first (both inverted, so a
//! forward range reads from the newest), `/s/` each turn under its session, `/m/` each message, naming its turn.
//! Each row stands at its own turn's (or message's) place, so it is shown where that row is; a read confirms every
//! turn it takes from the index by a point read of the turn itself, so a row of the index never widens a read.
//! A room written before the index has no marker: it is read whole, as before, and its index is completed by adding
//! rows only, once, in its next post ([`complete`]).
//!
//! BY PLACE (row thread-read-flat): the same turns again under `talk.room.by_place`, `/by_place`, in one family for
//! each place a turn was written at (the room's, a private thread's), each row at its turn's place, and `/q/` one row
//! naming each such place. A read walks only the families of the places that hold its act's place, merged by time,
//! so at a private thread's place it reads the thread's turns and never steps over the trunk's. A room indexed
//! before it (its marker absent) is read by the room's one family as before, and completed in the same way at its
//! next post ([`complete_by_place`]).

use super::{Read, ReadAsk, Sight, StandingTurn, page_refused, seen_by};
use crate::body::{Call, done};
use crate::forms::{End, Message, RoomAfter, RoomFrom, RoomOrder, RoomPage, Turn, TurnHeader, TurnRead};
use crate::kept_forms::{conversation_row_key, message_of, message_row_key, turn_of, turn_row_key};
use crate::kinds;
use crate::turn_plan::WrittenOn;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::conversation::TABLE_MESSAGE;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::Answer;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

const OLDEST: u8 = b'a';
const NEWEST: u8 = b'd';
const SESSION: u8 = b's';
const MESSAGE: u8 = b'm';

fn base(room: Id) -> Vec<u8> {
    [conversation_row_key(room).key.as_slice(), b"/index"].concat()
}

/// The marker of a complete index: written once, by a new room's first post or by the post that completes it.
pub(super) fn marker_key(room: Id) -> RowKey {
    RowKey::new(kinds::ROOM_INDEX, base(room))
}

fn family(room: Id, family: u8) -> Vec<u8> {
    [base(room).as_slice(), b"/", &[family], b"/"].concat()
}

/// A turn's place in a family's order: its moment and id (both inverted newest first).
fn time_suffix(f: u8, at: Moment, turn: Id) -> Vec<u8> {
    let (at, id) = match f {
        NEWEST => (!at.0, turn.to_stored().map(|b| !b)),
        _ => (at.0, turn.to_stored()),
    };
    [at.to_be_bytes().as_slice(), &id].concat()
}

fn by_time(room: Id, f: u8, at: Moment, turn: Id) -> Vec<u8> {
    [family(room, f).as_slice(), &time_suffix(f, at, turn)].concat()
}

const PURPOSE_PLACE: core_pack_api::base::fingerprint::Purpose = core_pack_api::base::fingerprint::Purpose::new("talk.room.by_place");

fn by_place_base(room: Id) -> Vec<u8> {
    [conversation_row_key(room).key.as_slice(), b"/by_place"].concat()
}

/// The marker of a complete index by place: written once, by a new room's first post or by the post that completes it.
pub(super) fn place_marker_key(room: Id) -> RowKey {
    RowKey::new(kinds::ROOM_BY_PLACE, by_place_base(room))
}

/// A place's fingerprint, as its families are keyed.
fn place_print(place: &Place) -> Result<[u8; 33], Refusal> {
    let bytes = postcard::to_allocvec(place).map_err(|e| super::form_refused("the room's index by place", e))?;
    Ok(Id::of(PURPOSE_PLACE, &[bytes.as_slice()]).to_stored())
}

fn places_prefix(room: Id) -> Vec<u8> {
    [by_place_base(room).as_slice(), b"/q/"].concat()
}

/// The row that names a place whose turns have a family: it stands at that place.
pub(super) fn place_key(room: Id, place: &Place) -> Result<RowKey, Refusal> {
    Ok(RowKey::new(kinds::ROOM_BY_PLACE, [places_prefix(room).as_slice(), &place_print(place)?].concat()))
}

pub(super) fn place_row(room: Id, place: Place) -> Result<Draft, Refusal> {
    let body = postcard::to_allocvec(&place).map_err(|e| super::form_refused("the room's index by place", e))?;
    Ok(Draft::new(place_key(room, &place)?, kinds::ROOM_BY_PLACE, place, body))
}

/// The base of a place's families: `<base>/p/<place>/`, each family under it as `<f>/`.
fn place_families(room: Id, print: &[u8]) -> Vec<u8> {
    [by_place_base(room).as_slice(), b"/p/", print, b"/"].concat()
}

/// The two rows of one turn in its place's families (oldest and newest first), at the turn's place.
pub(super) fn place_turn_rows(room: Id, place: Place, at: Moment, turn: Id) -> Result<Vec<Draft>, Refusal> {
    let base = place_families(room, &place_print(&place)?);
    let body = postcard::to_allocvec(&turn).map_err(|e| super::form_refused("the room's index by place", e))?;
    Ok([OLDEST, NEWEST].into_iter().map(|f| Draft::new(RowKey::new(kinds::ROOM_BY_PLACE, [base.as_slice(), &[f], b"/", &time_suffix(f, at, turn)].concat()), kinds::ROOM_BY_PLACE, place, body.clone())).collect())
}

/// The index by place of a room this act is shown no marker of, completed in the batch of a post by ADDING rows only:
/// each turn this act read in its place's families, the row naming each place (and the post's own), each at its own
/// row's place, and the marker at the post's place. A new room's first post writes the marker and its place's row.
pub(super) fn complete_by_place(call: &Call<'_>, read: &Read, room: Id, place: Place, mut batch: Batch) -> Result<Batch, Refusal> {
    let mut standing: BTreeSet<Vec<u8>> = call.view.scan(&kinds::ROOM_BY_PLACE, &by_place_base(room)).into_iter().map(|(key, _)| key).collect();
    let mut add = |batch: Batch, draft: Draft| if standing.insert(draft.key.key.clone()) { batch.put(draft) } else { batch };
    batch = add(batch, place_row(room, place)?);
    for turn in read.standing.turns.iter().filter(|t| !read.standing.unseen.contains(&t.id)) {
        let Some(row) = call.view.get(&turn_row_key(room, turn.id)) else { continue };
        batch = add(batch, place_row(room, row.place)?);
        for draft in place_turn_rows(room, row.place, turn.row.at, turn.id)? {
            batch = add(batch, draft);
        }
    }
    Ok(batch.expect(place_marker_key(room), core_pack_api::rows::store::Expected::Absent).put(Draft::new(place_marker_key(room), kinds::ROOM_BY_PLACE, place, Vec::from(*b"indexed by place"))))
}

/// The families a read walks: the room's one (an index written before the index by place), or one for each place
/// that holds the act's place.
struct Families {
    kind: core_pack_api::base::register::Name,
    bases: Vec<Vec<u8>>,
}

impl Families {
    fn of(call: &Call<'_>, room: Id) -> Families {
        if call.view.get(&place_marker_key(room)).is_none() {
            return Families { kind: kinds::ROOM_INDEX, bases: vec![[base(room).as_slice(), b"/"].concat()] };
        }
        let bases = call.view.scan(&kinds::ROOM_BY_PLACE, &places_prefix(room)).into_iter()
            .filter_map(|(key, row)| {
                let print = key.get(places_prefix(room).len()..)?.to_vec();
                let at: Place = postcard::from_bytes(&row.body).ok()?;
                call.cx.place.is_inside(&at).then(|| place_families(room, &print))
            })
            .collect();
        Families { kind: kinds::ROOM_BY_PLACE, bases }
    }
}

/// One family's rows from a cursor, read in windows that double.
struct Run {
    prefix: Vec<u8>,
    cursor: Vec<u8>,
    end: Vec<u8>,
    window: usize,
    held: std::collections::VecDeque<(Vec<u8>, Id)>,
    ended: bool,
}

/// The rows of every family a read walks, merged in the families' order (each row's moment, then its turn).
struct Merged<'a, 'c> {
    call: &'a Call<'c>,
    kind: core_pack_api::base::register::Name,
    runs: Vec<Run>,
}

impl<'a, 'c> Merged<'a, 'c> {
    /// From the start of family `f`, or after the row of `after` (its suffix), the first window `window` rows wide.
    fn new(call: &'a Call<'c>, families: &Families, f: u8, after: Option<&[u8]>, window: usize) -> Merged<'a, 'c> {
        let runs = families.bases.iter().map(|base| {
            let prefix = [base.as_slice(), &[f], b"/"].concat();
            let cursor = after.map_or_else(|| prefix.clone(), |suffix| [prefix.as_slice(), suffix, &[0]].concat());
            Run { end: [base.as_slice(), &[f], b"0"].concat(), prefix, cursor, window: window.max(1), held: Default::default(), ended: false }
        }).collect();
        Merged { call, kind: families.kind.clone(), runs }
    }

    fn fill(&mut self, at: usize) {
        let run = &mut self.runs[at];
        while run.held.is_empty() && !run.ended {
            let rows = self.call.view.scan_range(&self.kind, &run.cursor, Some(&run.end), run.window);
            run.ended = rows.len() < run.window;
            for (key, row) in rows {
                run.cursor = [key.as_slice(), &[0]].concat();
                let (Some(suffix), Ok(id)) = (key.get(run.prefix.len()..), postcard::from_bytes::<Id>(&row.body)) else { continue };
                run.held.push_back((suffix.to_vec(), id));
            }
            run.window = run.window.saturating_mul(2);
        }
    }

    /// The next row in order: its suffix (moment, then turn) and the turn it names.
    fn next(&mut self) -> Option<(Vec<u8>, Id)> {
        for at in 0..self.runs.len() {
            self.fill(at);
        }
        let at = (0..self.runs.len()).filter(|at| !self.runs[*at].held.is_empty()).min_by(|a, b| self.runs[*a].held[0].0.cmp(&self.runs[*b].held[0].0))?;
        self.runs[at].held.pop_front()
    }
}

fn naming(key: Vec<u8>, place: Place, turn: Id) -> Result<Draft, Refusal> {
    let body = postcard::to_allocvec(&turn).map_err(|e| super::form_refused("the room's index", e))?;
    Ok(Draft::new(RowKey::new(kinds::ROOM_INDEX, key), kinds::ROOM_INDEX, place, body))
}

/// The three rows of one turn: oldest first, newest first and under its session, at the turn's place.
pub(super) fn turn_rows(room: Id, place: Place, at: Moment, turn: Id, session: Id) -> Result<Vec<Draft>, Refusal> {
    let in_session = [family(room, SESSION).as_slice(), &session.to_stored(), &turn.to_stored()].concat();
    [by_time(room, OLDEST, at, turn), by_time(room, NEWEST, at, turn), in_session].into_iter().map(|key| naming(key, place, turn)).collect()
}

/// The row of one message, naming its turn, at the message's place.
pub(super) fn message_row(room: Id, place: Place, message: Id, turn: Id) -> Result<Draft, Refusal> {
    naming([family(room, MESSAGE).as_slice(), &message.to_stored()].concat(), place, turn)
}

/// The index of a room this act is shown no marker of, completed in the batch of a post by ADDING rows only: the
/// rows of each turn and message this act read that it is not shown already, each at its own row's place, and the
/// marker at the post's place. A new room's first post writes the marker alone. No row is rewritten or deleted.
pub(super) fn complete(call: &Call<'_>, read: &Read, room: Id, place: Place, mut batch: Batch) -> Result<Batch, Refusal> {
    let standing: BTreeSet<Vec<u8>> = call.view.scan(&kinds::ROOM_INDEX, &base(room)).into_iter().map(|(key, _)| key).collect();
    let add = |batch: Batch, draft: Draft| if standing.contains(&draft.key.key) { batch } else { batch.put(draft) };
    for turn in read.standing.turns.iter().filter(|t| !read.standing.unseen.contains(&t.id)) {
        let Some(row) = call.view.get(&turn_row_key(room, turn.id)) else { continue };
        for draft in turn_rows(room, row.place, turn.row.at, turn.id, turn.row.session)? {
            batch = add(batch, draft);
        }
    }
    for (id, (message, _)) in &read.messages {
        let Some(row) = call.view.get(&message_row_key(room, message.turn, *id)) else { continue };
        batch = add(batch, message_row(room, row.place, *id, message.turn)?);
    }
    Ok(batch.expect(marker_key(room), core_pack_api::rows::store::Expected::Absent).put(Draft::new(marker_key(room), kinds::ROOM_INDEX, place, Vec::from(*b"indexed"))))
}

/// What a read by the index is shown, by point reads, each read once.
struct Points<'a, 'c> {
    call: &'a Call<'c>,
    room: Id,
    families: Families,
    turns: RefCell<BTreeMap<Id, Option<(Turn, WrittenOn)>>>,
    messages: RefCell<BTreeMap<Id, bool>>,
    sessions: RefCell<BTreeMap<Id, bool>>,
}

impl Points<'_, '_> {
    /// A kept row (a turn, a message) by its key, served as the core's scan of the kept kinds serves it: only when its
    /// place holds the act's place (need G50), so a point read never gives what the room's whole read would not.
    fn kept(&self, key: &RowKey) -> Option<core_pack_api::rows::store::Row> {
        self.call.view.get(key).filter(|row| self.call.cx.place.is_inside(&row.place))
    }

    fn turn(&self, id: Id) -> Option<Turn> {
        self.turn_written(id).map(|(turn, _)| turn)
    }

    /// A turn and where its row was written (its stamp), by one point read, each read once.
    fn turn_written(&self, id: Id) -> Option<(Turn, WrittenOn)> {
        if let Some(held) = self.turns.borrow().get(&id) {
            return held.clone();
        }
        let turn = self.kept(&turn_row_key(self.room, id)).and_then(|row| turn_of(&row).map(|(turn, ..)| (turn, WrittenOn { machine: row.stamp.machine, when: row.stamp.when })));
        self.turns.borrow_mut().insert(id, turn.clone());
        turn
    }

    /// This machine's head as the whole room's read finds it (`turn_plan::head_on_this_machine`, row talk-head-on-b),
    /// from the turns of the newest-first family it needs alone: with no head row, the newest shown turn that moves a
    /// head (the family walked until one does); with one, the shown turns from the newest back to the head's moment
    /// (a turn that carries the head on follows it, so it is no older). An unreadable head row is read as none.
    fn head(&self) -> Option<Id> {
        let row = self.call.view.get(&crate::turn_plan::head_key(self.room));
        let named = row.as_ref().and_then(|row| postcard::from_bytes::<Id>(&row.body).ok());
        if row.is_some() && named.is_none() {
            return None;
        }
        let set = row.as_ref().zip(named).map(|(row, head)| (head, WrittenOn { machine: row.stamp.machine, when: row.stamp.when }));
        let moves = |turn: &Turn| turn.thread.is_none() && turn.asks_again.is_none() && turn.regenerates.is_none();
        // With a head row whose turn this act is not shown, no shown turn is taken: the head is named as the row has it.
        let floor = match set {
            Some((head, _)) => self.turn(head).map(|turn| turn.at),
            None => Some(Moment(0)),
        };
        let (mut turns, mut written) = (Vec::new(), BTreeMap::new());
        if let Some(floor) = floor {
            let mut rows = Merged::new(self.call, &self.families, NEWEST, None, 2);
            while let Some((suffix, id)) = rows.next() {
                let at = suffix.get(..8).and_then(|b| <[u8; 8]>::try_from(b).ok()).map(|b| Moment(!u64::from_be_bytes(b)));
                if at.is_some_and(|at| at < floor) {
                    break;
                }
                let Some((turn, on)) = self.turn_written(id) else { continue };
                let first_mover = set.is_none() && moves(&turn);
                written.insert(id, on);
                turns.push(StandingTurn { id, end: turn.end, row: turn, live: true, messages: Vec::new(), tail: None });
                if first_mover {
                    break;
                }
            }
        }
        crate::turn_plan::head_on_this_machine(&turns, set, &written)
    }

    /// The turns of a family from `from`, in its order, each confirmed by a point read: at most `want` of them.
    /// The range is read in windows of `want` rows and then twice the last, so a page costs about its own rows.
    /// The families are those of the places that hold the act's place ([`Families`]), merged by time.
    fn walk(&self, f: u8, after: Option<Vec<u8>>, want: usize) -> Vec<(Id, Turn)> {
        let mut out = Vec::new();
        let mut rows = Merged::new(self.call, &self.families, f, after.as_deref(), want);
        while out.len() < want {
            let Some((_, id)) = rows.next() else { break };
            if let Some(turn) = self.turn(id) {
                out.push((id, turn));
            }
        }
        out
    }

    /// A turn as the whole room's read holds it: its messages in order and its newest end.
    fn standing(&self, id: Id, turn: Turn, texts: &mut BTreeMap<Id, (Message, String)>) -> StandingTurn {
        let prefix = turn_row_key(self.room, id).key;
        let mut held: Vec<(u32, Id, End)> = Vec::new();
        for (key, row) in self.call.view.scan(&TABLE_MESSAGE, &prefix) {
            let (Some(message), Some((body, text, _))) = (crate::kept_forms::own_id(&key), message_of(&row)) else { continue };
            if body.turn != id {
                continue;
            }
            held.push((body.order, message, body.end.unwrap_or(End::Incomplete)));
            self.messages.borrow_mut().insert(message, true);
            texts.insert(message, (body, text));
        }
        held.sort_by_key(|(order, id, _)| (*order, *id));
        let end = held.last().map_or(turn.end, |(_, _, end)| *end);
        StandingTurn { id, row: turn, live: true, messages: held.into_iter().map(|(_, id, _)| id).collect(), end, tail: None }
    }
}

impl Sight for Points<'_, '_> {
    fn turn_shown(&self, id: &Id) -> bool {
        self.turn(*id).is_some()
    }
    fn message_shown(&self, id: &Id) -> bool {
        if let Some(held) = self.messages.borrow().get(id) {
            return *held;
        }
        let key = RowKey::new(kinds::ROOM_INDEX, [family(self.room, MESSAGE).as_slice(), &id.to_stored()].concat());
        let shown = self.call.view.get(&key).and_then(|row| postcard::from_bytes::<Id>(&row.body).ok()).and_then(|turn| self.kept(&message_row_key(self.room, turn, *id))).is_some_and(|row| message_of(&row).is_some());
        self.messages.borrow_mut().insert(*id, shown);
        shown
    }
    fn session_shown(&self, id: &Id) -> bool {
        if let Some(held) = self.sessions.borrow().get(id) {
            return *held;
        }
        let from = [family(self.room, SESSION).as_slice(), &id.to_stored()].concat();
        let mut end = from.clone();
        end.push(0xff);
        let (mut cursor, mut window, mut shown) = (from, 1usize, false);
        while !shown {
            let rows = self.call.view.scan_range(&kinds::ROOM_INDEX, &cursor, Some(&end), window);
            let ended = rows.len() < window;
            for (key, row) in &rows {
                cursor = [key.as_slice(), &[0]].concat();
                shown = shown || postcard::from_bytes::<Id>(&row.body).ok().is_some_and(|turn| self.turn(turn).is_some_and(|t| t.session == *id));
            }
            if ended {
                break;
            }
            window = window.saturating_mul(2);
        }
        self.sessions.borrow_mut().insert(*id, shown);
        shown
    }
}

/// A read of a room or of one turn by the index, when this act is shown the room's marker; `None`: the room is read
/// whole, as before (a room written before the index, or another read).
pub(super) fn read(call: &Call<'_>, ask: &ReadAsk, rows: usize) -> Option<Result<Answer, Refusal>> {
    let room = match ask {
        ReadAsk::Room(args) => args.room,
        ReadAsk::Turn(args) => args.room,
        _ => return None,
    };
    call.view.get(&marker_key(room))?;
    let points = Points { call, room, families: Families::of(call, room), turns: RefCell::default(), messages: RefCell::default(), sessions: RefCell::default() };
    let mut texts = BTreeMap::new();
    let answer = match ask {
        ReadAsk::Turn(args) => {
            let turn = points.turn(args.turn).map(|turn| points.standing(args.turn, turn, &mut texts));
            done(&TurnRead { turn: turn.map(|t| seen_by(&points, &texts, &t)) }, Batch::new())
        }
        ReadAsk::Room(args) => {
            let f = match args.order.unwrap_or_default() {
                RoomOrder::OldestFirst => OLDEST,
                RoomOrder::NewestFirst => NEWEST,
            };
            let after = args.after.map(RoomFrom::turn);
            let from = match after {
                None => None,
                Some(id) => match points.turn(id) {
                    Some(turn) => Some(time_suffix(f, turn.at, id)),
                    None => return Some(Err(page_refused(crate::room_pages::PageRefused::CursorNotInList))),
                },
            };
            let rows = rows.max(1);
            let mut found = points.walk(f, from, rows.saturating_add(1));
            let more = found.len() > rows;
            found.truncate(rows);
            let at_of = |id: Id| points.turn(id).map(|t| RoomAfter { at: t.at, turn: id });
            let next_after = found.last().filter(|_| more).and_then(|(id, _)| at_of(*id));
            let read_on = found.last().map(|(id, _)| *id).or(after).and_then(at_of);
            let page: Vec<StandingTurn> = found.into_iter().map(|(id, turn)| points.standing(id, turn, &mut texts)).collect();
            let turns: Vec<_> = page.iter().map(|t| seen_by(&points, &texts, t)).collect();
            let head = points.head().filter(|head| points.turn_shown(head));
            let (turns, turn_headers) = match args.limit {
                Some(limit) => (Vec::new(), turns.iter().map(|t| TurnHeader::of(t, limit)).collect()),
                None => (turns, Vec::new()),
            };
            done(&RoomPage { turns, next_after, head, read_on, turn_headers }, Batch::new())
        }
        _ => return None,
    };
    Some(Ok(answer))
}

/// What a post reads of the room by the index (row m3-talk-turn-plan-flat-in-old-vault), when this act is shown both
/// markers and the post is a plain one (no thread, quote, answer, once-for, retry, ask again or stream) whose head,
/// this machine's head, is none or a turn this act is shown: by point reads, this machine's head as the whole read
/// finds it, the newest turn shown (the open session), the turn the input names as its head and the turn it goes
/// on with, each with its messages and tail, and the close of each one's session. So the post costs what it names,
/// not the room's length. The plan answers over these as over the whole room: every other turn it would read is
/// asked of by none of its checks for such a post, and the chain above them is cut (`Standing::chain_cut`).
/// `None`: the room is read whole, as before.
pub(super) fn read_for_post(call: &Call<'_>, ask: &crate::turn_plan::PostAsk) -> Option<Read> {
    let placing = &ask.placing;
    let plain = ask.from_stream.is_none() && ask.asks_again.is_none() && placing.thread.is_none() && placing.answers.is_none() && placing.once_for.is_none() && placing.regenerates.is_none() && ask.parts.iter().all(|part| part.quote.is_none());
    let room = placing.room;
    if !plain || !crate::room_index_written() || call.view.get(&marker_key(room)).is_none() || call.view.get(&place_marker_key(room)).is_none() {
        return None;
    }
    let points = Points { call, room, families: Families::of(call, room), turns: RefCell::default(), messages: RefCell::default(), sessions: RefCell::default() };
    let head = points.head();
    if head.is_some_and(|head| points.turn(head).is_none()) {
        return None;
    }
    let newest = points.walk(NEWEST, None, 1).into_iter().next().map(|(id, _)| id);
    let mut texts = BTreeMap::new();
    let mut standing = crate::turn_plan::Standing { head, head_version: call.view.get(&crate::turn_plan::head_key(room)).map(|row| row.version()), ..Default::default() };
    let wanted: BTreeSet<Id> = [head, newest, placing.head, placing.continues].into_iter().flatten().collect();
    for id in wanted {
        let Some(turn) = points.turn(id) else { continue };
        let mut standing_turn = points.standing(id, turn, &mut texts);
        standing_turn.tail = call.view.get(&crate::turn_plan::tail_key(room, id)).and_then(|row| Some(crate::turn_plan::TailRead { last_order: postcard::from_bytes(&row.body).ok()?, version: row.version() }));
        if call.view.get(&crate::turn_plan::closed_key(room, standing_turn.row.session)).is_some() {
            standing.closed_sessions.insert(standing_turn.row.session);
        }
        standing.chain_cut.insert(id);
        standing.turns.push(standing_turn);
    }
    Some(Read { standing, messages: texts })
}
