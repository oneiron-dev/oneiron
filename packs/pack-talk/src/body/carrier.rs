//! Carrier grants cover wake, take and open asks, without granting a room page
//! or a note's text. All reads use the acting carrier's view.

#[path = "tool_event.rs"]
mod tool_event;
#[path = "wake_batch.rs"]
mod wake_batch;
mod wake_decision;

use super::kept::{self, AnsweringTurn, Ask, IndexedAsk, IndexedJobEnd, IndexedRoom};
use super::watch;
use super::{ASK_ANSWER, Call, REQUEST_ANSWER, done, refuse};
use crate::forms::{
    Addressed, CarryArgs, Decision, End, Handler, ItemDecision, PartArgs, PlaceAsk, PlaceAsksArgs,
    PostArgs, RoomAfter, RoutedAsks, Turn, TurnMark, TurnPlacing, WaitReason, WakeArgs, WakeClock,
    WakeLine, WakeMark, WakeMarkTail,
};
use crate::kept_forms::{
    conversation_of, conversation_prefix, conversation_row_key, message_of, own_id, turn_of,
    turn_row_key,
};
use crate::{keys, kinds, powers, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::{SetBy, Value, place_key};
use core_pack_api::rows::conversation::{TABLE_MESSAGE, TABLE_TURN};
use core_pack_api::rows::memory::{EntityBody, EntityId, Filter, Newest, Seen, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Place, Window};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View, Want};
use std::collections::{BTreeMap, BTreeSet};
use wake_decision::control;
pub(crate) use wake_decision::wake;
pub(super) use wake_decision::{Control, effective_control, evaluate_wake, wake_with_control};

/// The kinds a note's row is stored as (the pack `notes`): a note, and a note for its writer alone (held).
const NOTE_KINDS: [Name; 2] = [Name::new("notes.note"), Name::new("notes.private_note")];
/// The kinds of a request, as `tools/m3/company_asks.sh request` writes them.
const REQUEST_KINDS: [&str; 5] = ["fetch", "job", "queue-order", "publish", "picture"];
const PERSON_KINDS: [&str; 4] = ["fetch", "queue-order", "picture", "publish"];
const CARRIED: &str = ", carried, not signed by the Owner";
const REASON: &str = "the next wake's reason: ";

/// The former room-wide mark. Old writers must stop at upgrade: this is now a frozen
/// starting point for each lead, not a mark to update or attribute to its taker.
pub fn mark_key(room: Id) -> RowKey {
    RowKey::new(
        kinds::WAKE_MARK,
        [conversation_row_key(room).key.as_slice(), b"/wake"].concat(),
    )
}

/// A room cursor paired with the exact set of turn ids already taken beyond it.
/// Every mark commit writes one paired `CursorState`, preventing an unadvanced cursor
/// from ever being committed with a cleared or newly planned tail.
pub(super) struct CursorState {
    pub(super) read_on: Option<RoomAfter>,
    pub(super) tail: WakeMarkTail,
}

/// Only the lead's own row can supply the expectation for either kind of advance.
pub(super) struct LeadMark {
    key: RowKey,
    pub(super) expected: Expected,
}

impl LeadMark {
    fn load(
        call: &Call<'_>,
        args: &WakeArgs,
    ) -> Result<(Self, Option<WakeMark>, WakeMarkTail), Refusal> {
        let baseline = mark_key(args.room);
        let mut key = baseline.clone();
        key.key.push(b'/');
        key.key.extend_from_slice(&args.lead.to_stored());
        let own = call.view.get(&key);
        let expected = own
            .as_ref()
            .map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let target = Self { key, expected };
        let Some(row) = own.or_else(|| call.view.get(&baseline)) else {
            return Ok((target, None, WakeMarkTail::default()));
        };
        match postcard::take_from_bytes(&row.body) {
            Ok(((mark, tail), [])) if row.kind == kinds::WAKE_MARK => {
                Ok((target, Some(mark), tail))
            }
            _ => Err(refuse(
                words::INPUT_UNREADABLE,
                "the wake's mark does not read back".into(),
            )),
        }
    }

    pub(super) fn put(
        self,
        place: Place,
        mut mark: WakeMark,
        cursor: &CursorState,
    ) -> Result<Batch, Refusal> {
        mark.read_on = cursor.read_on;
        let body = postcard::to_allocvec(&(&mark, &cursor.tail)).map_err(|_| {
            refuse(
                words::INPUT_UNREADABLE,
                "the wake's mark does not encode".into(),
            )
        })?;
        Ok(Batch::new()
            .expect(self.key.clone(), self.expected)
            .put(Draft::new(self.key, kinds::WAKE_MARK, place, body)))
    }
}

