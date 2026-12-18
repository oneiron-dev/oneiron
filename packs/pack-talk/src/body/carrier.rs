//! A carrier's three verbs (row m3-carrier-reads-are-verbs-of-their-own): what is due at ONE company's place, its take,
//! and the place's open asks and requests, read INSIDE the vault, so a carrier's Grant holds these three powers and
//! no read of a room's page or a note's text. Every row is read through the act's view: a held row (a note for its
//! writer alone, a turn the caller is not shown) is given to no carrier, as to any other reader (q39).

use super::kept::{self, Ask, ReadAsk};
use super::{Call, done, refuse};
use crate::forms::{
    Addressed, CarryArgs, End, PartArgs, PlaceAsk, PlaceAsks, PlaceAsksArgs, PostArgs, ReadRoomArgs,
    RoomFrom, RoomPage, TurnMark, TurnPlacing, WakeArgs, WakeClock, WakeLine, WakeMark,
};
use crate::kept_forms::{conversation_prefix, conversation_row_key, message_of, own_id, turn_of, turn_row_key};
use crate::{keys, kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::conversation::{TABLE_MESSAGE, TABLE_TURN};
use core_pack_api::rows::memory::{EntityBody, EntityId, Filter, Newest, Seen, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Place, Window};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use std::collections::{BTreeMap, BTreeSet};

/// The kinds a note's row is stored as (the pack `notes`): a note, and a note for its writer alone (held).
const NOTE_KINDS: [Name; 2] = [Name::new("notes.note"), Name::new("notes.private_note")];
/// The kinds of a request, as `tools/m3/company_asks.sh request` writes them.
const REQUEST_KINDS: [&str; 5] = ["fetch", "job", "queue-order", "publish", "picture"];
const REASON: &str = "the next wake's reason: ";

/// The key of a room's wake mark: under the room's conversation, so it goes with the conversation's erase.
pub fn mark_key(room: Id) -> RowKey {
    RowKey::new(kinds::WAKE_MARK, [conversation_row_key(room).key.as_slice(), b"/wake"].concat())
}

/// A note at the act's place as the view gives it.
struct Noted {
    id: Id,
    place: Place,
    title: String,
    tags: Vec<String>,
    written: Moment,
    writer: Id,
}

/// A note's row as the view gave it, at the act's ONE place.
fn noted(call: &Call<'_>, seen: Seen) -> Option<Noted> {
    if !NOTE_KINDS.contains(&seen.row.kind) || !seen.row.place.is_inside(&call.cx.place) {
        return None;
    }
    let id = Id::from_stored(&seen.key.key)?;
    let body = seen.row.read::<EntityBody>()?;
    let tags = body.fields.get("tags").map(|t| t.lines().map(str::to_owned).collect()).unwrap_or_default();
    Some(Noted {
        id,
        place: seen.row.place,
        title: body.label,
        tags,
        written: seen.row.stamp.when,
        writer: seen.row.stamp.who,
    })
}

fn newest_first(got: &mut [Noted]) {
    got.sort_by(|a, b| b.written.cmp(&a.written).then_with(|| a.id.cmp(&b.id)));
}

/// Every note at the act's ONE place the view gives, newest first.
fn notes(call: &Call<'_>) -> Vec<Noted> {
    let filter = Filter { kinds: NOTE_KINDS.to_vec(), inside: Some(call.cx.place), written: Window::ALWAYS };
    let mut got: Vec<Noted> = call.core.memory().read_rows(call.view, &TABLE_ENTITY, &filter, 0).into_iter().filter_map(|seen| noted(call, seen)).collect();
    newest_first(&mut got);
    got
}

/// The notes at the act's ONE place tagged `tag` that the view gives, newest first (row m3-wake-read-flat-in-old-vault):
/// read from Memory's order of the place's rows by that tag, newest first, a page at a time, so a read touches the
/// notes of that tag and not every note at the place; `all` false: the newest alone. `rows` counts every row the order
/// gave. Where this Memory keeps no order, every note of the place is read, as before.
fn tagged(call: &Call<'_>, tag: &str, all: bool, rows: &mut u64) -> Vec<Noted> {
    let has = |n: &Noted| n.tags.iter().any(|t| t == tag);
    let at = Newest { place: call.cx.place, facet: format!("\u{2}{tag}"), edited: false };
    let mut got: Vec<Noted> = Vec::new();
    let mut after: Option<Vec<u8>> = None;
    loop {
        let Some((page, next)) = call.core.memory().newest(call.view, &at, after.as_deref(), if all { 64 } else { 1 }) else {
            let mut every: Vec<Noted> = notes(call).into_iter().filter(has).collect();
            *rows += every.len().min(if all { usize::MAX } else { 1 }) as u64;
            every.truncate(if all { usize::MAX } else { 1 });
            return every;
        };
        *rows += page.len() as u64;
        got.extend(page.into_iter().filter_map(|seen| noted(call, seen)).filter(has));
        match next {
            Some(next) if all || got.is_empty() => after = Some(next),
            _ => break,
        }
    }
    newest_first(&mut got);
    got.truncate(if all { usize::MAX } else { 1 });
    got
}

fn text_of(call: &Call<'_>, note: Id) -> String {
    let text = call.core.memory().read_document(call.view, EntityId(note)).unwrap_or_default();
    text.strip_prefix(REASON).map(str::to_owned).unwrap_or(text)
}

/// The words on one line, at most `n` characters.
fn one_line(text: &str, n: usize) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(n).collect()
}

