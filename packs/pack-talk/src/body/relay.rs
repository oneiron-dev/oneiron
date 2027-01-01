//! Relay binding and Owner-addressed mail export (`talk.relay.bind`, `talk.relay.read`).
//!
//! Authority, Grant standing, exact reach, giver identity, active membership, and commit pinning
//! are enforced by the Gate commit guard (`core-gate`) and checked defensively here. Reads never
//! consume or mutate rows and emit opaque, binding-scoped continuations and end-only marks.

use super::{Call, choice, done, refuse};
use crate::forms::{
    End, RelayBindInput, RelayBindOutput, RelayItem, RelayRead, RelayReadArgs, Turn,
};
use crate::kept_forms::{
    conversation_of, conversation_prefix_of, message_of, own_id, turn_of_in, turn_row_key_in,
};
use crate::{keys, kinds, turn_plan, verbs, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::room_binding::binding_row_key;
pub(crate) use core_pack_api::room_binding::{
    Ceiling, RoomBinding as RelayBinding, RoomBindingRow as BindingRow, Watermark,
};
use core_pack_api::rows::conversation::{ConversationId, TABLE_MESSAGE, TABLE_TURN, TurnId};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// What the Owner is told of a ceiling below the band every addressed turn is stored at today.
const LOW_CEILING_NOTICE: &str = "Below Sensitive the phone shows nothing today: \
                                  addressed turns are stored at Sensitive or higher.";

fn ceiling_notice(ceiling: Ceiling) -> Option<String> {
    (ceiling.band() < level::SENSITIVE).then(|| LOW_CEILING_NOTICE.into())
}

/// Uniform refusal word for scope misses and unknown targets alike.
pub(crate) const RELAY_DENIED: Name = crate::words::RELAY_DENIED;
const RELAY_DENIED_WHY: &str = "relay access denied";

const PURPOSE_BINDING: Purpose = Purpose::new("talk.relay.binding");
const PURPOSE_TOKEN_TAG: Purpose = Purpose::new("talk.relay.token.tag");
const PURPOSE_TOKEN_MASK: Purpose = Purpose::new("talk.relay.token.mask");
const CONVERSATION_PURPOSE: Name = Name::new("talk.conversation");

const TOKEN_VERSION: u8 = 1;
const TOKEN_KIND_MARK: u8 = 1;
const TOKEN_KIND_PAGE: u8 = 2;

pub(crate) fn denied() -> Refusal {
    Refusal::new(RELAY_DENIED, RELAY_DENIED_WHY)
}

#[derive(Clone, Copy)]
struct RelayScope {
    place: Place,
    room: Id,
    conv: ConversationId,
    lead: Id,
    giver: Id,
    ceiling: Ceiling,
}

fn scope_of(row: &BindingRow) -> RelayScope {
    RelayScope {
        place: row.binding.place,
        room: row.binding.room,
        conv: conversation_of(row.binding.room),
        lead: row.binding.lead,
        giver: row.binding.giver,
        ceiling: row.ceiling,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct MarkPayload {
    binding: Id,
    room: Id,
    watermark: Watermark,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct PagePayload {
    binding: Id,
    room: Id,
    text_floor: Watermark,
    high_water: Watermark,
    cursor_at: Moment,
    cursor_turn: Id,
}

struct MsgEntry {
    order: u32,
    id: Id,
    text: String,
    level: u8,
    place: Place,
    has_readers: bool,
    answers: Option<Id>,
    end: Option<End>,
}

impl MsgEntry {
    fn read(id: Id, row: &Row) -> Option<(Id, Self)> {
        let (msg, text, level) = message_of(row)?;
        Some((
            msg.turn,
            Self {
                order: msg.order,
                id,
                text,
                level,
                place: row.place,
                has_readers: row.readers.is_some(),
                answers: msg.answers,
                end: msg.end,
            },
        ))
    }
}

struct TurnEntry {
    id: Id,
    turn: Turn,
    msgs: Vec<MsgEntry>,
}

/// Key of one binding row, hung under the room's conversation so it goes with the conversation's
/// erase.
pub(crate) fn binding_key(room: Id, binding: Id) -> RowKey {
    binding_row_key(kinds::RELAY_BINDING, &CONVERSATION_PURPOSE, room, binding)
}

/// Dispatches `talk.relay.bind` and `talk.relay.read`, or returns `no_entry` for any other verb.
pub(crate) fn dispatch(call: &Call<'_>, name: &Name, input: &[u8]) -> Result<Answer, Refusal> {
    if name == &verbs::RELAY_BIND {
        let raw = call.body.raw_args(name, call.cx, input)?;
        bind(call, &raw)
    } else if name == &verbs::RELAY_READ {
        let raw = call.body.raw_args(name, call.cx, input)?;
        read(call, &raw)
    } else {
        Err(super::no_entry(name))
    }
}

/// `talk.relay.bind`: records one binding row under the room's conversation at its exact place.
pub(crate) fn bind(call: &Call<'_>, raw_args: &[u8]) -> Result<Answer, Refusal> {
    let Ok((args, [])) = postcard::take_from_bytes::<RelayBindInput>(raw_args) else {
        return Err(denied());
    };
    let ceiling = match args.ceiling {
        Some(band) => Ceiling::try_from(band).map_err(|_| denied())?,
        None => Ceiling::default(),
    };
    let giver = verify_bind_caller(call, &args)?;
    let scope = RelayScope {
        place: call.cx.place,
        room: args.room,
        conv: conversation_of(args.room),
        lead: args.lead,
        giver,
        ceiling,
    };
    let bound_watermark = bind_watermark(call, &scope);
    let binding_id = Id::of(
        PURPOSE_BINDING,
        &[
            &call.cx.act.to_stored(),
            &args.grant.to_stored(),
            &args.room.to_stored(),
            &args.lead.to_stored(),
            args.route.as_bytes(),
        ],
    );
    let stored = BindingRow {
        binding: RelayBinding {
            binding: binding_id,
            grant: args.grant,
            place: call.cx.place,
            room: args.room,
            lead: args.lead,
            giver,
            route: args.route,
            bound_watermark,
        },
        ceiling,
    };
    let key = binding_key(args.room, binding_id);
    let body = stored.encode();
    let batch = Batch::new()
        .expect(key.clone(), Expected::Absent)
        .put(Draft::new(key, kinds::RELAY_BINDING, call.cx.place, body));
    Ok(done(
        &RelayBindOutput {
            binding: binding_id,
            notice: ceiling_notice(ceiling),
        },
        batch,
    ))
}

fn verify_bind_caller(call: &Call<'_>, args: &RelayBindInput) -> Result<Id, Refusal> {
    if call.core.called_by_a_body()
        || call.core.carry_session().is_some()
        || call.cx.for_whom != call.cx.actor
        || args.route.trim().is_empty()
    {
        return Err(denied());
    }
    let Some(giver) = call.cx.actor.person_id() else {
        return Err(denied());
    };
    let is_owner = call
        .core
        .owners()
        .is_ok_and(|owners| owners.contains(&giver));
    if !is_owner || args.lead == giver {
        return Err(denied());
    }
    if !call.core.room_has_member(args.room, args.lead)
        || !call.core.room_has_member(args.room, giver)
    {
        return Err(denied());
    }
    Ok(giver)
}

enum Mail {
    Reply,
    Ask,
}

impl TurnEntry {
    /// The same envelope must be visible on bind, read and press, with or without an index.
    fn candidate(scope: &RelayScope, id: Id, row: &Row) -> Option<Self> {
        if row.place != scope.place || row.readers.is_some() {
            return None;
        }
        let (turn, _, level) = turn_of_in(row, scope.room, scope.conv)?;
        (turn.room == scope.room
            && turn.thread.is_none()
            && turn.author == scope.lead
            && turn.addressed_to.as_slice() == [scope.giver]
            && turn.asks_again.is_none()
            && turn.mark.is_none()
            && scope.ceiling.admits(level))
        .then_some(Self {
            id,
            turn,
            msgs: Vec::new(),
        })
    }

    fn with_messages(mut self, call: &Call<'_>, conv: ConversationId) -> Self {
        self.msgs = super::kept::turn_message_rows(call, conv, self.id)
            .into_iter()
            .filter_map(|(mid, row)| {
                let (turn, msg) = MsgEntry::read(mid, &row)?;
                (turn == self.id).then_some(msg)
            })
            .collect();
        self
    }

    fn eligible(&mut self, call: &Call<'_>, scope: &RelayScope) -> Option<Mail> {
        self.msgs.sort_by_key(|m| (m.order, m.id));
        let last = self.msgs.last()?;
        if last.end.unwrap_or(self.turn.end) != End::Complete {
            return None;
        }
        // A hidden middle part leaves an order gap. A hidden last part is
        // detectable only through the persisted tail.
        let mut next = 0u64;
        for msg in &self.msgs {
            let order = u64::from(msg.order);
            if msg.place != scope.place
                || msg.has_readers
                || !scope.ceiling.admits(msg.level)
                || order > next
            {
                return None;
            }
            next = order + 1;
        }
        if let Some(tail) = call.view.get(&turn_plan::tail_key(scope.room, self.id))
            && tail.read::<u32>()? > last.order
        {
            return None;
        }
        if self.turn.answers.is_some() || self.msgs.iter().any(|m| m.answers.is_some()) {
            Some(Mail::Reply)
        } else {
            Some(Mail::Ask)
        }
    }

    fn text(&self) -> String {
        self.msgs.iter().map(|m| m.text.as_str()).collect()
    }
}

fn load_candidate_turn(call: &Call<'_>, scope: &RelayScope, tid: Id) -> Option<TurnEntry> {
    let row = call.view.get(&turn_row_key_in(scope.conv, tid))?;
    Some(TurnEntry::candidate(scope, tid, &row)?.with_messages(call, scope.conv))
}

fn indexed_turns_since<'a>(
    view: &'a dyn View,
    prefix: &'a [u8],
    at: Moment,
) -> impl Iterator<Item = (Moment, Id)> + 'a {
    const WINDOW: usize = 64;
    let end = super::kept::prefix_upper_bound(prefix);
    let mut cursor = Some([prefix, &at.0.to_be_bytes()].concat());
    std::iter::from_fn(move || {
        let rows = view.scan_range(
            &kinds::ROOM_BY_PLACE,
            &cursor.take()?,
            end.as_deref(),
            WINDOW,
        );
        if rows.len() == WINDOW {
            cursor = rows.last().map(|(key, _)| [key.as_slice(), &[0]].concat());
        }
        Some(rows)
    })
    .flatten()
    .filter_map(|(key, _)| super::kept::of_oldest_suffix(key.get(prefix.len()..)?))
}

fn bind_watermark(call: &Call<'_>, scope: &RelayScope) -> Watermark {
    let mut at = call.cx.at;
    let mut at_ids = BTreeSet::new();
    let mut consider = |at: &mut Moment, mut entry: TurnEntry| {
        if entry.turn.at >= *at
            && let Some(Mail::Reply) = entry.eligible(call, scope)
        {
            if entry.turn.at > *at {
                *at = entry.turn.at;
                at_ids.clear();
            }
            at_ids.insert(entry.id);
        }
    };
    if let Some(prefix) = super::kept::place_oldest_prefix(call, scope.room, scope.place) {
        for (time, id) in indexed_turns_since(call.view, &prefix, at) {
            if time >= at
                && let Some(entry) = load_candidate_turn(call, scope, id)
            {
                consider(&mut at, entry);
            }
        }
    } else {
        let prefix = conversation_prefix_of(scope.conv);
        for (key, row) in call.view.scan(&TABLE_TURN, &prefix) {
            if row.place != scope.place || row.readers.is_some() {
                continue;
            }
            // Avoid decoding the text of historical or unaddressed turns.
            let (Some(id), Some(kept)) = (own_id(&key), super::kept::turn_kept(&row)) else {
                continue;
            };
            if kept.room == scope.room
                && kept.addressed_to.as_slice() == [scope.giver]
                && kept.asks_again.is_none()
                && kept.mark.is_none()
                && row
                    .field_in_form::<Moment>("at")
                    .is_ok_and(|time| time >= at)
                && let Some(entry) = TurnEntry::candidate(scope, id, &row)
            {
                consider(&mut at, entry.with_messages(call, scope.conv));
            }
        }
    }
    Watermark {
        at,
        at_ids: at_ids.into_iter().collect(),
    }
}

/// `talk.relay.read`: reads Owner-addressed mail from the bound lead without consumption.
pub(crate) fn read(call: &Call<'_>, raw_args: &[u8]) -> Result<Answer, Refusal> {
    let Ok((args, [])) = postcard::take_from_bytes::<RelayReadArgs>(raw_args) else {
        return Err(denied());
    };
    let bound = load_verified_binding(call, args.room, args.binding)?;
    let binding = &bound.binding;
    let rows_limit = call
        .body
        .page_rows(call.cx, args.rows, &keys::READ_ROOM_PAGE_MAX)
        .map_err(|_| denied())?;
    let (mark_tok, page_tok) = decode_tokens(&args, binding)?;
    if super::carrier::wake_is_paused(call) {
        return Ok(done(
            &RelayRead {
                items: Vec::new(),
                next: None,
                mark: args.after,
                line: Some("paused".into()),
            },
            Batch::new(),
        ));
    }
    let (text_floor, high_water, cursor, eligible) =
        resolve_page_items(call, &bound, mark_tok, page_tok);
    let page = build_page(
        binding,
        eligible,
        &text_floor,
        &high_water,
        cursor,
        rows_limit,
    )?;
    Ok(done(&page, Batch::new()))
}

pub(super) fn load_verified_binding(
    call: &Call<'_>,
    room: Id,
    binding_id: Id,
) -> Result<BindingRow, Refusal> {
    if call.core.called_by_a_body()
        || call.core.carry_session().is_some()
        || call.cx.for_whom != call.cx.actor
    {
        return Err(denied());
    }
    let Some(relay) = call.cx.actor.person_id() else {
        return Err(denied());
    };
    if call
        .core
        .owners()
        .is_ok_and(|owners| owners.contains(&relay))
    {
        return Err(denied());
    }
    let key = binding_key(room, binding_id);
    let Some(row) = call.view.get(&key) else {
        return Err(denied());
    };
    if row.kind != kinds::RELAY_BINDING || row.place != call.cx.place {
        return Err(denied());
    }
    let Some(bound) = BindingRow::decode(&row.body) else {
        return Err(denied());
    };
    let binding = &bound.binding;
    if binding.binding != binding_id
        || binding.room != room
        || binding.place != call.cx.place
        || binding.lead == relay
        || binding.giver == relay
        || binding.lead == binding.giver
        || !binding.bound_watermark.is_canonical()
    {
        return Err(denied());
    }
    if !call.core.room_has_member(binding.room, relay)
        || !call.core.room_has_member(binding.room, binding.lead)
        || !call.core.room_has_member(binding.room, binding.giver)
    {
        return Err(denied());
    }
    Ok(bound)
}

fn decode_tokens(
    args: &RelayReadArgs,
    binding: &RelayBinding,
) -> Result<(Option<MarkPayload>, Option<PagePayload>), Refusal> {
    let mark = match args.after.as_deref() {
        Some(tok) => {
            let payload: MarkPayload = decode_token(tok, TOKEN_KIND_MARK, binding)?;
            if payload.binding != binding.binding
                || payload.room != binding.room
                || !payload.watermark.is_canonical()
            {
                return Err(denied());
            }
            Some(payload)
        }
        None => None,
    };
    let page = match args.page.as_deref() {
        Some(tok) => {
            let payload: PagePayload = decode_token(tok, TOKEN_KIND_PAGE, binding)?;
            if payload.binding != binding.binding
                || payload.room != binding.room
                || !payload.text_floor.is_canonical()
                || !payload.high_water.is_canonical()
            {
                return Err(denied());
            }
            if let Some(m) = &mark
                && m.watermark != payload.text_floor
            {
                return Err(denied());
            }
            Some(payload)
        }
        None => None,
    };
    Ok((mark, page))
}

fn select_eligible_scanned(
    call: &Call<'_>,
    bound: &BindingRow,
    text_floor: &Watermark,
    high_water: Option<&Watermark>,
) -> Vec<(Moment, Id, RelayItem)> {
    let scope = scope_of(bound);
    let room = scope.room;
    let prefix = conversation_prefix_of(scope.conv);
    let mut answered = BTreeSet::new();
    let mut asks_again_turns = BTreeSet::new();
    let mut candidates = BTreeMap::new();
    for (tkey, trow) in call.view.scan(&TABLE_TURN, &prefix) {
        let (Some(tid), Some(kept)) = (own_id(&tkey), super::kept::turn_kept(&trow)) else {
            continue;
        };
        if kept.room != room {
            continue;
        }
        if kept.asks_again.is_some() {
            asks_again_turns.insert(tid);
            continue;
        }
        answered.extend(kept.answers);
        if trow.place == scope.place
            && trow.readers.is_none()
            && kept.addressed_to.as_slice() == [scope.giver]
            && kept.mark.is_none()
            && let Some(entry) = TurnEntry::candidate(&scope, tid, &trow)
        {
            candidates.insert(tid, entry);
        }
    }

    for (mkey, mrow) in call.view.scan(&TABLE_MESSAGE, &prefix) {
        let Some(mid) = own_id(&mkey) else {
            continue;
        };
        let turn_id = (mkey.len() == 99)
            .then(|| Id::from_stored(&mkey[33..66]))
            .flatten()
            .or_else(|| mrow.field_in_form::<TurnId>("turn").ok().map(|t| t.0));
        if turn_id.is_some_and(|tid| candidates.contains_key(&tid)) {
            let Some((turn, msg)) = MsgEntry::read(mid, &mrow) else {
                continue;
            };
            if !asks_again_turns.contains(&turn) {
                answered.extend(msg.answers);
            }
            if let Some(entry) = candidates.get_mut(&turn) {
                entry.msgs.push(msg);
            }
        } else if let Some(mk) = super::kept::message_kept(&mrow)
            && mk.answers.is_some()
            && !turn_id.is_some_and(|t| asks_again_turns.contains(&t))
        {
            answered.extend(mk.answers);
        }
    }
    let has_choices = !candidates.is_empty() && choice::room_has_choices(call, scope.conv);
    let mut items = Vec::new();
    for mut entry in candidates.into_values() {
        let (at, id) = (entry.turn.at, entry.id);
        if high_water.is_some_and(|hw| !hw.is_at_or_before(at, id)) {
            continue;
        }
        let Some(kind) = entry.eligible(call, &scope) else {
            continue;
        };
        if let Mail::Reply = kind {
            if bound.binding.bound_watermark.is_strictly_after(at, id)
                && text_floor.is_strictly_after(at, id)
            {
                items.push((
                    at,
                    id,
                    RelayItem::Text {
                        turn: id,
                        text: entry.text(),
                    },
                ));
            }
        } else if let Some(item) = open_ask(call, &scope, &entry, has_choices, |id| {
            answered.contains(&id)
        }) {
            items.push((at, id, item));
        }
    }
    items.sort_by_key(|(at, id, _)| (*at, *id));
    items
}

fn select_eligible_indexed(
    call: &Call<'_>,
    bound: &BindingRow,
    text_floor: &Watermark,
    high_water: Option<&Watermark>,
) -> Option<Vec<(Moment, Id, RelayItem)>> {
    let binding = &bound.binding;
    let oldest_prefix = super::kept::place_oldest_prefix(call, binding.room, binding.place)?;
    let scope = scope_of(bound);
    let ask_ids = super::kept::relay_ask_candidates(call, scope.room, scope.conv)?;
    let mut items = Vec::new();

    // Only linked replies expire at the floor. Open asks and cards can predate the binding.
    let floor_at = binding.bound_watermark.at.max(text_floor.at);
    for (at, tid) in indexed_turns_since(call.view, &oldest_prefix, floor_at) {
        if high_water.is_some_and(|hw| at > hw.at) {
            break;
        }
        if !binding.bound_watermark.is_strictly_after(at, tid)
            || !text_floor.is_strictly_after(at, tid)
            || high_water.is_some_and(|hw| !hw.is_at_or_before(at, tid))
        {
            continue;
        }
        if let Some(mut entry) = load_candidate_turn(call, &scope, tid)
            && let Some(Mail::Reply) = entry.eligible(call, &scope)
        {
            items.push((
                entry.turn.at,
                tid,
                RelayItem::Text {
                    turn: tid,
                    text: entry.text(),
                },
            ));
        }
    }

    let has_choices = !ask_ids.is_empty() && choice::room_has_choices(call, scope.conv);
    for tid in ask_ids {
        let Some(mut entry) = load_candidate_turn(call, &scope, tid) else {
            continue;
        };
        if high_water.is_some_and(|hw| !hw.is_at_or_before(entry.turn.at, tid)) {
            continue;
        }
        if let Some(Mail::Ask) = entry.eligible(call, &scope)
            && let Some(item) = open_ask(call, &scope, &entry, has_choices, |id| {
                super::kept::relay_message_answered(call, scope.room, scope.conv, id)
            })
        {
            items.push((entry.turn.at, tid, item));
        }
    }
    items.sort_by_key(|(at, id, _)| (*at, *id));
    Some(items)
}

/// What a page of the mail is cut from: the floor of its texts, its high-water mark, the item it goes on after, and
/// the eligible items in order.
type PageItems = (
    Watermark,
    Watermark,
    Option<(Moment, Id)>,
    Vec<(Moment, Id, RelayItem)>,
);

fn resolve_page_items(
    call: &Call<'_>,
    bound: &BindingRow,
    mark_tok: Option<MarkPayload>,
    page_tok: Option<PagePayload>,
) -> PageItems {
    let select = |floor: &Watermark, high: Option<&Watermark>| {
        select_eligible_indexed(call, bound, floor, high)
            .unwrap_or_else(|| select_eligible_scanned(call, bound, floor, high))
    };
    if let Some(p) = page_tok {
        let eligible = select(&p.text_floor, Some(&p.high_water));
        return (
            p.text_floor,
            p.high_water,
            Some((p.cursor_at, p.cursor_turn)),
            eligible,
        );
    }
    let text_floor = mark_tok
        .map(|m| m.watermark)
        .unwrap_or_else(|| bound.binding.bound_watermark.clone());
    let eligible = select(&text_floor, None);
    let high_water =
        watermark_from_eligible(&eligible, &text_floor, &bound.binding.bound_watermark);
    (text_floor, high_water, None, eligible)
}

/// Computes the canonical high-water mark strictly from eligible items, `text_floor`, and
/// `bound_watermark` so excluded turns and tied timestamps never alter observable cursors.
fn watermark_from_eligible(
    eligible: &[(Moment, Id, RelayItem)],
    text_floor: &Watermark,
    bound_watermark: &Watermark,
) -> Watermark {
    let mut max_at = text_floor.at.max(bound_watermark.at);
    for (at, _, _) in eligible {
        if *at > max_at {
            max_at = *at;
        }
    }
    let mut at_ids: Vec<Id> = eligible
        .iter()
        .filter(|(at, _, _)| *at == max_at)
        .map(|(_, id, _)| *id)
        .collect();
    if text_floor.at == max_at {
        at_ids.extend_from_slice(&text_floor.at_ids);
    }
    if bound_watermark.at == max_at {
        at_ids.extend_from_slice(&bound_watermark.at_ids);
    }
    at_ids.sort();
    at_ids.dedup();
    Watermark { at: max_at, at_ids }
}

/// An open choice as a press read it. `as_read` pins the rows it was judged by: a press lands only
/// where each of them still stands at its commit.
pub(super) struct OpenChoice {
    pub(super) stored: choice::StoredChoice,
    pub(super) last_msg: Id,
    pub(super) as_read: Batch,
}

/// Verifies that `ask_turn` is a visible, in-band choice card from `binding.lead` to
/// `binding.giver` in `binding.room` (matching `talk.relay.read` visibility and band rules),
/// and has not yet been settled. Ineligible, above-ceiling, sealed, foreign, or non-card targets
/// return `relay.denied` without disclosing details; an already-settled eligible choice returns
/// `relay.closed`.
pub(super) fn eligible_choice_for_press(
    call: &Call<'_>,
    bound: &BindingRow,
    ask_turn: Id,
) -> Result<OpenChoice, Refusal> {
    let binding = &bound.binding;
    let scope = scope_of(bound);
    let turn_key = turn_row_key_in(scope.conv, ask_turn);
    let trow = call.view.get(&turn_key).ok_or_else(denied)?;
    let mut entry = TurnEntry::candidate(&scope, ask_turn, &trow).ok_or_else(denied)?;
    let prefix = turn_key.key.clone();
    let mut as_read = Batch::new().expect(turn_key, Expected::Version(trow.version()));
    for (key, row) in call.view.scan(&TABLE_MESSAGE, &prefix) {
        if let Some(id) = own_id(&key)
            && let Some((turn, msg)) = MsgEntry::read(id, &row)
            && turn == ask_turn
        {
            as_read = as_read.expect(
                RowKey::new(TABLE_MESSAGE, key),
                Expected::Version(row.version()),
            );
            entry.msgs.push(msg);
        }
    }
    let Some(Mail::Ask) = entry.eligible(call, &scope) else {
        return Err(denied());
    };
    let card_key = choice::choice_key(binding.room, ask_turn);
    let choice_row = call.view.get(&card_key).ok_or_else(denied)?;
    let stored = visible_choice(&scope, &choice_row).ok_or_else(denied)?;
    if call
        .view
        .get(&choice::choice_winner_key(binding.room, ask_turn))
        .is_some()
    {
        return Err(refuse(
            words::RELAY_CLOSED,
            "choice is already closed".into(),
        ));
    }
    let last_msg = entry.msgs.last().ok_or_else(denied)?.id;
    Ok(OpenChoice {
        stored,
        last_msg,
        as_read: as_read.expect(card_key, Expected::Version(choice_row.version())),
    })
}

fn visible_choice(scope: &RelayScope, row: &Row) -> Option<choice::StoredChoice> {
    if row.place != scope.place || row.readers.is_some() {
        return None;
    }
    let stored: choice::StoredChoice = row.read_in_form().ok()?;
    (stored.owner == scope.giver).then_some(stored)
}

pub(super) fn is_unlinked_answer_header(text: &str) -> bool {
    text.starts_with("answer to ask ") || text.starts_with("answer to request ")
}

fn open_ask(
    call: &Call<'_>,
    scope: &RelayScope,
    entry: &TurnEntry,
    has_choices: bool,
    answered: impl Fn(Id) -> bool,
) -> Option<RelayItem> {
    let turn = entry.id;
    let item =
        if has_choices && let Some(row) = call.view.get(&choice::choice_key(scope.room, turn)) {
            let stored = visible_choice(scope, &row)?;
            if call
                .view
                .get(&choice::choice_winner_key(scope.room, turn))
                .is_some()
            {
                return None;
            }
            RelayItem::Choice {
                turn,
                what: stored.what,
                options: stored.options,
                rec: stored.rec,
            }
        } else {
            let text = entry.text();
            if is_unlinked_answer_header(&text) {
                return None;
            }
            RelayItem::Ask { turn, text }
        };
    (!entry.msgs.iter().any(|m| answered(m.id))).then_some(item)
}

fn build_page(
    binding: &RelayBinding,
    eligible: Vec<(Moment, Id, RelayItem)>,
    text_floor: &Watermark,
    high_water: &Watermark,
    cursor: Option<(Moment, Id)>,
    rows_limit: usize,
) -> Result<RelayRead, Refusal> {
    let start = cursor.map_or(0, |after| {
        eligible.partition_point(|(at, id, _)| (*at, *id) <= after)
    });
    let remaining = &eligible[start..];
    let (next, mark) = if remaining.len() > rows_limit {
        let slice = &remaining[..rows_limit];
        let (cursor_at, cursor_turn, _) = slice.last().ok_or_else(denied)?;
        let next = encode_token(
            TOKEN_KIND_PAGE,
            binding,
            &PagePayload {
                binding: binding.binding,
                room: binding.room,
                text_floor: text_floor.clone(),
                high_water: high_water.clone(),
                cursor_at: *cursor_at,
                cursor_turn: *cursor_turn,
            },
        )?;
        (Some(next), None)
    } else {
        let mark = encode_token(
            TOKEN_KIND_MARK,
            binding,
            &MarkPayload {
                binding: binding.binding,
                room: binding.room,
                watermark: high_water.clone(),
            },
        )?;
        (None, Some(mark))
    };
    Ok(RelayRead {
        items: eligible
            .into_iter()
            .skip(start)
            .take(rows_limit)
            .map(|(_, _, item)| item)
            .collect(),
        next,
        mark,
        line: None,
    })
}

fn token_tag(kind: u8, binding: &RelayBinding, payload: &[u8]) -> Id {
    Id::of(
        PURPOSE_TOKEN_TAG,
        &[
            &binding.binding.to_stored(),
            &binding.grant.to_stored(),
            &binding.room.to_stored(),
            &[kind],
            payload,
        ],
    )
}

fn xor_mask(binding: &RelayBinding, tag: Id, bytes: &mut [u8]) {
    let b = binding.binding.to_stored();
    let g = binding.grant.to_stored();
    let r = binding.room.to_stored();
    let t = tag.to_stored();
    for (block_idx, chunk) in bytes.chunks_mut(32).enumerate() {
        let counter = (block_idx as u32).to_le_bytes();
        let keystream = Id::of(PURPOSE_TOKEN_MASK, &[&b, &g, &r, &t, &counter]).to_stored();
        for (dst, &k) in chunk.iter_mut().zip(&keystream[1..]) {
            *dst ^= k;
        }
    }
}

fn encode_token<T: Serialize>(
    kind: u8,
    binding: &RelayBinding,
    value: &T,
) -> Result<String, Refusal> {
    let mut payload = postcard::to_allocvec(value).map_err(|_| denied())?;
    let tag = token_tag(kind, binding, &payload);
    xor_mask(binding, tag, &mut payload);
    let mut out = Vec::with_capacity(2 + 33 + payload.len());
    out.push(TOKEN_VERSION);
    out.push(kind);
    out.extend_from_slice(&tag.to_stored());
    out.extend_from_slice(&payload);
    Ok(hex::encode(&out))
}

fn decode_token<T: for<'de> Deserialize<'de>>(
    token: &str,
    expected_kind: u8,
    binding: &RelayBinding,
) -> Result<T, Refusal> {
    let raw = hex::decode_vec(token).ok_or_else(denied)?;
    if raw.len() < 35 || raw[0] != TOKEN_VERSION || raw[1] != expected_kind {
        return Err(denied());
    }
    let tag = Id::from_stored(&raw[2..35]).ok_or_else(denied)?;
    let mut payload = raw[35..].to_vec();
    xor_mask(binding, tag, &mut payload);
    if token_tag(expected_kind, binding, &payload) != tag {
        return Err(denied());
    }
    let (decoded, rest) = postcard::take_from_bytes(&payload).map_err(|_| denied())?;
    if !rest.is_empty() {
        return Err(denied());
    }
    Ok(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use proptest::prelude::*;

    const TEST: Purpose = Purpose::new("talk.relay_unit_test");

    fn tid(n: u64) -> Id {
        Id::of(TEST, &[&n.to_be_bytes()])
    }

    fn sample_binding(seed: u64) -> RelayBinding {
        RelayBinding {
            binding: tid(100 + seed),
            grant: tid(200 + seed),
            place: Place::whole_world(tid(300 + seed)),
            room: tid(400 + seed),
            lead: tid(500 + seed),
            giver: tid(600 + seed),
            route: format!("route-{seed}"),
            bound_watermark: Watermark {
                at: Moment(1_000),
                at_ids: Vec::new(),
            },
        }
    }

    proptest! {
        #[test]
        fn opaque_tokens_are_binding_scoped_tamper_evident_and_hide_raw_ids(
            s1 in 1u64..50,
            s2 in 51u64..100,
            at in 1u64..100_000,
            turn_seed in 1000u64..2000,
            flip_pos in 0usize..200,
        ) {
            let b1 = sample_binding(s1);
            let b2 = sample_binding(s2);
            let turn = tid(turn_seed);
            let wm = Watermark { at: Moment(at), at_ids: vec![turn] };
            let mark_payload = MarkPayload {
                binding: b1.binding,
                room: b1.room,
                watermark: wm.clone(),
            };
            let mark = encode_token(TOKEN_KIND_MARK, &b1, &mark_payload).expect("encode mark");
            // Never leaks raw turn id hex.
            prop_assert!(!mark.contains(&turn.to_hex()));
            // Round-trips under owning binding.
            let back: MarkPayload = decode_token(&mark, TOKEN_KIND_MARK, &b1).expect("decode mark");
            prop_assert_eq!(back, mark_payload);
            // Rejected under another binding or wrong token kind.
            prop_assert!(decode_token::<MarkPayload>(&mark, TOKEN_KIND_MARK, &b2).is_err());
            prop_assert!(decode_token::<PagePayload>(&mark, TOKEN_KIND_PAGE, &b1).is_err());
            // Any flipped nibble fails verification.
            let mut bytes = mark.into_bytes();
            let idx = flip_pos % bytes.len();
            bytes[idx] = if bytes[idx] == b'0' { b'1' } else { b'0' };
            let tampered = String::from_utf8(bytes).unwrap();
            prop_assert!(decode_token::<MarkPayload>(&tampered, TOKEN_KIND_MARK, &b1).is_err());
        }

        #[test]
        fn unlinked_answer_headers_are_detected_and_ordinary_lines_are_preserved(
            prefix_kind in 0u8..2,
            tail in "[a-z0-9 -]{0,40}",
            rest in "\\PC{0,40}",
        ) {
            let prefix = if prefix_kind == 0 { "answer to ask " } else { "answer to request " };
            let header_text = format!("{prefix}{tail}\n{rest}");
            prop_assert!(is_unlinked_answer_header(&header_text));
            let ordinary = format!("question: {tail}\n{prefix}{tail}");
            prop_assert!(!is_unlinked_answer_header(&ordinary));
        }

        #[test]
        fn eligible_watermark_is_canonical_monotonic_and_covers_all_eligible_items(
            bound_at in 0u64..50,
            floor_at in 0u64..50,
            bound_seeds in prop::collection::vec(0u64..16, 0..4),
            floor_seeds in prop::collection::vec(0u64..16, 0..4),
            eligible_pairs in prop::collection::vec((0u64..80, 100u64..200), 0..10),
            rows_limit in 1usize..5,
        ) {
            let mut b_ids: Vec<Id> = bound_seeds.into_iter().map(tid).collect();
            b_ids.sort();
            b_ids.dedup();
            let bound = Watermark { at: Moment(bound_at), at_ids: b_ids };
            let mut f_ids: Vec<Id> = floor_seeds.into_iter().map(tid).collect();
            f_ids.sort();
            f_ids.dedup();
            let floor = Watermark { at: Moment(floor_at), at_ids: f_ids };
            let mut items: Vec<(Moment, Id, RelayItem)> = eligible_pairs
                .into_iter()
                .map(|(at, seed)| {
                    let id = tid(seed);
                    (Moment(at), id, RelayItem::Ask { turn: id, text: "ask".into() })
                })
                .collect();
            items.sort_by_key(|(at, id, _)| (*at, *id));
            items.dedup_by_key(|(at, id, _)| (*at, *id));

            let hw = watermark_from_eligible(&items, &floor, &bound);
            prop_assert!(hw.is_canonical());
            for (at, id, _) in &items {
                prop_assert!(hw.is_at_or_before(*at, *id));
            }
            for id in &floor.at_ids {
                prop_assert!(hw.is_at_or_before(floor.at, *id));
            }
            for id in &bound.at_ids {
                prop_assert!(hw.is_at_or_before(bound.at, *id));
            }

            // Empty eligible set never advances watermark beyond floor/bound.
            if items.is_empty() && floor.at >= bound.at && bound.at_ids.iter().all(|id| floor.is_at_or_before(bound.at, *id)) {
                prop_assert_eq!(&hw, &floor);
            }

            // Determinism: building a page from the same eligible slice yields exact same cursors.
            let mut binding = sample_binding(1);
            binding.bound_watermark = bound;
            let p1 = build_page(&binding, items.clone(), &floor, &hw, None, rows_limit).expect("p1");
            let p2 = build_page(&binding, items, &floor, &hw, None, rows_limit).expect("p2");
            prop_assert_eq!(p1.next, p2.next);
            prop_assert_eq!(p1.mark, p2.mark);
        }
    }
}