/// A note at the act's place as the view gives it.
struct Noted {
    id: Id,
    kind: Name,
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
    let tags = body
        .fields
        .get("tags")
        .map(|t| t.lines().map(str::to_owned).collect())
        .unwrap_or_default();
    Some(Noted {
        id,
        kind: seen.row.kind,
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
    let filter = Filter {
        kinds: NOTE_KINDS.to_vec(),
        inside: Some(call.cx.place),
        written: Window::ALWAYS,
    };
    let mut got: Vec<Noted> = call
        .core
        .memory()
        .read_rows(call.view, &TABLE_ENTITY, &filter, 0)
        .into_iter()
        .filter_map(|seen| noted(call, seen))
        .collect();
    newest_first(&mut got);
    got
}

/// The notes at the act's ONE place tagged `tag` that the view gives, newest first (row m3-wake-read-flat-in-old-vault):
/// read from Memory's order of the place's rows by that tag, newest first, a page at a time, so a read touches the
/// notes of that tag and not every note at the place; `all` false: the newest of the exact place alone, since a word
/// on the wakes or a timer at a place inside it is that place's own. `rows` counts every row the order gave. Where
/// this Memory keeps no order, every note of the place is read, as before.
fn tagged(call: &Call<'_>, tag: &str, all: bool, rows: &mut u64) -> Vec<Noted> {
    let has = |n: &Noted| n.tags.iter().any(|t| t == tag) && (all || n.place == call.cx.place);
    let at = Newest {
        place: call.cx.place,
        facet: format!("\u{2}{tag}"),
        edited: false,
    };
    let (most, mut limit) = if all { (usize::MAX, 64) } else { (1, 1) };
    let mut got: Vec<Noted> = Vec::new();
    let mut after: Option<Vec<u8>> = None;
    loop {
        let Some((page, next)) = call
            .core
            .memory()
            .newest(call.view, &at, after.as_deref(), limit)
        else {
            let mut every: Vec<Noted> = notes(call).into_iter().filter(has).collect();
            *rows += every.len().min(most) as u64;
            every.truncate(most);
            return every;
        };
        *rows += page.len() as u64;
        got.extend(
            page.into_iter()
                .filter_map(|seen| noted(call, seen))
                .filter(has),
        );
        match next {
            Some(next) if got.len() < most => (after, limit) = (Some(next), 64),
            _ => break,
        }
    }
    newest_first(&mut got);
    got.truncate(most);
    got
}

fn text_of(call: &Call<'_>, note: Id) -> String {
    let text = call
        .core
        .memory()
        .read_document(call.view, EntityId(note))
        .unwrap_or_default();
    text.strip_prefix(REASON).map(str::to_owned).unwrap_or(text)
}

/// The words on one line, at most `n` characters.
fn one_line(text: &str, n: usize) -> String {
    let mut out = String::with_capacity(n.min(text.len()));
    let mut count = 0usize;
    for word in text.split_whitespace() {
        if count == n {
            break;
        }
        if count > 0 {
            out.push(' ');
            count += 1;
            if count == n {
                break;
            }
        }
        for ch in word.chars() {
            if count == n {
                break;
            }
            out.push(ch);
            count += 1;
        }
    }
    out
}

/// A wake's time in unix seconds, `None` for a wake on the next turn in the room.
fn at_of(title: &str) -> Option<u64> {
    title.rsplit(' ').next().and_then(|last| last.parse().ok())
}

fn is_valid_entry_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphanumeric())
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Extract the due timer's `wake-entry:` selector: `None` when absent, `Some(name)` when one valid
/// tag is present, `Some("")` when malformed or repeated.
fn wake_entry_from_tags(tags: &[String]) -> Option<String> {
    let mut found: Option<&str> = None;
    for tag in tags {
        let Some(name) = tag.strip_prefix("wake-entry:") else {
            continue;
        };
        if found.is_some() || !is_valid_entry_name(name) {
            return Some(String::new());
        }
        found = Some(name);
    }
    found.map(str::to_owned)
}

/// Whether wake / relay mail delivery is currently paused at the act's place.
pub(super) fn wake_is_paused(call: &Call<'_>) -> bool {
    let mut rows = 0u64;
    matches!(control(call, &mut rows), Control::Paused(_))
}

/// Evaluated wake state shared by plain and guarded `talk.wake.read` / `talk.wake.take`.
pub(super) struct WakeEval {
    pub(super) control: Control,
    pub(super) target: LeadMark,
    pub(super) mark: WakeMark,
    /// Unmodified cursor + tail loaded from storage or `first_mark` (sorted & deduped).
    prior: CursorState,
    /// Planned cursor + tail produced by `RoomBatch::plan_take` for room-advancing commits.
    pub(super) planned: CursorState,
    seen: usize,
    page: usize,
    evicted_pings: bool,
    pub(super) due: Option<String>,
    took: Vec<Id>,
    pub(super) wake_due: Option<Id>,
    pub(super) watched: super::watch::Due,
    pub(super) answer: WakeLine,
    /// The room's turns wait for their burst to settle (`talk.wake.debounce_ms`): a take moves no point past them.
    settling: bool,
}

impl WakeEval {
    fn apply_tool_event(&mut self, call: &Call<'_>, args: &WakeArgs) -> tool_event::Due {
        let automatic = matches!(self.control, Control::Resumed { .. });
        let event = tool_event::due(
            call,
            args,
            &self.target.key,
            self.page,
            automatic,
            self.due.is_none(),
        );
        self.answer.rows += event.rows;
        let Some(reason) = event.reason() else {
            return event;
        };
        self.answer.line = format!("due now: {reason}");
        if let Some(clock) = self.answer.clock.as_mut() {
            clock.due_token = event.token();
        }
        self.due = Some(reason);
        event
    }

    fn record_take(&mut self, reason: &str) -> Result<(), Refusal> {
        self.answer.line = self.control.told(format!("taken: {reason}"));
        self.answer.taken = true;
        self.answer.takes = self.mark.takes.checked_add(1).ok_or_else(|| {
            refuse(
                words::INPUT_UNREADABLE,
                "the wake's take count would overflow".into(),
            )
        })?;
        Ok(())
    }

    pub(super) fn advance_mark(
        &mut self,
        call: &Call<'_>,
        reason: &str,
    ) -> Result<WakeMark, Refusal> {
        self.record_take(reason)?;
        self.took.extend(self.wake_due);
        self.took.truncate(64);
        Ok(WakeMark {
            read_on: self.planned.read_on,
            wake: self.wake_due.or(self.mark.wake),
            took: std::mem::take(&mut self.took),
            by: call.cx.actor.id,
            at: call.cx.at,
            takes: self.answer.takes,
        })
    }

