//! A carrier's three verbs (row m3-carrier-reads-are-verbs-of-their-own): what is due at ONE company's place, its take,
//! and the place's open asks and requests, read INSIDE the vault, so a carrier's Grant holds these three powers and
//! no read of a room's page or a note's text. Every row is read through the act's view: a held row (a note for its
//! writer alone, a turn the caller is not shown) is given to no carrier, as to any other reader (q39).

#[path = "tool_event.rs"]
mod tool_event;
#[path = "wake_batch.rs"]
mod wake_batch;
mod wake_decision;

use super::kept::{
    self, AnsweringTurn, Ask, IndexedAsk, IndexedJobEnd, IndexedRoom, prefix_upper_bound,
};
use super::watch;
use super::{Call, done, refuse};
use crate::forms::{
    Addressed, CarryArgs, Decision, End, Handler, ItemDecision, PartArgs, PlaceAsk, PlaceAsksArgs,
    PostArgs, RoomAfter, RoutedAsks, Turn, TurnMark, TurnPlacing, WaitReason, WakeArgs, WakeClock,
    WakeLine, WakeMark, WakeMarkTail,
};
use crate::kept_forms::{
    conversation_prefix, conversation_row_key, message_of, own_id, turn_of, turn_row_key,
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
const SUPPORTED_KINDS: [&str; 6] = ["ask", "job", "fetch", "queue-order", "picture", "publish"];
const PERSON_KINDS: [&str; 4] = ["fetch", "queue-order", "picture", "publish"];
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
    pub(super) prior: CursorState,
    /// Planned cursor + tail produced by `RoomBatch::plan_take` for room-advancing commits.
    pub(super) planned: CursorState,
    pub(super) seen: usize,
    pub(super) page: usize,
    pub(super) evicted_pings: bool,
    pub(super) due: Option<String>,
    pub(super) took: Vec<Id>,
    pub(super) wake_due: Option<Id>,
    pub(super) watched: super::watch::Due,
    pub(super) answer: WakeLine,
    /// The room's turns wait for their burst to settle (`talk.wake.debounce_ms`): a take moves no point past them.
    pub(super) settling: bool,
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

    fn finish_take(
        mut self,
        call: &Call<'_>,
        args: &WakeArgs,
        reason: String,
        event: tool_event::Due,
    ) -> Result<(WakeLine, Batch), Refusal> {
        self.answer.line = self.control.told(format!("taken: {reason}"));
        self.answer.taken = true;
        self.answer.takes = self.mark.takes.checked_add(1).ok_or_else(|| {
            refuse(
                words::INPUT_UNREADABLE,
                "the wake's take count would overflow".into(),
            )
        })?;
        let batch = if let Some(found) = event.into_found() {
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
            self.took.extend(self.wake_due);
            self.took.truncate(64);
            let next = WakeMark {
                read_on: self.planned.read_on,
                wake: self.wake_due.or(self.mark.wake),
                took: self.took,
                by: call.cx.actor.id,
                at: call.cx.at,
                takes: self.answer.takes,
            };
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
    let configured = configured_carry(call.cx.settings.get(&keys::CARRY));
    let (room_data, unconf_answered) = read_room_turns(call, &args, configured.is_some());
    let Some(effective_val) = configured else {
        let mut items = collect_unconfigured(call, room_data.asks, &unconf_answered);
        sort_and_dedup_items(&mut items, |item| item);
        return Ok(done(
            &RoutedAsks {
                items,
                decisions: Vec::new(),
            },
            Batch::new(),
        ));
    };
    let rule = resolve_carry_rule(call, effective_val);
    let mut routed = collect_configured(call, &args, room_data, &unconf_answered, &rule);
    sort_and_dedup_items(&mut routed, |(item, _)| item);
    let (items, decisions): (Vec<PlaceAsk>, Vec<ItemDecision>) = routed.into_iter().unzip();
    Ok(done(&RoutedAsks { items, decisions }, Batch::new()))
}

fn configured_carry(value: Option<&Value>) -> Option<&Value> {
    match value {
        None => None,
        Some(Value::Map(m)) if m.is_empty() => None,
        Some(v) => Some(v),
    }
}

fn read_room_turns(
    call: &Call<'_>,
    args: &PlaceAsksArgs,
    detailed: bool,
) -> (IndexedRoom, BTreeMap<String, Id>) {
    if let Some(indexed) = args
        .room
        .and_then(|room| kept::asks_by_index(call, room, detailed))
    {
        let answered = request_answers_from_asks(&indexed.asks);
        return (indexed, answered);
    }
    asks_whole(call, args)
}

fn request_answers_from_asks(asks: &[IndexedAsk]) -> BTreeMap<String, Id> {
    let mut out = BTreeMap::new();
    for ask in asks {
        let first = first_line_of(&ask.messages);
        if let Some(rest) = first.and_then(|l| l.strip_prefix("answer to request ")) {
            let named = rest.split(' ').next().unwrap_or_default().to_string();
            out.entry(named).or_insert(ask.turn.author);
        }
    }
    out
}

fn first_line_of(messages: &[(u32, Id, String)]) -> Option<&str> {
    messages
        .iter()
        .find(|(order, _, _)| *order == 0)
        .and_then(|(_, _, text)| text.lines().next())
}

fn is_answer_prefixed(first: Option<&str>) -> bool {
    first.is_some_and(|l| l.starts_with("answer to request ") || l.starts_with("answer to ask "))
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

fn request_text(call: &Call<'_>, note: &Noted) -> String {
    match call
        .core
        .memory()
        .read_document(call.view, EntityId(note.id))
    {
        Some(doc) if !doc.is_empty() => doc,
        _ => note
            .title
            .split_once(": ")
            .map_or(note.title.as_str(), |(_, rest)| rest)
            .to_string(),
    }
}

fn request_kinds(note: &Noted) -> Vec<&str> {
    let mut kinds = Vec::new();
    for tag in &note.tags {
        if let Some(k) = tag.strip_prefix("request-")
            && REQUEST_KINDS.contains(&k)
            && !kinds.contains(&k)
        {
            kinds.push(k);
        }
    }
    kinds
}

fn room_has_choices(call: &Call<'_>, room: Id, cache: &mut BTreeMap<Id, bool>) -> bool {
    *cache.entry(room).or_insert_with(|| {
        let prefix = conversation_prefix(room);
        let end = prefix_upper_bound(&prefix);
        !call
            .view
            .scan_range(&kinds::CHOICE, &prefix, end.as_deref(), 1)
            .is_empty()
    })
}

fn collect_unconfigured(
    call: &Call<'_>,
    asks: Vec<IndexedAsk>,
    request_answered: &BTreeMap<String, Id>,
) -> Vec<PlaceAsk> {
    let mut items = Vec::new();
    let mut has_choices = BTreeMap::new();
    for ask in asks {
        if ask.turn.mark.is_some() || ask.answered {
            continue;
        }
        let first = first_line_of(&ask.messages);
        let is_choice = room_has_choices(call, ask.turn.room, &mut has_choices)
            && call
                .view
                .get(&super::choice::choice_key(ask.turn.room, ask.id))
                .is_some();
        if (!is_choice && is_answer_prefixed(first))
            || (is_choice
                && call
                    .view
                    .get(&super::choice::choice_winner_key(ask.turn.room, ask.id))
                    .is_some())
        {
            continue;
        }
        items.push(ask_to_place_ask(ask));
    }
    for note in tagged(call, "request", true, &mut 0) {
        let kinds = request_kinds(&note);
        let Some(&kind) = kinds.first() else {
            continue;
        };
        if request_answered
            .get(&note.id.to_hex())
            .is_some_and(|by| *by != note.writer)
        {
            continue;
        }
        let text = request_text(call, &note);
        items.push(PlaceAsk {
            id: note.id,
            kind: kind.to_string(),
            at: note.written,
            asker: note.writer,
            text,
            messages: Vec::new(),
        });
    }
    items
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

struct RequestAnswerTurn {
    room: Id,
    place: Place,
    author: Id,
    mark: Option<TurnMark>,
    addressed_to: Vec<Id>,
    effective_end: End,
    first_line: String,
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

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

pub(super) fn parse_id_hex(s: &str) -> Option<Id> {
    if s.len() != 66 {
        return None;
    }
    let mut bytes = [0u8; 33];
    for (i, slot) in bytes.iter_mut().enumerate() {
        let hi = hex_nibble(s.as_bytes()[i * 2])?;
        let lo = hex_nibble(s.as_bytes()[i * 2 + 1])?;
        *slot = (hi << 4) | lo;
    }
    let id = Id::from_stored(&bytes)?;
    (id.to_hex() == s).then_some(id)
}

fn parse_accepts(list: &[Value]) -> Option<Vec<String>> {
    let mut out = Vec::with_capacity(list.len());
    let mut seen = BTreeSet::new();
    for val in list {
        let kind = val.as_text()?;
        if !SUPPORTED_KINDS.contains(&kind) || !seen.insert(kind) {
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
        if !SUPPORTED_KINDS.contains(&kind_key.as_str()) {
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

fn person_handler_permitted(
    call: &Call<'_>,
    owners: &[Id],
    cache: &mut PermCache,
    room: Id,
    lead: Id,
    receiver: Id,
) -> bool {
    if receiver == lead {
        return false;
    }
    let in_room = owners.contains(&receiver) || cache.room_has_member(call, room, receiver);
    in_room && cache.has_post_power(call, receiver)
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
        && !ask.messages.is_empty()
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

#[cfg(test)]
fn is_bound_request_answer(first_line: &str, note_id: Id, kind: &str) -> bool {
    let prefix = format!("answer to request {} ({kind}): ", note_id.to_hex());
    first_line
        .strip_prefix(&prefix)
        .is_some_and(|rest| !rest.trim().is_empty())
}

#[cfg(test)]
fn contains_hex_token(text: &str, hex: &str) -> bool {
    let bytes = text.as_bytes();
    let mut start = 0;
    while let Some(pos) = text[start..].find(hex) {
        let abs = start + pos;
        let end = abs + hex.len();
        let before_ok = abs == 0 || !bytes[abs - 1].is_ascii_hexdigit();
        let after_ok = end == bytes.len() || !bytes[end].is_ascii_hexdigit();
        if before_ok && after_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

/// The requests the first line of a job's end names. A line `answer to request <id> (job): <words>` names that one and
/// no other; any other line names each id that stands alone in it.
pub(super) fn requests_named(text: &str) -> Vec<Id> {
    let first = text.lines().next().unwrap_or_default();
    let Some(rest) = first.strip_prefix("answer to request ") else {
        let words = first.split(|c: char| !c.is_ascii_hexdigit());
        return words.filter_map(parse_id_hex).collect();
    };
    rest.split_once(" (job): ")
        .filter(|(_, words)| !words.trim().is_empty())
        .and_then(|(id, _)| parse_id_hex(id))
        .into_iter()
        .collect()
}

/// Pre-indexed `TurnMark::JobEnd` turns for one room & place, replacing O(R × J) scans and
/// per-pair `to_hex`/`format!` allocations with O(log J) lookups: each under the session it ends
/// and under each request its first line names.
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

/// Pre-indexed `"answer to request ..."` turns for one room & place, keyed by 66-hex note id.
struct RequestAnswerIndex<'a> {
    by_hex: BTreeMap<&'a str, Vec<(&'a RequestAnswerTurn, &'a str)>>,
}

impl<'a> RequestAnswerIndex<'a> {
    fn build(answers: &'a [RequestAnswerTurn], room: Id, place: Place) -> Self {
        let mut by_hex: BTreeMap<&'a str, Vec<(&'a RequestAnswerTurn, &'a str)>> = BTreeMap::new();
        for ans in answers {
            if ans.room != room
                || ans.place != place
                || ans.effective_end != End::Complete
                || ans.mark == Some(TurnMark::JobEnd)
            {
                continue;
            }
            let Some(rest) = ans.first_line.strip_prefix("answer to request ") else {
                continue;
            };
            if let Some((hex, tail)) = rest.split_once(' ')
                && hex.len() == 66
            {
                by_hex.entry(hex).or_default().push((ans, tail));
            }
        }
        Self { by_hex }
    }

    fn is_closed(&self, note: &Noted, kind: &str, receiver: Id) -> bool {
        if self.by_hex.is_empty() {
            return false;
        }
        let hex = note.id.to_hex();
        let Some(list) = self.by_hex.get(hex.as_str()) else {
            return false;
        };
        list.iter().any(|(ans, tail)| {
            ans.addressed_to == [note.writer]
                && match ans.mark {
                    None | Some(TurnMark::HostEnded) => {
                        ans.author == receiver
                            && tail
                                .strip_prefix('(')
                                .and_then(|s| s.strip_prefix(kind))
                                .and_then(|s| s.strip_prefix("): "))
                                .is_some_and(|rest| !rest.trim().is_empty())
                    }
                    Some(TurnMark::Carried) => {
                        ans.author != note.writer
                            && tail
                                .strip_prefix('(')
                                .and_then(|s| s.strip_prefix(kind))
                                .is_some_and(|s| {
                                    s.starts_with(", carried, not signed by the Owner): ")
                                })
                    }
                    Some(TurnMark::JobEnd) => false,
                }
        })
    }
}

fn extract_request_answer_turns(asks: &[IndexedAsk]) -> Vec<RequestAnswerTurn> {
    let mut out = Vec::new();
    for ask in asks {
        let Some(first) = first_line_of(&ask.messages) else {
            continue;
        };
        if first.starts_with("answer to request ") {
            out.push(RequestAnswerTurn {
                room: ask.turn.room,
                place: ask.place,
                author: ask.turn.author,
                mark: ask.turn.mark,
                addressed_to: ask.turn.addressed_to.clone(),
                effective_end: ask.effective_end,
                first_line: first.to_string(),
            });
        }
    }
    out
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

#[allow(clippy::too_many_arguments)]
fn decide_request(
    call: &Call<'_>,
    args: &PlaceAsksArgs,
    note: &Noted,
    kind: &str,
    ambiguous: bool,
    entry: &ParsedEntry,
    owners: &[Id],
    cache: &mut PermCache,
) -> Decision {
    if args.room != Some(entry.room) {
        return Decision::Wait(WaitReason::WrongRoom);
    }
    if note.writer != entry.lead
        || note.kind != NOTE_KINDS[0]
        || note.place != call.cx.place
        || ambiguous
    {
        return Decision::Wait(WaitReason::NotEligible);
    }
    let Some(parsed) = entry.handlers.get(kind) else {
        return Decision::Wait(WaitReason::NoHandler);
    };
    let accepts = parsed.accepts.iter().any(|k| k == kind);
    let reaches = caller_reaches_room(call, owners, cache, entry.room);
    let handler_ok = match &parsed.handler {
        Handler::Ticket => kind == "job",
        Handler::Person(receiver) => {
            PERSON_KINDS.contains(&kind)
                && person_handler_permitted(call, owners, cache, entry.room, entry.lead, *receiver)
        }
        Handler::Relay => false,
    };
    if !accepts || !reaches || !handler_ok {
        return Decision::Wait(WaitReason::NotPermitted);
    }
    Decision::Route {
        room: entry.room,
        lead: entry.lead,
        handler: parsed.handler.clone(),
    }
}

fn collect_configured(
    call: &Call<'_>,
    args: &PlaceAsksArgs,
    room_data: IndexedRoom,
    unconf_answered: &BTreeMap<String, Id>,
    rule: &CarryRule,
) -> Vec<(PlaceAsk, ItemDecision)> {
    let (revision, entry) = match rule {
        CarryRule::Valid { revision, entry } => (*revision, entry),
        CarryRule::NoRule => {
            return wait_all_unconfigured(
                call,
                room_data.asks,
                unconf_answered,
                None,
                WaitReason::NoRule,
            );
        }
        CarryRule::Invalid { revision } => {
            return wait_all_unconfigured(
                call,
                room_data.asks,
                unconf_answered,
                *revision,
                WaitReason::InvalidRule,
            );
        }
    };
    let owners = call.core.owners().unwrap_or_default();
    let mut cache = PermCache::default();
    let req_answers = extract_request_answer_turns(&room_data.asks);
    let mut has_choices = BTreeMap::new();
    let mut out = Vec::new();
    for ask in room_data.asks {
        if ask.turn.mark.is_some() {
            continue;
        }
        let first = first_line_of(&ask.messages);
        let is_choice = room_has_choices(call, ask.turn.room, &mut has_choices)
            && call
                .view
                .get(&super::choice::choice_key(ask.turn.room, ask.id))
                .is_some();
        if !is_choice && is_answer_prefixed(first) {
            continue;
        }
        if ask_closed_bound(&ask, entry, call.cx.place, &owners)
            || (is_choice
                && call
                    .view
                    .get(&super::choice::choice_winner_key(ask.turn.room, ask.id))
                    .is_some())
        {
            continue;
        }
        let decision = decide_ask(call, args, &ask, entry, &owners, &mut cache);
        let item = ask_to_place_ask(ask);
        let id = item.id;
        out.push((
            item,
            ItemDecision {
                id,
                revision: Some(revision),
                decision,
            },
        ));
    }
    let job_index = JobEndIndex::build(&room_data.job_ends, entry.room, call.cx.place);
    let answer_index = RequestAnswerIndex::build(&req_answers, entry.room, call.cx.place);
    let closure = RequestClosure {
        entry,
        job_ends: &job_index,
        req_answers: &answer_index,
        owners: &owners,
    };
    for note in tagged(call, "request", true, &mut 0) {
        let kinds = request_kinds(&note);
        let Some(&kind) = kinds.first() else {
            continue;
        };
        let ambiguous = kinds.len() > 1;
        if request_closed_under_entry(call, &note, kind, ambiguous, &closure, &mut cache) {
            continue;
        }
        let decision = decide_request(
            call, args, &note, kind, ambiguous, entry, &owners, &mut cache,
        );
        let item = PlaceAsk {
            id: note.id,
            kind: kind.to_string(),
            at: note.written,
            asker: note.writer,
            text: request_text(call, &note),
            messages: Vec::new(),
        };
        out.push((
            item,
            ItemDecision {
                id: note.id,
                revision: Some(revision),
                decision,
            },
        ));
    }
    out
}

fn wait_all_unconfigured(
    call: &Call<'_>,
    asks: Vec<IndexedAsk>,
    unconf_answered: &BTreeMap<String, Id>,
    revision: Option<Id>,
    reason: WaitReason,
) -> Vec<(PlaceAsk, ItemDecision)> {
    collect_unconfigured(call, asks, unconf_answered)
        .into_iter()
        .map(|item| {
            let dec = ItemDecision {
                id: item.id,
                revision,
                decision: Decision::Wait(reason.clone()),
            };
            (item, dec)
        })
        .collect()
}

struct RequestClosure<'a, 'b> {
    entry: &'a ParsedEntry,
    job_ends: &'b JobEndIndex<'a>,
    req_answers: &'b RequestAnswerIndex<'a>,
    owners: &'a [Id],
}

fn request_closed_under_entry(
    call: &Call<'_>,
    note: &Noted,
    kind: &str,
    ambiguous: bool,
    closure: &RequestClosure<'_, '_>,
    cache: &mut PermCache,
) -> bool {
    if ambiguous || note.kind != NOTE_KINDS[0] || note.place != call.cx.place {
        return false;
    }
    if kind == "job" {
        return closure.job_ends.is_closed(note);
    }
    let Some(ParsedHandler {
        handler: Handler::Person(receiver),
        ..
    }) = closure.entry.handlers.get(kind)
    else {
        return false;
    };
    if !person_handler_permitted(
        call,
        closure.owners,
        cache,
        closure.entry.room,
        closure.entry.lead,
        *receiver,
    ) {
        return false;
    }
    closure.req_answers.is_closed(note, kind, *receiver)
}

type WholeMsg = (u32, Id, String, Option<End>);

struct WholeScan {
    turns: BTreeMap<Id, (Place, Turn)>,
    rooms: BTreeSet<Id>,
    answer_sources: BTreeMap<Id, BTreeSet<Id>>,
    any_answered: BTreeSet<Id>,
}

fn scan_turns_whole(call: &Call<'_>, args: &PlaceAsksArgs) -> WholeScan {
    let place = call.cx.place;
    let mut scan = WholeScan {
        turns: BTreeMap::new(),
        rooms: BTreeSet::new(),
        answer_sources: BTreeMap::new(),
        any_answered: BTreeSet::new(),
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
            scan.any_answered.insert(answered_msg);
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
) -> (BTreeMap<Id, Vec<WholeMsg>>, BTreeMap<String, Id>) {
    let mut messages: BTreeMap<Id, Vec<WholeMsg>> = BTreeMap::new();
    let mut request_answered: BTreeMap<String, Id> = BTreeMap::new();
    for room in &scan.rooms {
        for (key, row) in call.view.scan(&TABLE_MESSAGE, &conversation_prefix(*room)) {
            let (Some(id), Some((message, text, _))) = (own_id(&key), message_of(&row)) else {
                continue;
            };
            if let Some(answered_msg) = message.answers {
                scan.any_answered.insert(answered_msg);
                scan.answer_sources
                    .entry(answered_msg)
                    .or_default()
                    .insert(message.turn);
            }
            if message.order == 0
                && let Some(rest) = text
                    .lines()
                    .next()
                    .and_then(|l| l.strip_prefix("answer to request "))
                && let Some((_, turn)) = scan.turns.get(&message.turn)
            {
                let named = rest.split(' ').next().unwrap_or_default().to_string();
                request_answered.entry(named).or_insert(turn.author);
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
fn asks_whole(call: &Call<'_>, args: &PlaceAsksArgs) -> (IndexedRoom, BTreeMap<String, Id>) {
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
                .any(|(_, mid, _)| scan.any_answered.contains(mid));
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

/// `talk.turn.carry_answer` (q84; row m3-carried-answer-on-one-ask): the Owner's answer on ONE ask or request at the
/// act's ONE place, CARRIED: a turn of the carrier's own (its key signs it), marked `TurnMark::Carried`, addressed to
/// who asked, its first line "answer to <ask|request> <id> (<kind>, carried, not signed by the Owner): ..." as
/// tools/m3/company_asks.sh answer writes it. An ask's answer names the ask's last message. The ask is looked up
/// through the act's view, so a held ask the carrier is not shown is no ask to it (q39). It is a new turn each time:
/// a second answer on the same ask is a new carried row, never an edit.
pub(crate) fn carry(
    call: &Call<'_>,
    args: CarryArgs,
    ceilings: crate::turn_plan::Ceilings,
) -> Result<Ask, Refusal> {
    let place = call.cx.place;
    let mut found: Option<(String, Id, Option<Id>)> = None; // kind, asker, the message an answer names
    // The ask by its key in the room (row m3-asks-read-flat-in-old-vault: one read, not a scan of every turn), and its
    // messages by the turn's own prefix, not every message of the room.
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
            let mut prefix = conversation_prefix(args.room);
            prefix.extend_from_slice(&args.ask.to_stored());
            for (mkey, mrow) in call.view.scan(&TABLE_MESSAGE, &prefix) {
                let (Some(mid), Some((message, _, _))) = (own_id(&mkey), message_of(&mrow)) else {
                    continue;
                };
                if message.turn == args.ask && last.is_none_or(|(order, _)| message.order >= order)
                {
                    last = Some((message.order, mid));
                }
            }
            found = Some(("ask".into(), turn.author, last.map(|(_, m)| m)));
        }
    }
    if found.is_none() {
        let key = RowKey::by_id(TABLE_ENTITY, args.ask);
        if let Some(row) = call.core.memory().read_row(call.view, &key)
            && let Some(n) = noted(call, Seen { key, row })
            && n.tags.iter().any(|t| t == "request")
            && let Some(kind) = n
                .tags
                .iter()
                .filter_map(|t| t.strip_prefix("request-"))
                .find(|k| REQUEST_KINDS.contains(k))
        {
            found = Some((kind.to_string(), n.writer, None));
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
    let what = if kind == "ask" { "ask" } else { "request" };
    let first = format!(
        "answer to {what} {} ({kind}, carried, not signed by the Owner): {}",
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

    const P: Purpose = Purpose::new("talk.carry_unit");

    fn tid(tag: &[u8]) -> Id {
        Id::of(P, &[tag])
    }

    fn handler_map(via: &str, accepts: &[&str], to: Option<Id>) -> Value {
        let mut m = BTreeMap::new();
        m.insert("via".into(), Value::Text(via.into()));
        m.insert(
            "accepts".into(),
            Value::List(accepts.iter().map(|s| Value::Text((*s).into())).collect()),
        );
        if let Some(id) = to {
            m.insert("to".into(), Value::Text(id.to_hex()));
        }
        Value::Map(m)
    }

    fn entry_map(room: Id, lead: Id, handlers: BTreeMap<String, Value>) -> Value {
        let mut m = BTreeMap::new();
        m.insert("room".into(), Value::Text(room.to_hex()));
        m.insert("lead".into(), Value::Text(lead.to_hex()));
        m.insert("handlers".into(), Value::Map(handlers));
        Value::Map(m)
    }

    #[test]
    fn parse_id_hex_requires_canonical_lowercase_66_hex() {
        let id = tid(b"alpha");
        let hex = id.to_hex();
        assert_eq!(parse_id_hex(&hex), Some(id));
        assert_eq!(parse_id_hex(&hex.to_uppercase()), None);
        assert_eq!(parse_id_hex(&format!(" {hex}")), None);
        assert_eq!(parse_id_hex(&format!("{hex} ")), None);
        assert_eq!(parse_id_hex(&hex[..64]), None);
        assert_eq!(parse_id_hex(&format!("00{}", &hex[2..])), None);
    }

    #[test]
    fn parse_entry_enforces_exact_grammar_and_handler_types() {
        let (room, lead, worker) = (tid(b"room"), tid(b"lead"), tid(b"worker"));
        let mut handlers = BTreeMap::new();
        handlers.insert("ask".into(), handler_map("relay", &["ask"], None));
        handlers.insert("job".into(), handler_map("ticket", &["job"], None));
        handlers.insert(
            "fetch".into(),
            handler_map("person", &["fetch", "picture"], Some(worker)),
        );
        let parsed = parse_entry(&entry_map(room, lead, handlers.clone())).expect("valid entry");
        assert_eq!((parsed.room, parsed.lead), (room, lead));
        assert_eq!(parsed.handlers["ask"].handler, Handler::Relay);
        assert_eq!(parsed.handlers["job"].handler, Handler::Ticket);
        assert_eq!(parsed.handlers["fetch"].handler, Handler::Person(worker));

        // Extra field on entry rejected.
        let Value::Map(mut bad_entry) = entry_map(room, lead, handlers.clone()) else {
            panic!("entry_map builds a map");
        };
        bad_entry.insert("url".into(), Value::Text("https://example.invalid".into()));
        assert!(parse_entry(&Value::Map(bad_entry)).is_none());

        // Relay with `to` or non-ask, ticket with ask, person without `to` or with ask/job.
        for (k, v) in [
            ("ask", handler_map("relay", &["ask"], Some(worker))),
            ("ask", handler_map("relay", &["ask", "job"], None)),
            ("job", handler_map("relay", &["job"], None)),
            ("job", handler_map("ticket", &["job"], Some(worker))),
            ("ask", handler_map("ticket", &["ask"], None)),
            ("fetch", handler_map("person", &["fetch"], None)),
            (
                "fetch",
                handler_map("person", &["fetch", "ask"], Some(worker)),
            ),
            (
                "fetch",
                handler_map("person", &["fetch", "job"], Some(worker)),
            ),
            ("fetch", handler_map("person", &["picture"], Some(worker))),
            (
                "fetch",
                handler_map("person", &["fetch", "fetch"], Some(worker)),
            ),
            ("unknown", handler_map("person", &["fetch"], Some(worker))),
            ("fetch", handler_map("shell", &["fetch"], None)),
        ] {
            let mut h = BTreeMap::new();
            h.insert(k.into(), v);
            assert!(
                parse_entry(&entry_map(room, lead, h)).is_none(),
                "must reject {k}"
            );
        }
    }

    #[test]
    fn bound_request_answer_and_job_end_matching_are_strict() {
        let req = tid(b"req");
        let other = tid(b"other");
        let hex = req.to_hex();
        let ok = format!("answer to request {hex} (fetch): done");
        let empty = format!("answer to request {hex} (fetch):   ");
        let bad_kind = format!("answer to request {hex} (picture): done");
        let carried = format!("answer to request {hex} (fetch, carried): done");
        let bad_id = format!("answer to request {} (fetch): done", other.to_hex());
        assert!(is_bound_request_answer(&ok, req, "fetch"));
        assert!(!is_bound_request_answer(&empty, req, "fetch"));
        assert!(!is_bound_request_answer(&bad_kind, req, "fetch"));
        assert!(!is_bound_request_answer(&carried, req, "fetch"));
        assert!(!is_bound_request_answer(&bad_id, req, "fetch"));

        assert!(contains_hex_token(&format!("job end {hex}: ok"), &hex));
        assert!(!contains_hex_token(&format!("job end {hex}a: ok"), &hex));
        assert!(!contains_hex_token(&format!("job end a{hex}: ok"), &hex));
    }

    proptest! {
        #[test]
        fn parse_id_hex_roundtrips_every_id_and_rejects_uppercase(seed in any::<u64>()) {
            let id = Id::of(P, &[&seed.to_le_bytes()]);
            let hex = id.to_hex();
            prop_assert_eq!(parse_id_hex(&hex), Some(id));
            let upper = hex.to_uppercase();
            if upper != hex {
                prop_assert_eq!(parse_id_hex(&upper), None);
            }
        }
    }
}
