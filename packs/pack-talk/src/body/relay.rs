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
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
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

struct TurnEntry {
    id: Id,
    turn: Turn,
    level: u8,
    place: Place,
    has_readers: bool,
    msgs: Vec<MsgEntry>,
}

struct RoomSnapshot {
    turns: Vec<TurnEntry>,
    answered: BTreeSet<Id>,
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

fn turn_metadata_eligible(scope: &RelayScope, t: &Turn, level: u8) -> bool {
    t.room == scope.room
        && t.thread.is_none()
        && t.author == scope.lead
        && t.addressed_to.as_slice() == [scope.giver]
        && t.asks_again.is_none()
        && t.mark.is_none()
        && scope.ceiling.admits(level)
}

fn load_turn_messages(call: &Call<'_>, conv: ConversationId, tid: Id) -> Vec<MsgEntry> {
    let mut msgs: Vec<MsgEntry> = super::kept::turn_message_rows(call, conv, tid)
        .into_iter()
        .filter_map(|(mid, mrow)| {
            let (msg, text, msg_level) = message_of(&mrow)?;
            (msg.turn == tid).then_some(MsgEntry {
                order: msg.order,
                id: mid,
                text,
                level: msg_level,
                place: mrow.place,
                has_readers: mrow.readers.is_some(),
                answers: msg.answers,
                end: msg.end,
            })
        })
        .collect();
    msgs.sort_by_key(|m| (m.order, m.id));
    msgs
}

fn load_candidate_turn(call: &Call<'_>, scope: &RelayScope, tid: Id) -> Option<TurnEntry> {
    let trow = call.view.get(&turn_row_key_in(scope.conv, tid))?;
    if trow.place != scope.place || trow.readers.is_some() {
        return None;
    }
    let (turn, _, turn_level) = turn_of_in(&trow, scope.room, scope.conv)?;
    if !turn_metadata_eligible(scope, &turn, turn_level) {
        return None;
    }
    let msgs = load_turn_messages(call, scope.conv, tid);
    Some(TurnEntry {
        id: tid,
        turn,
        level: turn_level,
        place: trow.place,
        has_readers: false,
        msgs,
    })
}

fn bind_watermark(call: &Call<'_>, scope: &RelayScope) -> Watermark {
    let mut max_at = call.cx.at;
    let mut eligible_replies: Vec<(Moment, Id)> = Vec::new();
    if let Some(prefix) = super::kept::place_oldest_prefix(call, scope.room, scope.place) {
        let end = super::kept::prefix_upper_bound(&prefix);
        let mut cursor = [prefix.as_slice(), &call.cx.at.0.to_be_bytes()].concat();
        loop {
            let rows = call
                .view
                .scan_range(&kinds::ROOM_BY_PLACE, &cursor, end.as_deref(), 64);
            let ended = rows.len() < 64;
            if let Some((last_key, _)) = rows.last() {
                cursor.clear();
                cursor.reserve(last_key.len() + 1);
                cursor.extend_from_slice(last_key);
                cursor.push(0);
            }
            for (key, _) in rows {
                let Some((at, tid)) = key
                    .get(prefix.len()..)
                    .and_then(super::kept::of_oldest_suffix)
                else {
                    continue;
                };
                if at < max_at {
                    continue;
                }
                let Some(entry) = load_candidate_turn(call, scope, tid) else {
                    continue;
                };
                if eligible_turn_text(call, scope, &entry)
                    .is_some_and(|(_, is_linked_reply)| is_linked_reply)
                {
                    if entry.turn.at > max_at {
                        max_at = entry.turn.at;
                    }
                    eligible_replies.push((entry.turn.at, entry.id));
                }
            }
            if ended {
                break;
            }
        }
    } else {
        let prefix = conversation_prefix_of(scope.conv);
        for (tkey, trow) in call.view.scan(&TABLE_TURN, &prefix) {
            if trow.place != scope.place || trow.readers.is_some() {
                continue;
            }
            let (Some(tid), Some(kept)) = (own_id(&tkey), super::kept::turn_kept(&trow)) else {
                continue;
            };
            if kept.room != scope.room
                || kept.addressed_to.as_slice() != [scope.giver]
                || kept.asks_again.is_some()
                || kept.mark.is_some()
            {
                continue;
            }
            let Ok(at) = trow.field_in_form::<Moment>("at") else {
                continue;
            };
            if at < max_at {
                continue;
            }
            let Some((turn, _, turn_level)) = turn_of_in(&trow, scope.room, scope.conv) else {
                continue;
            };
            if !turn_metadata_eligible(scope, &turn, turn_level) {
                continue;
            }
            let entry = TurnEntry {
                id: tid,
                turn,
                level: turn_level,
                place: trow.place,
                has_readers: false,
                msgs: load_turn_messages(call, scope.conv, tid),
            };
            if eligible_turn_text(call, scope, &entry)
                .is_some_and(|(_, is_linked_reply)| is_linked_reply)
            {
                if entry.turn.at > max_at {
                    max_at = entry.turn.at;
                }
                eligible_replies.push((entry.turn.at, entry.id));
            }
        }
    }
    let mut at_ids: Vec<Id> = eligible_replies
        .into_iter()
        .filter(|(at, _)| *at == max_at)
        .map(|(_, id)| id)
        .collect();
    at_ids.sort();
    at_ids.dedup();
    Watermark { at: max_at, at_ids }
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

fn room_has_choices(call: &Call<'_>, conv: ConversationId) -> bool {
    let prefix = conversation_prefix_of(conv);
    let end = super::kept::prefix_upper_bound(&prefix);
    !call
        .view
        .scan_range(&kinds::CHOICE, &prefix, end.as_deref(), 1)
        .is_empty()
}

fn scan_room_mail(call: &Call<'_>, scope: &RelayScope) -> RoomSnapshot {
    let room = scope.room;
    let prefix = conversation_prefix_of(scope.conv);
    let mut answered = BTreeSet::new();
    let mut asks_again_turns = BTreeSet::new();
    let mut candidates: BTreeMap<Id, (Turn, u8, Place)> = BTreeMap::new();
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
            && let Some((turn, _, turn_level)) = turn_of_in(&trow, room, scope.conv)
            && turn_metadata_eligible(scope, &turn, turn_level)
        {
            candidates.insert(tid, (turn, turn_level, trow.place));
        }
    }

    let mut msgs_by_turn: BTreeMap<Id, Vec<MsgEntry>> = BTreeMap::new();
    for (mkey, mrow) in call.view.scan(&TABLE_MESSAGE, &prefix) {
        let Some(mid) = own_id(&mkey) else {
            continue;
        };
        let turn_id = (mkey.len() == 99)
            .then(|| Id::from_stored(&mkey[33..66]))
            .flatten()
            .or_else(|| mrow.field_in_form::<TurnId>("turn").ok().map(|t| t.0));
        if turn_id.is_some_and(|tid| candidates.contains_key(&tid)) {
            let Some((msg, text, msg_level)) = message_of(&mrow) else {
                continue;
            };
            if !asks_again_turns.contains(&msg.turn) {
                answered.extend(msg.answers);
            }
            msgs_by_turn.entry(msg.turn).or_default().push(MsgEntry {
                order: msg.order,
                id: mid,
                text,
                level: msg_level,
                place: mrow.place,
                has_readers: mrow.readers.is_some(),
                answers: msg.answers,
                end: msg.end,
            });
        } else if let Some(mk) = super::kept::message_kept(&mrow)
            && mk.answers.is_some()
            && !turn_id.is_some_and(|t| asks_again_turns.contains(&t))
        {
            answered.extend(mk.answers);
        }
    }
    let mut turns = Vec::with_capacity(candidates.len());
    for (tid, (turn, level, place)) in candidates {
        let mut msgs = msgs_by_turn.remove(&tid).unwrap_or_default();
        msgs.sort_by_key(|m| (m.order, m.id));
        turns.push(TurnEntry {
            id: tid,
            turn,
            level,
            place,
            has_readers: false,
            msgs,
        });
    }
    RoomSnapshot { turns, answered }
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
    let answered =
        |m: &MsgEntry| super::kept::relay_message_answered(call, scope.room, scope.conv, m.id);
    let mut items: Vec<(Moment, Id, RelayItem)> = Vec::new();

    // Class A: linked replies (`RelayItem::Text`) in `[floor_at ..= high_water]` by time index.
    let floor_at = binding.bound_watermark.at.max(text_floor.at);
    let end = super::kept::prefix_upper_bound(&oldest_prefix);
    let mut cursor = [oldest_prefix.as_slice(), &floor_at.0.to_be_bytes()].concat();
    'replies: loop {
        let rows = call
            .view
            .scan_range(&kinds::ROOM_BY_PLACE, &cursor, end.as_deref(), 64);
        let ended = rows.len() < 64;
        if let Some((last_key, _)) = rows.last() {
            cursor.clear();
            cursor.reserve(last_key.len() + 1);
            cursor.extend_from_slice(last_key);
            cursor.push(0);
        }
        for (key, _) in rows {
            let Some((at, tid)) = key
                .get(oldest_prefix.len()..)
                .and_then(super::kept::of_oldest_suffix)
            else {
                continue;
            };
            if high_water.is_some_and(|hw| at > hw.at) {
                break 'replies;
            }
            if !binding.bound_watermark.is_strictly_after(at, tid)
                || !text_floor.is_strictly_after(at, tid)
                || high_water.is_some_and(|hw| !hw.is_at_or_before(at, tid))
            {
                continue;
            }
            let Some(entry) = load_candidate_turn(call, &scope, tid) else {
                continue;
            };
            if let Some((text, true)) = eligible_turn_text(call, &scope, &entry) {
                items.push((
                    entry.turn.at,
                    entry.id,
                    RelayItem::Text {
                        turn: entry.id,
                        text,
                    },
                ));
            }
        }
        if ended {
            break;
        }
    }