    fn finish_take(
        mut self,
        call: &Call<'_>,
        args: &WakeArgs,
        reason: String,
        event: tool_event::Due,
    ) -> Result<(WakeLine, Batch), Refusal> {
        let batch = if let Some(found) = event.into_found() {
            self.record_take(&reason)?;
            let cursor = if self.answer.stop_turn.is_some() {
                &self.planned
            } else {
                &self.prior
            };
            let next = WakeMark {
                read_on: cursor.read_on,
                wake: self.mark.wake,
                took: vec![found.id()],
                by: call.cx.actor.id,
                at: call.cx.at,
                takes: self.answer.takes,
            };
            // Event spending writes the public mark directly. Keep the paired cursor
            // extension on that same draft; the event's spent receipt needs none.
            let key = self.target.key.clone();
            let mut batch = found.spend(call, args, self.target, &next)?;
            if !cursor.tail.taken_since_cursor.is_empty() {
                for want in &mut batch.wants {
                    if let Want::Put(draft) = want
                        && draft.key == key
                    {
                        draft
                            .body
                            .extend(postcard::to_allocvec(&cursor.tail).map_err(|_| {
                                refuse(
                                    words::INPUT_UNREADABLE,
                                    "the wake's cursor does not encode".into(),
                                )
                            })?);
                    }
                }
            }
            batch
        } else {
            let next = self.advance_mark(call, &reason)?;
            // The hits are spent in the mark's commit, each expected as it was read.
            self.watched
                .spend(self.target.put(call.cx.place, next, &self.planned)?)
        };
        Ok((self.answer, batch))
    }
}

/// `talk.read.place_asks`: every visible open ask and request at the act's ONE place, oldest first;
/// when `talk.carry` is non-empty, projects each open item's routing decision and rule revision.
pub(crate) fn place_asks(call: &Call<'_>, args: PlaceAsksArgs) -> Result<Answer, Refusal> {
    let configured = call
        .cx
        .settings
        .get(&keys::CARRY)
        .filter(|value| !matches!(value, Value::Map(map) if map.is_empty()));
    let indexed = args
        .room
        .and_then(|room| kept::asks_by_index(call, room, configured.is_some()));
    let (room, whole_answers) = match indexed {
        Some(room) => (room, None),
        None => {
            let (room, answers) = asks_whole(call, &args);
            (room, Some(answers))
        }
    };
    let wait = match configured.map(|value| resolve_carry_rule(call, value)) {
        Some(CarryRule::Valid { revision, entry }) => {
            let routed = collect_bound(call, &args, room, &entry, revision);
            return Ok(done(&routed, Batch::new()));
        }
        Some(CarryRule::Invalid { revision }) => Some((revision, WaitReason::InvalidRule)),
        Some(CarryRule::NoRule) => Some((None, WaitReason::NoRule)),
        None => None,
    };
    // The whole-room scan also sees answers from turns that aren't ask candidates.
    let answered = whole_answers.unwrap_or_else(|| first_request_answers(&room.asks));
    let mut items: Vec<_> = open_asks(call, room.asks, |ask| ask.answered)
        .map(ask_to_place_ask)
        .collect();
    for request in requests(call) {
        let note = &request.note;
        if answered.get(&note.id).is_none_or(|by| *by == note.writer) {
            items.push(request.into_item(call));
        }
    }
    sort_and_dedup_items(&mut items, |item| item);
    let decisions = match wait {
        None => Vec::new(),
        Some((revision, reason)) => items
            .iter()
            .map(|item| ItemDecision {
                id: item.id,
                revision,
                decision: Decision::Wait(reason.clone()),
            })
            .collect(),
    };
    Ok(done(&RoutedAsks { items, decisions }, Batch::new()))
}

fn first_request_answers(asks: &[IndexedAsk]) -> BTreeMap<Id, Id> {
    let mut answered = BTreeMap::new();
    for ask in asks {
        if let Some((id, _)) = first_line_of(&ask.messages).and_then(request_answer) {
            answered.entry(id).or_insert(ask.turn.author);
        }
    }
    answered
}

// An unbound answer can name just the request. A bound answer must also name its kind.
fn request_answer(line: &str) -> Option<(Id, Option<&str>)> {
    let mut fields = line.strip_prefix(REQUEST_ANSWER)?.splitn(2, ' ');
    Some((parse_id_hex(fields.next()?)?, fields.next()))
}

fn first_line_of(messages: &[(u32, Id, String)]) -> Option<&str> {
    messages
        .iter()
        .find(|(order, _, _)| *order == 0)
        .and_then(|(_, _, text)| text.lines().next())
}

fn ask_to_place_ask(ask: IndexedAsk) -> PlaceAsk {
    PlaceAsk {
        id: ask.id,
        kind: "ask".into(),
        at: ask.turn.at,
        asker: ask.turn.author,
        messages: ask.messages.iter().map(|(_, id, _)| *id).collect(),
        text: ask.messages.into_iter().map(|(_, _, text)| text).collect(),
    }
}

fn request_kind(name: &str) -> Option<&'static str> {
    REQUEST_KINDS.into_iter().find(|&kind| kind == name)
}

struct Request {
    note: Noted,
    kind: &'static str,
    ambiguous: bool,
}

impl Request {
    // Display and carry use the first known kind in tag order. Routing needs a unique kind.
    fn from_tagged_note(note: Noted) -> Option<Self> {
        let mut kinds = note
            .tags
            .iter()
            .filter_map(|tag| request_kind(tag.strip_prefix("request-")?));
        let kind = kinds.next()?;
        let ambiguous = kinds.any(|other| other != kind);
        Some(Self {
            note,
            kind,
            ambiguous,
        })
    }

    fn eligible_at(&self, place: Place) -> bool {
        !self.ambiguous && self.note.kind == NOTE_KINDS[0] && self.note.place == place
    }