/// A wake's time in unix seconds, `None` for a wake on the next turn in the room.
fn at_of(title: &str) -> Option<u64> {
    title.rsplit(' ').next().and_then(|last| last.parse().ok())
}

/// Admission is all or nothing. Only the exact world can use the Vault setting;
/// durations must also fit the recording clock's milliseconds.
fn limits(call: &Call<'_>) -> Option<[u64; 3]> {
    let place = call.cx.place;
    let Value::Map(worlds) = call.cx.settings.get(&keys::WAKE_CLOCK)? else {
        return None;
    };
    if place != Place::whole_world(place.world) || worlds.len() != 1 {
        return None;
    }
    let Value::Map(fields) = worlds.get(&place.world.to_hex())? else {
        return None;
    };
    let positive = |key: &str| match fields.get(key)? {
        Value::Int(n) if *n > 0 => u64::try_from(*n).ok(),
        _ => None,
    };
    let gap = positive("gap_s")?;
    let deadline = positive("deadline_s")?;
    gap.checked_mul(1_000)?;
    deadline.checked_mul(1_000)?;
    (fields.len() == 3).then_some([gap, positive("per_hour")?, deadline])
}

fn due_token(wake: Option<Id>, turn: Option<Id>) -> Option<String> {
    const DUE: Purpose = Purpose::new("talk.wake.due");
    wake.or(turn)?;
    let wake = wake.map(|id| id.to_stored());
    let turn = turn.map(|id| id.to_stored());
    let note = wake.as_ref().map_or(&[][..], |bytes| bytes.as_slice());
    let answer = turn.as_ref().map_or(&[][..], |bytes| bytes.as_slice());
    Some(Id::of(DUE, &[note, answer]).to_hex())
}

enum Control {
    Manual,
    Paused,
    Resumed(WakeClock),
}

fn control(call: &Call<'_>, rows: &mut u64) -> Control {
    let limits = limits(call);
    let notes = tagged(call, "wake-pause", false, rows);
    let Some(note) = notes.first() else {
        return if limits.is_some() {
            Control::Paused
        } else {
            Control::Manual
        };
    };
    // Never search past a lookalike for a convenient older resume, even in manual mode.
    // Only an enrolled place also needs the core's proof that the resume is the last decision,
    // archived and removed notes counted: at a manual place, the newest wake-pause note decides.
    if note.title != "resumed"
        || note.place != call.cx.place
        || !call
            .core
            .owners()
            .is_ok_and(|owners| owners.contains(&note.writer))
        || limits.is_some_and(|_| !call.core.wake_pause_current(note.id))
    {
        return Control::Paused;
    }
    let Some([gap_s, per_hour, deadline_s]) = limits else {
        return Control::Manual;
    };
    Control::Resumed(WakeClock {
        gap_s,
        per_hour,
        deadline_s,
        stop_revision: note.id.to_hex(),
        due_token: None,
    })
}

fn wake_line(paused: bool, due: Option<&str>, later: Option<(Option<u64>, String)>) -> String {
    match (paused, due, later) {
        (true, _, _) => "paused".into(),
        (_, Some(reason), _) => format!("due now: {reason}"),
        (_, _, Some((Some(at), reason))) => format!("not before {at}: {reason}"),
        (_, _, Some((None, reason))) => format!("on a turn in the room: {reason}"),
        _ => "nothing due".into(),
    }
}