    // Class B: open asks and choices from `ROOM_INDEX /k/` + `CLOSED_ASK` recheck.
    let has_choices = !ask_ids.is_empty() && room_has_choices(call, scope.conv);
    for tid in ask_ids {
        let Some(entry) = load_candidate_turn(call, &scope, tid) else {
            continue;
        };
        if high_water.is_some_and(|hw| !hw.is_at_or_before(entry.turn.at, entry.id)) {
            continue;
        }
        let Some((text, is_linked_reply)) = eligible_turn_text(call, &scope, &entry) else {
            continue;
        };
        if is_linked_reply {
            continue;
        }
        if has_choices
            && let Some(choice_row) = call.view.get(&choice::choice_key(binding.room, entry.id))
        {
            if choice_row.place != binding.place || choice_row.readers.is_some() {
                continue;
            }
            let Ok(stored) = choice_row.read_in_form::<choice::StoredChoice>() else {
                continue;
            };
            if stored.owner != binding.giver {
                continue;
            }
            if call
                .view
                .get(&choice::choice_winner_key(binding.room, entry.id))
                .is_some()
                || entry.msgs.iter().any(answered)
            {
                continue;
            }
            items.push((
                entry.turn.at,
                entry.id,
                RelayItem::Choice {
                    turn: entry.id,
                    what: stored.what,
                    options: stored.options,
                    rec: stored.rec,
                },
            ));
            continue;
        }
        if is_unlinked_answer_header(&text) {
            continue;
        }
        if entry.msgs.iter().any(answered) {
            continue;
        }
        items.push((
            entry.turn.at,
            entry.id,
            RelayItem::Ask {
                turn: entry.id,
                text,
            },
        ));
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
    let scope = scope_of(bound);
    if let Some(p) = page_tok {
        let eligible = select_eligible_indexed(call, bound, &p.text_floor, Some(&p.high_water))
            .unwrap_or_else(|| {
                let snapshot = scan_room_mail(call, &scope);
                select_eligible_items(call, bound, &snapshot, &p.text_floor, Some(&p.high_water))
            });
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
    let eligible = select_eligible_indexed(call, bound, &text_floor, None).unwrap_or_else(|| {
        let snapshot = scan_room_mail(call, &scope);
        select_eligible_items(call, bound, &snapshot, &text_floor, None)
    });
    let high_water =
        watermark_from_eligible(&eligible, &text_floor, &bound.binding.bound_watermark);
    (text_floor, high_water, None, eligible)
}

fn effective_end(entry: &TurnEntry) -> End {
    entry
        .msgs
        .last()
        .and_then(|m| m.end)
        .unwrap_or(entry.turn.end)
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

fn is_unlinked_answer_header(text: &str) -> bool {
    text.lines().next().is_some_and(|line| {
        line.starts_with("answer to ask ") || line.starts_with("answer to request ")
    })
}

fn messages_fully_visible(call: &Call<'_>, scope: &RelayScope, entry: &TurnEntry) -> bool {
    if entry.msgs.is_empty() {
        return false;
    }
    let mut seen_orders = BTreeSet::new();
    let mut max_order = 0u32;
    for m in &entry.msgs {
        if m.place != scope.place || m.has_readers || !scope.ceiling.admits(m.level) {
            return false;
        }
        seen_orders.insert(m.order);
        max_order = max_order.max(m.order);
    }
    if let Some(tail_row) = call.view.get(&turn_plan::tail_key(scope.room, entry.id)) {
        let Ok(last_order) = postcard::from_bytes::<u32>(&tail_row.body) else {
            return false;
        };
        max_order = max_order.max(last_order);
    }
    (0..=max_order).all(|order| seen_orders.contains(&order))
}

fn eligible_turn_text(
    call: &Call<'_>,
    scope: &RelayScope,
    entry: &TurnEntry,
) -> Option<(String, bool)> {
    let t = &entry.turn;
    if t.room != scope.room
        || t.thread.is_some()
        || entry.place != scope.place
        || t.author != scope.lead
        || t.addressed_to.as_slice() != [scope.giver]
        || t.asks_again.is_some()
        || t.mark.is_some()
        || entry.has_readers
        || !scope.ceiling.admits(entry.level)
        || effective_end(entry) != End::Complete
        || !messages_fully_visible(call, scope, entry)
    {
        return None;
    }
    let text: String = entry.msgs.iter().map(|m| m.text.as_str()).collect();
    let is_linked_reply = t.answers.is_some() || entry.msgs.iter().any(|m| m.answers.is_some());
    Some((text, is_linked_reply))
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
    let Some(trow) = call.view.get(&turn_key) else {
        return Err(denied());
    };
    let Some((turn, _, turn_level)) = turn_of_in(&trow, scope.room, scope.conv) else {
        return Err(denied());
    };
    let prefix = turn_key.key.clone();
    let mut as_read = Batch::new().expect(turn_key, Expected::Version(trow.version()));
    let mut msgs = Vec::new();
    for (mkey, mrow) in call.view.scan(&TABLE_MESSAGE, &prefix) {
        let (Some(mid), Some((msg, text, msg_level))) = (own_id(&mkey), message_of(&mrow)) else {
            continue;
        };
        if msg.turn != ask_turn {
            continue;
        }
        let version = Expected::Version(mrow.version());
        as_read = as_read.expect(RowKey::new(TABLE_MESSAGE, mkey), version);
        msgs.push(MsgEntry {
            order: msg.order,
            id: mid,
            text,
            level: msg_level,
            place: mrow.place,
            has_readers: mrow.readers.is_some(),
            answers: msg.answers,
            end: msg.end,
        });
    }
    msgs.sort_by_key(|m| (m.order, m.id));
    let entry = TurnEntry {
        id: ask_turn,
        turn,
        level: turn_level,
        place: trow.place,
        has_readers: trow.readers.is_some(),
        msgs,
    };
    let Some((_, is_linked_reply)) = eligible_turn_text(call, &scope, &entry) else {
        return Err(denied());
    };
    if is_linked_reply {
        return Err(denied());
    }
    let card_key = choice::choice_key(binding.room, ask_turn);
    let Some(choice_row) = call.view.get(&card_key) else {
        return Err(denied());
    };
    if choice_row.place != binding.place || choice_row.readers.is_some() {
        return Err(denied());
    }
    let Ok(stored) = choice_row.read_in_form::<choice::StoredChoice>() else {
        return Err(denied());
    };
    if stored.owner != binding.giver {
        return Err(denied());
    }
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

fn classify_turn(
    call: &Call<'_>,
    bound: &BindingRow,
    scope: &RelayScope,
    entry: &TurnEntry,
    answered: &BTreeSet<Id>,
    text_floor: &Watermark,
    has_choices: bool,
) -> Option<RelayItem> {
    let binding = &bound.binding;
    let (text, is_linked_reply) = eligible_turn_text(call, scope, entry)?;
    if is_linked_reply {
        if !binding
            .bound_watermark
            .is_strictly_after(entry.turn.at, entry.id)
            || !text_floor.is_strictly_after(entry.turn.at, entry.id)
        {
            return None;
        }
        return Some(RelayItem::Text {
            turn: entry.id,
            text,
        });
    }
    if has_choices
        && let Some(choice_row) = call.view.get(&choice::choice_key(binding.room, entry.id))
    {
        if choice_row.place != binding.place || choice_row.readers.is_some() {
            return None;
        }
        let stored: choice::StoredChoice = choice_row.read_in_form().ok()?;
        if stored.owner != binding.giver {
            return None;
        }
        if call
            .view
            .get(&choice::choice_winner_key(binding.room, entry.id))
            .is_some()
            || entry.msgs.iter().any(|m| answered.contains(&m.id))
        {
            return None;
        }
        return Some(RelayItem::Choice {
            turn: entry.id,
            what: stored.what,
            options: stored.options,
            rec: stored.rec,
        });
    }
    if is_unlinked_answer_header(&text) {
        return None;
    }
    if entry.msgs.iter().any(|m| answered.contains(&m.id)) {
        return None;
    }
    Some(RelayItem::Ask {
        turn: entry.id,
        text,
    })
}

fn select_eligible_items(
    call: &Call<'_>,
    bound: &BindingRow,
    snapshot: &RoomSnapshot,
    text_floor: &Watermark,
    high_water: Option<&Watermark>,
) -> Vec<(Moment, Id, RelayItem)> {
    let scope = scope_of(bound);
    let has_choices = !snapshot.turns.is_empty() && room_has_choices(call, scope.conv);
    let mut items = Vec::new();
    for entry in &snapshot.turns {
        if let Some(hw) = high_water
            && !hw.is_at_or_before(entry.turn.at, entry.id)
        {
            continue;
        }
        if let Some(item) = classify_turn(
            call,
            bound,
            &scope,
            entry,
            &snapshot.answered,
            text_floor,
            has_choices,
        ) {
            items.push((entry.turn.at, entry.id, item));
        }
    }
    items.sort_by_key(|(at, id, _)| (*at, *id));
    items
}

fn build_page(
    binding: &RelayBinding,
    eligible: Vec<(Moment, Id, RelayItem)>,
    text_floor: &Watermark,
    high_water: &Watermark,
    cursor: Option<(Moment, Id)>,
    rows_limit: usize,
) -> Result<RelayRead, Refusal> {
    let remaining: Vec<(Moment, Id, RelayItem)> = match cursor {
        Some(after) => eligible
            .into_iter()
            .filter(|(at, id, _)| (*at, *id) > after)
            .collect(),
        None => eligible,
    };
    let has_more = remaining.len() > rows_limit;
    let slice: Vec<(Moment, Id, RelayItem)> = remaining.into_iter().take(rows_limit).collect();
    if has_more {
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
        Ok(RelayRead {
            items: slice.into_iter().map(|(_, _, item)| item).collect(),
            next: Some(next),
            mark: None,
            line: None,
        })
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
        Ok(RelayRead {
            items: slice.into_iter().map(|(_, _, item)| item).collect(),
            next: None,
            mark: Some(mark),
            line: None,
        })
    }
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