    fn into_item(self, call: &Call<'_>) -> PlaceAsk {
        let note = self.note;
        let text = match call
            .core
            .memory()
            .read_document(call.view, EntityId(note.id))
        {
            Some(doc) if !doc.is_empty() => doc,
            _ => match note.title.split_once(": ") {
                Some((_, rest)) => rest.to_owned(),
                None => note.title,
            },
        };
        PlaceAsk {
            id: note.id,
            kind: self.kind.into(),
            at: note.written,
            asker: note.writer,
            text,
            messages: Vec::new(),
        }
    }
}

fn requests(call: &Call<'_>) -> impl Iterator<Item = Request> {
    tagged(call, "request", true, &mut 0)
        .into_iter()
        .filter_map(Request::from_tagged_note)
}

fn open_asks(
    call: &Call<'_>,
    asks: Vec<IndexedAsk>,
    closed: impl Fn(&IndexedAsk) -> bool,
) -> impl Iterator<Item = IndexedAsk> {
    let mut has_choices = BTreeMap::new();
    asks.into_iter().filter(move |ask| {
        if ask.turn.mark.is_some() || !asks_in_words(&ask.messages) || closed(ask) {
            return false;
        }
        let room = ask.turn.room;
        let cards = has_choices
            .entry(room)
            .or_insert_with(|| super::choice::room_has_choices(call, conversation_of(room)));
        if *cards
            && call
                .view
                .get(&super::choice::choice_key(room, ask.id))
                .is_some()
        {
            call.view
                .get(&super::choice::choice_winner_key(room, ask.id))
                .is_none()
        } else {
            !first_line_of(&ask.messages).is_some_and(super::relay::is_unlinked_answer_header)
        }
    })
}

/// Whether a turn says anything: a carrier brings words. One of notes or files alone holds one message of no word, which
/// is there for its parts to stand before.
fn asks_in_words(messages: &[(u32, Id, String)]) -> bool {
    messages.iter().any(|(_, _, text)| !text.trim().is_empty())
}