/// `talk.wake.read` and `talk.wake.take`: the line the read-out printed (tools/m3/company_wake.sh read), read from
/// the point the room's mark holds; a take that finds something due writes the mark and nothing else.
pub(crate) fn wake(call: &Call<'_>, args: WakeArgs, take: bool) -> Result<Answer, Refusal> {
    let mut rows: u64 = 0;
    // The newest notes tagged wake-pause and wake through the order by tag: the notes read do not grow with the place.
    let control = control(call, &mut rows);
    let newest_wake = tagged(call, "wake", false, &mut rows).into_iter().next();
    let mark_row = call.view.get(&mark_key(args.room));
    // A take expects the mark it read: two takes at once, and the second is stale and reads again.
    let expected = mark_row.as_ref().map_or(Expected::Absent, |row| Expected::Version(row.version()));
    let mark: Option<WakeMark> = mark_row.and_then(|row| postcard::from_bytes(&row.body).ok());
    let page = call.body.page_rows(call.cx, Some(args.page.unwrap_or(64).max(1)), &keys::READ_ROOM_PAGE_MAX)?;
    // The room from the point the mark holds, page by page: what came after, not the whole room.
    let mut read_on = mark.as_ref().and_then(|m| m.read_on);
    let mut turns = Vec::new();
    loop {
        let ask = ReadRoomArgs { room: args.room, after: read_on.map(RoomFrom::Read), rows: Some(page as u32), order: None, limit: None };
        let answer = kept::keep(call, Ask::Read(ReadAsk::Room(ask), page))?;
        let got: RoomPage = postcard::from_bytes(&answer.output).map_err(|_| refuse(words::INPUT_UNREADABLE, "a page of the room does not read back".into()))?;
        rows += got.turns.len() as u64;
        read_on = got.read_on.or(read_on);
        let more = got.next_after.is_some();
        turns.extend(got.turns);
        if !more {
            break;
        }
        read_on = got.next_after;
    }
    let took_wake = mark.as_ref().and_then(|m| m.wake);
    // Before the room's first mark: what a note tagged wake-taken names is taken (the move-in marks the history it
    // carried into the room so, and a take before the mark was such a note): its ids, every one of them.
    let mut noted_taken: BTreeSet<String> = BTreeSet::new();
    if mark.is_none() {
        for n in tagged(call, "wake-taken", true, &mut rows) {
            noted_taken.extend(text_of(call, n.id).split_whitespace().map(str::to_owned));
        }
    }
    let taken = |id: Id| took_wake == Some(id) || (!noted_taken.is_empty() && noted_taken.contains(&id.to_hex()));
    let answers: Vec<&crate::forms::TurnSeen> = turns.iter().filter(|t| t.row.author != args.lead && t.end == End::Complete && !taken(t.turn)).collect();
    let mut due: Option<String> = answers.last().map(|t| if t.row.mark == Some(TurnMark::JobEnd) { "a job's end in the room" } else { "an answer in the room" }.to_string());
    let now_s = call.cx.at.0 / 1_000;
    let mut later: Option<(Option<u64>, String)> = None;
    let mut wake_due = None;
    if let Some(w) = &newest_wake {
        if !taken(w.id) {
            let at = at_of(&w.title);
            let reason = one_line(&text_of(call, w.id), 160);
            match at {
                Some(at) if at <= now_s => {
                    wake_due = Some(w.id);
                    due = due.or(Some(format!("the wake the lead set: {reason}")));
                }
                _ => later = Some((at, reason)),
            }
        }
    }
    let paused = matches!(control, Control::Paused);
    let clock = match control {
        Control::Resumed(mut clock) => {
            clock.due_token = due_token(wake_due, answers.last().map(|t| t.turn));
            Some(clock)
        }
        _ => None,
    };
    let takes = mark.as_ref().map_or(0, |m| m.takes);
    let answer = WakeLine {
        line: wake_line(paused, due.as_deref(), later),
        taken: false,
        rows,
        takes,
        clock,
    };
    // A take that finds nothing due leaves the mark at the point it read to (row m3-wake-read-flat-in-old-vault), when
    // the room had no mark or it read more than a page past it: so a poll where nothing is ever due does not read the
    // room from its first turn again each time. Nothing is taken: no take is counted, the wake and the ids the mark
    // took stay; a first mark keeps the wake a note tagged wake-taken named, which counts only before a mark.
    if take && due.is_none() && (mark.is_none() || turns.len() > page) && read_on != mark.as_ref().and_then(|m| m.read_on) {
        let named = newest_wake.as_ref().map(|w| w.id).filter(|w| taken(*w));
        let moved = match &mark {
            Some(m) => WakeMark { read_on, ..m.clone() },
            None => WakeMark { read_on, wake: named, took: Vec::new(), by: call.cx.actor.id, at: call.cx.at, takes: 0 },
        };
        let body = postcard::to_allocvec(&moved).map_err(|_| refuse(words::INPUT_UNREADABLE, "the wake's mark does not encode".into()))?;
        let batch = Batch::new().expect(mark_key(args.room), expected).put(Draft::new(mark_key(args.room), kinds::WAKE_MARK, call.cx.place, body));
        return Ok(done(&answer, batch));
    }
    if !take || paused || due.is_none() {
        return Ok(done(&answer, Batch::new()));
    }
    let mut took: Vec<Id> = answers.iter().map(|t| t.turn).collect();
    took.extend(wake_due);
    let mark = WakeMark { read_on, wake: wake_due.or(took_wake), took: took.into_iter().take(64).collect(), by: call.cx.actor.id, at: call.cx.at, takes: takes + 1 };
    let body = postcard::to_allocvec(&mark).map_err(|_| refuse(words::INPUT_UNREADABLE, "the wake's mark does not encode".into()))?;
    let batch = Batch::new().expect(mark_key(args.room), expected).put(Draft::new(mark_key(args.room), kinds::WAKE_MARK, call.cx.place, body));
    let won = WakeLine {
        line: format!("taken: {}", due.unwrap_or_default()),
        taken: true,
        takes: mark.takes,
        ..answer
    };
    Ok(done(&won, batch))
}