fn sort_and_dedup_items<T>(items: &mut Vec<T>, ask: impl Fn(&T) -> &PlaceAsk) {
    items.sort_by_key(|item| {
        let ask = ask(item);
        (ask.at, ask.id)
    });
    let mut seen = BTreeSet::new();
    items.retain(|item| seen.insert(ask(item).id));
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ParsedHandler {
    handler: Handler,
    accepts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ParsedEntry {
    pub(super) room: Id,
    pub(super) lead: Id,
    handlers: BTreeMap<String, ParsedHandler>,
}

enum CarryRule {
    NoRule,
    Invalid { revision: Option<Id> },
    Valid { revision: Id, entry: ParsedEntry },
}

#[derive(Default)]
struct PermCache {
    members: BTreeMap<(Id, Id), bool>,
    can_post: BTreeMap<Id, bool>,
}

impl PermCache {
    fn room_has_member(&mut self, call: &Call<'_>, room: Id, person: Id) -> bool {
        *self
            .members
            .entry((room, person))
            .or_insert_with(|| call.core.room_has_member(room, person))
    }

    fn has_post_power(&mut self, call: &Call<'_>, person: Id) -> bool {
        *self
            .can_post
            .entry(person)
            .or_insert_with(|| call.core.person_has_own_power(person, &powers::POST))
    }
}

pub(super) fn parse_id_hex(text: &str) -> Option<Id> {
    Id::from_stored(&core_pack_api::base::hex::decode::<33>(text)?)
}

fn parse_accepts(list: &[Value]) -> Option<Vec<String>> {
    let mut out = Vec::with_capacity(list.len());
    let mut seen = BTreeSet::new();
    for val in list {
        let kind = val.as_text()?;
        if (kind != "ask" && !REQUEST_KINDS.contains(&kind)) || !seen.insert(kind) {
            return None;
        }
        out.push(kind.to_string());
    }
    Some(out)
}

fn parse_handler(kind_key: &str, val: &Value) -> Option<ParsedHandler> {
    let map = val.as_map()?;
    let via = map.get("via")?.as_text()?;
    let accepts = parse_accepts(map.get("accepts")?.as_list()?)?;
    if !accepts.iter().any(|k| k == kind_key) {
        return None;
    }
    match via {
        "relay" if map.len() == 2 && accepts.iter().all(|k| k == "ask") => Some(ParsedHandler {
            handler: Handler::Relay,
            accepts,
        }),
        "ticket" if map.len() == 2 && accepts.iter().all(|k| k == "job") => Some(ParsedHandler {
            handler: Handler::Ticket,
            accepts,
        }),
        "person"
            if map.len() == 3 && accepts.iter().all(|k| PERSON_KINDS.contains(&k.as_str())) =>
        {
            let to = parse_id_hex(map.get("to")?.as_text()?)?;
            Some(ParsedHandler {
                handler: Handler::Person(to),
                accepts,
            })
        }
        _ => None,
    }
}

pub(super) fn parse_entry(val: &Value) -> Option<ParsedEntry> {
    let map = val.as_map()?;
    if map.len() != 3 {
        return None;
    }
    let room = parse_id_hex(map.get("room")?.as_text()?)?;
    let lead = parse_id_hex(map.get("lead")?.as_text()?)?;
    let raw_handlers = map.get("handlers")?.as_map()?;
    let mut handlers = BTreeMap::new();
    for (kind_key, hval) in raw_handlers {
        if kind_key != "ask" && !REQUEST_KINDS.contains(&kind_key.as_str()) {
            return None;
        }
        handlers.insert(kind_key.clone(), parse_handler(kind_key, hval)?);
    }
    Some(ParsedEntry {
        room,
        lead,
        handlers,
    })
}

pub(super) fn room_duplicated_in_map(
    map: &BTreeMap<String, Value>,
    own_key: &str,
    room: Id,
) -> bool {
    map.iter()
        .filter(|(k, _)| k.as_str() != own_key)
        .any(|(_, val)| {
            val.as_map()
                .and_then(|m| m.get("room"))
                .and_then(Value::as_text)
                .and_then(parse_id_hex)
                == Some(room)
        })
}

pub(super) fn verify_owner_revision_for(
    call: &Call<'_>,
    key: &Name,
    effective: &Value,
) -> Option<Id> {
    let owners = call.core.owners().ok()?;
    let origin = call.core.setting_origin(key).ok()?;
    if origin.value != *effective || origin.mark != SetBy::Risky || origin.acts.len() != 1 {
        return None;
    }
    let signer = origin.acts[0].who.person_id()?;
    owners.contains(&signer).then_some(origin.acts[0].act)
}

fn resolve_carry_rule(call: &Call<'_>, effective: &Value) -> CarryRule {
    let Some(map) = effective.as_map() else {
        return CarryRule::Invalid { revision: None };
    };
    let key = place_key(&call.cx.place);
    let Some(raw_entry) = map.get(&key) else {
        return CarryRule::NoRule;
    };
    let Some(revision) = verify_owner_revision_for(call, &keys::CARRY, effective) else {
        return CarryRule::Invalid { revision: None };
    };
    let Some(entry) = parse_entry(raw_entry) else {
        return CarryRule::Invalid {
            revision: Some(revision),
        };
    };
    if room_duplicated_in_map(map, &key, entry.room)
        || !call.core.room_has_member(entry.room, entry.lead)
    {
        return CarryRule::Invalid {
            revision: Some(revision),
        };
    }
    CarryRule::Valid { revision, entry }
}

fn caller_reaches_room(call: &Call<'_>, owners: &[Id], cache: &mut PermCache, room: Id) -> bool {
    let Some(actor) = call.cx.actor.person_id() else {
        return false;
    };
    owners.contains(&actor) || cache.room_has_member(call, room, actor)
}

fn is_sole_owner_ask(ask: &IndexedAsk, entry: &ParsedEntry, place: Place, owners: &[Id]) -> bool {
    ask.turn.room == entry.room
        && ask.place == place
        && ask.turn.author == entry.lead
        && ask.effective_end == End::Complete
        && ask.turn.mark.is_none()
        && asks_in_words(&ask.messages)
        && ask.turn.addressed_to.len() == 1
        && owners.contains(&ask.turn.addressed_to[0])
}

fn ask_closed_bound(ask: &IndexedAsk, entry: &ParsedEntry, place: Place, owners: &[Id]) -> bool {
    let relay_on = entry
        .handlers
        .get("ask")
        .is_some_and(|h| h.handler == Handler::Relay);
    let eligible = is_sole_owner_ask(ask, entry, place, owners);
    ask.answers_from.iter().any(|ans| {
        if ans.room != ask.turn.room
            || ans.place != place
            || ans.effective_end != End::Complete
            || ans.addressed_to != [ask.turn.author]
            || !ask
                .messages
                .iter()
                .any(|(_, mid, _)| *mid == ans.answers_message)
        {
            return false;
        }
        let direct = ans.mark.is_none() && ask.turn.addressed_to.contains(&ans.author);
        let carried = relay_on
            && eligible
            && ans.mark == Some(TurnMark::Carried)
            && ans.author != ask.turn.author;
        direct || carried
    })
}

/// The requests the first line of a job's end names. A line `answer to request <id> (job): <words>` names that one and
/// no other; any other line names each id that stands alone in it.
pub(super) fn requests_named(text: &str) -> Vec<Id> {
    let first = text.lines().next().unwrap_or_default();
    let Some(rest) = first.strip_prefix(REQUEST_ANSWER) else {
        let words = first.split(|c: char| !c.is_ascii_hexdigit());
        return words.filter_map(parse_id_hex).collect();
    };
    rest.split_once(" (job): ")
        .filter(|(_, words)| !words.trim().is_empty())
        .and_then(|(id, _)| parse_id_hex(id))
        .into_iter()
        .collect()
}

struct JobEndIndex<'a> {
    by_request: BTreeMap<Id, Vec<&'a IndexedJobEnd>>,
}

impl<'a> JobEndIndex<'a> {
    fn build(job_ends: &'a [IndexedJobEnd], room: Id, place: Place) -> Self {
        let mut by_request: BTreeMap<Id, Vec<&'a IndexedJobEnd>> = BTreeMap::new();
        for je in job_ends {
            if je.turn.room != room
                || je.place != place
                || je.turn.mark != Some(TurnMark::JobEnd)
                || je.effective_end != End::Complete
            {
                continue;
            }
            for id in je.turn.started_session.iter().chain(&je.requests) {
                by_request.entry(*id).or_default().push(je);
            }
        }
        Self { by_request }
    }

    fn is_closed(&self, note: &Noted) -> bool {
        let matches_writer = |je: &&IndexedJobEnd| {
            je.turn.author != note.writer
                && (je.turn.addressed_to.is_empty() || je.turn.addressed_to == [note.writer])
        };
        self.by_request
            .get(&note.id)
            .is_some_and(|ends| ends.iter().any(matches_writer))
    }
}

enum AnsweredBy {
    Direct(Id),
    Carried(Id),
}

struct RequestAnswer {
    writer: Id,
    kind: &'static str,
    by: AnsweredBy,
}

impl RequestAnswer {
    fn read(ask: &IndexedAsk, room: Id, place: Place) -> Option<(Id, Self)> {
        let turn = &ask.turn;
        if turn.room != room || ask.place != place || ask.effective_end != End::Complete {
            return None;
        }
        let [writer] = turn.addressed_to.as_slice() else {
            return None;
        };
        let (id, tail) = request_answer(first_line_of(&ask.messages)?)?;
        let (label, words) = tail?.strip_prefix('(')?.split_once("): ")?;
        let (kind, by) = match turn.mark {
            None | Some(TurnMark::HostEnded) => {
                if words.trim().is_empty() {
                    return None;
                }
                (label, AnsweredBy::Direct(turn.author))
            }
            Some(TurnMark::Carried) => (
                label.strip_suffix(CARRIED)?,
                AnsweredBy::Carried(turn.author),
            ),
            Some(TurnMark::JobEnd) => return None,
        };
        let answer = Self {
            writer: *writer,
            kind: request_kind(kind)?,
            by,
        };
        Some((id, answer))
    }

    fn closes(&self, request: &Request, receiver: Id) -> bool {
        self.writer == request.note.writer
            && self.kind == request.kind
            && match self.by {
                AnsweredBy::Direct(author) => author == receiver,
                AnsweredBy::Carried(carrier) => carrier != self.writer,
            }
    }
}

fn decide_ask(
    call: &Call<'_>,
    args: &PlaceAsksArgs,
    ask: &IndexedAsk,
    entry: &ParsedEntry,
    owners: &[Id],
    cache: &mut PermCache,
) -> Decision {
    if args.room != Some(entry.room) || ask.turn.room != entry.room {
        return Decision::Wait(WaitReason::WrongRoom);
    }
    if !is_sole_owner_ask(ask, entry, call.cx.place, owners) {
        return Decision::Wait(WaitReason::NotEligible);
    }
    let Some(parsed) = entry.handlers.get("ask") else {
        return Decision::Wait(WaitReason::NoHandler);
    };
    let ok = parsed.handler == Handler::Relay
        && parsed.accepts.iter().any(|k| k == "ask")
        && caller_reaches_room(call, owners, cache, entry.room)
        && cache.has_post_power(call, ask.turn.addressed_to[0]);
    if !ok {
        return Decision::Wait(WaitReason::NotPermitted);
    }
    Decision::Route {
        room: entry.room,
        lead: entry.lead,
        handler: Handler::Relay,
    }
}

struct BoundRequests<'a> {
    entry: &'a ParsedEntry,
    owners: &'a [Id],
    cache: PermCache,
    job_ends: JobEndIndex<'a>,
    answers: BTreeMap<Id, Vec<RequestAnswer>>,
}

impl BoundRequests<'_> {
    fn person_handler_permitted(&mut self, call: &Call<'_>, receiver: Id) -> bool {
        if receiver == self.entry.lead {
            return false;
        }
        let in_room = self.owners.contains(&receiver)
            || self.cache.room_has_member(call, self.entry.room, receiver);
        in_room && self.cache.has_post_power(call, receiver)
    }

    fn closed(&mut self, call: &Call<'_>, request: &Request) -> bool {
        if !request.eligible_at(call.cx.place) {
            return false;
        }
        if request.kind == "job" {
            return self.job_ends.is_closed(&request.note);
        }
        let Some(ParsedHandler {
            handler: Handler::Person(receiver),
            ..
        }) = self.entry.handlers.get(request.kind)
        else {
            return false;
        };
        let receiver = *receiver;
        self.person_handler_permitted(call, receiver)
            && self.answers.get(&request.note.id).is_some_and(|answers| {
                answers
                    .iter()
                    .any(|answer| answer.closes(request, receiver))
            })
    }

    fn decision_if_open(
        &mut self,
        call: &Call<'_>,
        args: &PlaceAsksArgs,
        request: &Request,
    ) -> Option<Decision> {
        if self.closed(call, request) {
            return None;
        }
        let entry = self.entry;
        if args.room != Some(entry.room) {
            return Some(Decision::Wait(WaitReason::WrongRoom));
        }
        if request.note.writer != entry.lead || !request.eligible_at(call.cx.place) {
            return Some(Decision::Wait(WaitReason::NotEligible));
        }
        let kind = request.kind;
        let Some(parsed) = entry.handlers.get(kind) else {
            return Some(Decision::Wait(WaitReason::NoHandler));
        };
        let accepts = parsed.accepts.iter().any(|k| k == kind);
        let reaches = caller_reaches_room(call, self.owners, &mut self.cache, entry.room);
        let handler_ok = match &parsed.handler {
            Handler::Ticket => kind == "job",
            Handler::Person(receiver) => {
                PERSON_KINDS.contains(&kind) && self.person_handler_permitted(call, *receiver)
            }
            Handler::Relay => false,
        };
        if !accepts || !reaches || !handler_ok {
            return Some(Decision::Wait(WaitReason::NotPermitted));
        }
        Some(Decision::Route {
            room: entry.room,
            lead: entry.lead,
            handler: parsed.handler.clone(),
        })
    }
}

fn collect_bound(
    call: &Call<'_>,
    args: &PlaceAsksArgs,
    room: IndexedRoom,
    entry: &ParsedEntry,
    revision: Id,
) -> RoutedAsks {
    let owners = call.core.owners().unwrap_or_default();
    let mut cache = PermCache::default();
    let mut answers: BTreeMap<Id, Vec<RequestAnswer>> = BTreeMap::new();
    for ask in &room.asks {
        if let Some((id, answer)) = RequestAnswer::read(ask, entry.room, call.cx.place) {
            answers.entry(id).or_default().push(answer);
        }
    }
    let mut routed = Vec::new();
    for ask in open_asks(call, room.asks, |ask| {
        ask_closed_bound(ask, entry, call.cx.place, &owners)
    }) {
        let decision = decide_ask(call, args, &ask, entry, &owners, &mut cache);
        routed.push((ask_to_place_ask(ask), decision));
    }
    let mut bound = BoundRequests {
        entry,
        owners: &owners,
        cache,
        job_ends: JobEndIndex::build(&room.job_ends, entry.room, call.cx.place),
        answers,
    };
    for request in requests(call) {
        if let Some(decision) = bound.decision_if_open(call, args, &request) {
            routed.push((request.into_item(call), decision));
        }
    }
    sort_and_dedup_items(&mut routed, |(item, _)| item);
    let (items, decisions) = routed
        .into_iter()
        .map(|(item, decision)| {
            let decision = ItemDecision {
                id: item.id,
                revision: Some(revision),
                decision,
            };
            (item, decision)
        })
        .unzip();
    RoutedAsks { items, decisions }
}