/// `talk.read.place_asks`: every open ask (a turn addressed to people that is no answer and that no answer names) and
/// every open request (a note tagged `request` and `request-<kind>` that no turn names as answered) at the act's ONE
/// place, oldest first; of one room when the input names it.
pub(crate) fn place_asks(call: &Call<'_>, args: PlaceAsksArgs) -> Result<Answer, Refusal> {
    // A room named whose families by ask this act is shown: read by them (row m3-place-asks-read-by-its-ask-index).
    let mut items = match args.room.and_then(|room| kept::asks_by_index(call, room)) {
        Some(indexed) => asks_indexed(indexed),
        None => asks_whole(call, &args),
    };
    for item in requests(call, &items.1) {
        items.0.push(item);
    }
    let mut items = items.0;
    items.sort_by_key(|item| (item.at, item.id));
    Ok(done(&PlaceAsks { items }, Batch::new()))
}

/// The open asks of a room by its families by ask: each ask's own messages; an ask some shown turn or message answers,
/// and a turn whose first line names what it answers, is none. Also, for each request an answer names, who answered.
fn asks_indexed(indexed: Vec<kept::IndexedAsk>) -> (Vec<PlaceAsk>, BTreeMap<String, Id>) {
    let mut request_answered: BTreeMap<String, Id> = BTreeMap::new();
    let mut items = Vec::new();
    for ask in indexed {
        let first = ask.messages.iter().find(|(order, _, _)| *order == 0).and_then(|(_, _, text)| text.lines().next());
        if let Some(rest) = first.and_then(|first| first.strip_prefix("answer to request ")) {
            request_answered.entry(rest.split(' ').next().unwrap_or_default().to_string()).or_insert(ask.turn.author);
        }
        if first.is_some_and(|first| first.starts_with("answer to request ") || first.starts_with("answer to ask ")) || ask.answered {
            continue;
        }
        items.push(PlaceAsk { id: ask.id, kind: "ask".into(), at: ask.turn.at, asker: ask.turn.author, messages: ask.messages.iter().map(|(_, id, _)| *id).collect(), text: ask.messages.into_iter().map(|(_, _, text)| text).collect() });
    }
    (items, request_answered)
}