type WholeMsg = (u32, Id, String, Option<End>);

struct WholeScan {
    turns: BTreeMap<Id, (Place, Turn)>,
    rooms: BTreeSet<Id>,
    answer_sources: BTreeMap<Id, BTreeSet<Id>>,
}

fn scan_turns_whole(call: &Call<'_>, args: &PlaceAsksArgs) -> WholeScan {
    let place = call.cx.place;
    let mut scan = WholeScan {
        turns: BTreeMap::new(),
        rooms: BTreeSet::new(),
        answer_sources: BTreeMap::new(),
    };
    let prefix = args.room.map(conversation_prefix).unwrap_or_default();
    for (key, row) in call.view.scan(&TABLE_TURN, &prefix) {
        if !row.place.is_inside(&place) {
            continue;
        }
        let (Some(id), Some((turn, _, _))) = (own_id(&key), turn_of(&row)) else {
            continue;
        };
        if args.room.is_some_and(|room| room != turn.room) {
            continue;
        }
        scan.rooms.insert(turn.room);
        if let Some(answered_msg) = turn.answers {
            scan.answer_sources
                .entry(answered_msg)
                .or_default()
                .insert(id);
        }
        scan.turns.insert(id, (row.place, turn));
    }
    scan
}

fn scan_messages_whole(
    call: &Call<'_>,
    scan: &mut WholeScan,
) -> (BTreeMap<Id, Vec<WholeMsg>>, BTreeMap<Id, Id>) {
    let mut messages: BTreeMap<Id, Vec<WholeMsg>> = BTreeMap::new();
    let mut request_answered = BTreeMap::new();
    for room in &scan.rooms {
        for (key, row) in call.view.scan(&TABLE_MESSAGE, &conversation_prefix(*room)) {
            let (Some(id), Some((message, text, _))) = (own_id(&key), message_of(&row)) else {
                continue;
            };
            if let Some(answered_msg) = message.answers {
                scan.answer_sources
                    .entry(answered_msg)
                    .or_default()
                    .insert(message.turn);
            }
            if message.order == 0
                && let Some((request, _)) = text.lines().next().and_then(request_answer)
                && let Some((_, turn)) = scan.turns.get(&message.turn)
            {
                request_answered.entry(request).or_insert(turn.author);
            }
            messages
                .entry(message.turn)
                .or_default()
                .push((message.order, id, text, message.end));
        }
    }
    for list in messages.values_mut() {
        list.sort_by_key(|(order, id, _, _)| (*order, *id));
    }
    (messages, request_answered)
}

/// The room turns read whole: every turn of the named room (or at the place) and every message of
/// their rooms, returning the same `IndexedRoom` structure as the indexed read.
fn asks_whole(call: &Call<'_>, args: &PlaceAsksArgs) -> (IndexedRoom, BTreeMap<Id, Id>) {
    let mut scan = scan_turns_whole(call, args);
    let (mut messages, request_answered) = scan_messages_whole(call, &mut scan);
    let ends: BTreeMap<Id, End> = scan
        .turns
        .iter()
        .map(|(tid, (_, turn))| {
            let end = messages
                .get(tid)
                .and_then(|list| list.last())
                .map_or(turn.end, |(_, _, _, e)| e.unwrap_or(End::Incomplete));
            (*tid, end)
        })
        .collect();
    let mut asks = Vec::new();
    let mut job_ends = Vec::new();
    for (id, (turn_place, turn)) in &scan.turns {
        let is_job_end = turn.mark == Some(TurnMark::JobEnd);
        let is_ask =
            !turn.addressed_to.is_empty() && turn.answers.is_none() && turn.asks_again.is_none();
        if !is_job_end && !is_ask {
            continue;
        }
        let msgs = messages.remove(id).unwrap_or_default();
        let effective_end = ends[id];
        if is_job_end {
            let first = msgs.iter().find(|(o, _, _, _)| *o == 0);
            job_ends.push(IndexedJobEnd {
                place: *turn_place,
                turn: turn.clone(),
                effective_end,
                requests: first
                    .map(|(_, _, text, _)| requests_named(text))
                    .unwrap_or_default(),
            });
        }
        if is_ask {
            let plain: Vec<(u32, Id, String)> =
                msgs.into_iter().map(|(o, mid, t, _)| (o, mid, t)).collect();
            let answered = plain
                .iter()
                .any(|(_, mid, _)| scan.answer_sources.contains_key(mid));
            let answers_from =
                whole_answering_turns(&plain, &scan.answer_sources, &scan.turns, &ends);
            asks.push(IndexedAsk {
                id: *id,
                place: *turn_place,
                turn: turn.clone(),
                effective_end,
                messages: plain,
                answers_from,
                answered,
            });
        }
    }
    (IndexedRoom { asks, job_ends }, request_answered)
}

fn whole_answering_turns(
    messages: &[(u32, Id, String)],
    answer_sources: &BTreeMap<Id, BTreeSet<Id>>,
    turns: &BTreeMap<Id, (Place, Turn)>,
    ends: &BTreeMap<Id, End>,
) -> Vec<AnsweringTurn> {
    let mut out = Vec::new();
    for (_, mid, _) in messages {
        let Some(turn_ids) = answer_sources.get(mid) else {
            continue;
        };
        for tid in turn_ids {
            let Some((tplace, t)) = turns.get(tid) else {
                continue;
            };
            out.push(AnsweringTurn {
                author: t.author,
                room: t.room,
                place: *tplace,
                mark: t.mark,
                addressed_to: t.addressed_to.clone(),
                effective_end: ends[tid],
                answers_message: *mid,
            });
        }
    }
    out
}

/// The room's head as a page of it reads it, inside the vault: for a writer whose Grant holds no `talk.read.room` (a
/// carrier's carried answer and its job's end, q102).
pub(crate) fn room_head(call: &Call<'_>, room: Id) -> Result<Option<Id>, Refusal> {
    kept::room_head(call, room)
}

/// The carrier signs a new turn for each answer, even when answering the same ask twice.
/// An ask's answer names its last message. A request is linked by the first line alone
/// (`tools/m3/company_asks.sh`).
pub(crate) fn carry(
    call: &Call<'_>,
    args: CarryArgs,
    ceilings: crate::turn_plan::Ceilings,
) -> Result<Ask, Refusal> {
    let place = call.cx.place;
    let mut found = None;
    let asked = call
        .view
        .get(&turn_row_key(args.room, args.ask))
        .filter(|row| row.place.is_inside(&place));
    if let Some((turn, _, _)) = asked.as_ref().and_then(turn_of) {
        if call
            .view
            .get(&super::choice::choice_key(args.room, args.ask))
            .is_some()
        {
            return Err(refuse(
                words::RELAY_DENIED,
                "a choice card cannot be settled by carry_answer".into(),
            ));
        }
        if turn.room == args.room
            && !turn.addressed_to.is_empty()
            && turn.answers.is_none()
            && turn.asks_again.is_none()
        {
            let mut last: Option<(u32, Id)> = None;
            let mut in_words = false;
            let mut prefix = conversation_prefix(args.room);
            prefix.extend_from_slice(&args.ask.to_stored());
            for (mkey, mrow) in call.view.scan(&TABLE_MESSAGE, &prefix) {
                let (Some(mid), Some((message, text, _))) = (own_id(&mkey), message_of(&mrow))
                else {
                    continue;
                };
                if message.turn != args.ask {
                    continue;
                }
                in_words |= !text.trim().is_empty();
                if last.is_none_or(|(order, _)| message.order >= order) {
                    last = Some((message.order, mid));
                }
            }
            // A turn of notes or files alone asked nothing that words can answer.
            if in_words {
                found = Some(("ask", turn.author, last.map(|(_, m)| m)));
            }
        }
    }
    if found.is_none() {
        let key = RowKey::by_id(TABLE_ENTITY, args.ask);
        if let Some(row) = call.core.memory().read_row(call.view, &key)
            && let Some(n) = noted(call, Seen { key, row })
            && n.tags.iter().any(|t| t == "request")
            && let Some(request) = Request::from_tagged_note(n)
        {
            found = Some((request.kind, request.note.writer, None));
        }
    }
    let Some((kind, asker, answers)) = found else {
        return Err(refuse(
            words::NOT_AN_ASK,
            format!(
                "{} is no ask and no request in this room at this place: a carried answer carries words on an ask, never a grant, a role, a permission, a consent or a Setting",
                args.ask.to_hex()
            ),
        ));
    };
    let prefix = if kind == "ask" {
        ASK_ANSWER
    } else {
        REQUEST_ANSWER
    };
    let first = format!(
        "{prefix}{} ({kind}{CARRIED}): {}",
        args.ask.to_hex(),
        one_line(&args.text, 120)
    );
    let head = room_head(call, args.room)?;
    let placing = TurnPlacing {
        room: args.room,
        thread: None,
        head,
        answers,
        addressed: vec![Addressed::Person(asker)],
        once_for: None,
        continues: None,
        regenerates: None,
        started_session: None,
    };
    let post = PostArgs {
        placing,
        parts: vec![PartArgs {
            text: format!("{first}\n\n{}", args.text),
            quote: None,
        }],
        end: End::Complete,
        level: None,
    };
    // Addressed to the ask's writer alone, with no read of the room's roster by the core (a carrier's Grant holds no
    // `memory.read`): see `Ask::Carry`.
    match Ask::post(call.cx, &post, ceilings, Some(TurnMark::Carried))? {
        Ask::Post { ask, .. } => Ok(Ask::Carry { ask, asker }),
        other => Ok(other),
    }
}

#[cfg(test)]
mod carry_tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn carrier_and_event_ids_accept_only_canonical_lowercase_hex(
            seed in any::<u64>(), raw in any::<[u8;16]>()
        ) {
            let carrier = Purpose::new("talk.carry_unit");
            let event = Purpose::new("talk.tool_event_unit");
            for id in [
                Id::of(carrier, &[b"alpha"]),
                Id::of(carrier, &[&seed.to_le_bytes()]),
                Id::of(event, &[b"occ", &raw]),
            ] {
                let hex = id.to_hex();
                prop_assert_eq!(parse_id_hex(&hex), Some(id));
                let upper = hex.to_ascii_uppercase();
                if upper != hex {
                    prop_assert_eq!(parse_id_hex(&upper), None);
                }
                for bad in [format!(" {hex}"), format!("{hex} "), hex[..64].into(), format!("00{}", &hex[2..])] {
                    prop_assert_eq!(parse_id_hex(&bad), None);
                }
            }
        }
    }
}