/// The open requests at the act's place: the notes tagged request through Memory's order by tag (as the wake's,
/// 8b49812166), not every note at the place, less those an answer of another writer names.
fn requests(call: &Call<'_>, request_answered: &BTreeMap<String, Id>) -> Vec<PlaceAsk> {
    let mut items = Vec::new();
    for n in tagged(call, "request", true, &mut 0) {
        let Some(kind) = n.tags.iter().filter_map(|t| t.strip_prefix("request-")).find(|k| REQUEST_KINDS.contains(k)) else { continue };
        if request_answered.get(&n.id.to_hex()).is_some_and(|by| *by != n.writer) {
            continue;
        }
        let text = n.title.split_once(": ").map_or(n.title.as_str(), |(_, rest)| rest).to_string();
        items.push(PlaceAsk { id: n.id, kind: kind.to_string(), at: n.written, asker: n.writer, text, messages: Vec::new() });
    }
    items
}

/// The open asks read whole: every turn of the named room (or at the place) and every message of their rooms.
fn asks_whole(call: &Call<'_>, args: &PlaceAsksArgs) -> (Vec<PlaceAsk>, BTreeMap<String, Id>) {
    let place = call.cx.place;
    let mut asks: Vec<(Id, crate::forms::Turn)> = Vec::new();
    let mut answered: BTreeSet<Id> = BTreeSet::new();
    let mut authors: BTreeMap<Id, Id> = BTreeMap::new();
    let mut rooms: BTreeSet<Id> = BTreeSet::new();
    // A room named: its turns alone, by its conversation's prefix (row m3-asks-read-flat-in-old-vault), not the whole
    // table of every place's turns; none named: every turn at the place, as before.
    let prefix = args.room.map(conversation_prefix).unwrap_or_default();
    for (key, row) in call.view.scan(&TABLE_TURN, &prefix) {
        if !row.place.is_inside(&place) {
            continue;
        }
        let (Some(id), Some((turn, _, _))) = (own_id(&key), turn_of(&row)) else { continue };
        if args.room.is_some_and(|room| room != turn.room) {
            continue;
        }
        rooms.insert(turn.room);
        authors.insert(id, turn.author);
        answered.extend(turn.answers);
        if !turn.addressed_to.is_empty() && turn.answers.is_none() && turn.asks_again.is_none() {
            asks.push((id, turn));
        }
    }
    let mut messages: BTreeMap<Id, Vec<(u32, Id, String)>> = BTreeMap::new();
    // Each turn's first line, for the answers that name a request by its id.
    let mut request_answered: BTreeMap<String, Id> = BTreeMap::new();
    // The turns whose first line names what they answer ("answer to ask|request <id>"): an answer, addressed to the one
    // who asked, is no ask (an answer to a request answers a note, so its row names no message it answers).
    let mut answer_turns: BTreeSet<Id> = BTreeSet::new();
    for room in &rooms {
        for (key, row) in call.view.scan(&TABLE_MESSAGE, &conversation_prefix(*room)) {
            let (Some(id), Some((message, text, _))) = (own_id(&key), message_of(&row)) else { continue };
            answered.extend(message.answers);
            if message.order == 0 {
                if text.lines().next().is_some_and(|first| first.starts_with("answer to request ") || first.starts_with("answer to ask ")) {
                    answer_turns.insert(message.turn);
                }
                if let Some(rest) = text.lines().next().and_then(|first| first.strip_prefix("answer to request ")) {
                    let named = rest.split(' ').next().unwrap_or_default().to_string();
                    if let Some(author) = authors.get(&message.turn) {
                        request_answered.entry(named).or_insert(*author);
                    }
                }
            }
            messages.entry(message.turn).or_default().push((message.order, id, text));
        }
    }
    let items: Vec<PlaceAsk> = asks
        .into_iter()
        .filter_map(|(id, turn)| {
            if answer_turns.contains(&id) {
                return None;
            }
            let mut held = messages.remove(&id).unwrap_or_default();
            held.sort_by_key(|(order, id, _)| (*order, *id));
            if held.iter().any(|(_, message, _)| answered.contains(message)) {
                return None;
            }
            Some(PlaceAsk { id, kind: "ask".into(), at: turn.at, asker: turn.author, messages: held.iter().map(|(_, id, _)| *id).collect(), text: held.into_iter().map(|(_, _, text)| text).collect() })
        })
        .collect();
    (items, request_answered)
}


/// The room's head as a page of it reads it, inside the vault: for a writer whose Grant holds no `talk.read.room` (a
/// carrier's carried answer and its job's end, q102).
pub(crate) fn room_head(call: &Call<'_>, room: Id) -> Result<Option<Id>, Refusal> {
    let page = call.body.page_rows(call.cx, Some(1), &keys::READ_ROOM_PAGE_MAX)?;
    let read = ReadRoomArgs { room, after: None, rows: Some(1), order: None, limit: None };
    let answer = kept::keep(call, Ask::Read(ReadAsk::Room(read), page))?;
    let got: RoomPage = postcard::from_bytes(&answer.output).map_err(|_| refuse(words::INPUT_UNREADABLE, "a page of the room does not read back".into()))?;
    Ok(got.head)
}

/// `talk.turn.carry_answer` (q84; row m3-carried-answer-on-one-ask): the Owner's answer on ONE ask or request at the
/// act's ONE place, CARRIED: a turn of the carrier's own (its key signs it), marked `TurnMark::Carried`, addressed to
/// who asked, its first line "answer to <ask|request> <id> (<kind>, carried, not signed by the Owner): ..." as
/// tools/m3/company_asks.sh answer writes it. An ask's answer names the ask's last message. The ask is looked up
/// through the act's view, so a held ask the carrier is not shown is no ask to it (q39). It is a new turn each time:
/// a second answer on the same ask is a new carried row, never an edit.
pub(crate) fn carry(call: &Call<'_>, args: CarryArgs, ceilings: crate::turn_plan::Ceilings) -> Result<Ask, Refusal> {
    let place = call.cx.place;
    let mut found: Option<(String, Id, Option<Id>)> = None; // kind, asker, the message an answer names
    // The ask by its key in the room (row m3-asks-read-flat-in-old-vault: one read, not a scan of every turn), and its
    // messages by the turn's own prefix, not every message of the room.
    let asked = call.view.get(&turn_row_key(args.room, args.ask)).filter(|row| row.place.is_inside(&place));
    if let Some((turn, _, _)) = asked.as_ref().and_then(turn_of) {
        if turn.room == args.room && !turn.addressed_to.is_empty() && turn.answers.is_none() && turn.asks_again.is_none() {
            let mut last: Option<(u32, Id)> = None;
            let mut prefix = conversation_prefix(args.room);
            prefix.extend_from_slice(&args.ask.to_stored());
            for (mkey, mrow) in call.view.scan(&TABLE_MESSAGE, &prefix) {
                let (Some(mid), Some((message, _, _))) = (own_id(&mkey), message_of(&mrow)) else { continue };
                if message.turn == args.ask && last.is_none_or(|(order, _)| message.order >= order) {
                    last = Some((message.order, mid));
                }
            }
            found = Some(("ask".into(), turn.author, last.map(|(_, m)| m)));
        }
    }
    if found.is_none() {
        if let Some(n) = tagged(call, "request", true, &mut 0).into_iter().find(|n| n.id == args.ask) {
            if let Some(kind) = n.tags.iter().filter_map(|t| t.strip_prefix("request-")).find(|k| REQUEST_KINDS.contains(k)) {
                found = Some((kind.to_string(), n.writer, None));
            }
        }
    }
    let Some((kind, asker, answers)) = found else {
        return Err(refuse(words::NOT_AN_ASK, format!("{} is no ask and no request in this room at this place: a carried answer carries words on an ask, never a grant, a role, a permission, a consent or a Setting", args.ask.to_hex())));
    };
    let what = if kind == "ask" { "ask" } else { "request" };
    let first = format!("answer to {what} {} ({kind}, carried, not signed by the Owner): {}", args.ask.to_hex(), one_line(&args.text, 120));
    let head = room_head(call, args.room)?;
    let placing = TurnPlacing { room: args.room, thread: None, head, answers, addressed: vec![Addressed::Person(asker)], once_for: None, continues: None, regenerates: None, started_session: None };
    let post = PostArgs { placing, parts: vec![PartArgs { text: format!("{first}\n\n{}", args.text), quote: None }], end: End::Complete, level: None };
    // Addressed to the ask's writer alone, with no read of the room's roster by the core (a carrier's Grant holds no
    // `memory.read`): see `Ask::Carry`.
    match Ask::post(call.cx, &post, ceilings, Some(TurnMark::Carried))? {
        Ask::Post { ask, .. } => Ok(Ask::Carry { ask, asker }),
        other => Ok(other),
    }
}
