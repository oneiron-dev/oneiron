//! Talk room wake verification for `dispatch.advance` (`AdvanceWake::Room`).
//!
//! Proves the room, active HEAD (at run start), complete ordered messages, place, and branch via
//! `talk.read.room`, `talk.read.turn`, and `talk.read.span` under the caller's act — never writing
//! to Talk and never guessing a room from a task.

use crate::body::encode;
use crate::{outside, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::conversation::{
    ConversationId, MessageBody, MessageId, TABLE_MESSAGE, TABLE_TURN, TurnBody, TurnId,
    message_key, turn_key,
};
use core_pack_api::rows::form::decode as decode_stored_form;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, ActInput, CoreCalls, HeldAct, InnerCall};
use forms_talk::{
    End as TalkEnd, MessageKept as TalkMessageKept, NotePartState, ReadRoomArgs, ReadSpanArgs,
    ReadTurnArgs, RoomOrder, RoomPage, SpanRead, TurnKept as TalkTurnKept, TurnReadWithNotes,
    TurnSeen,
};
use std::collections::BTreeSet;

/// Talk's conversation fingerprint purpose (`packs/pack-talk/src/kept_forms.rs`).
pub const PURPOSE_TALK_CONVERSATION: Purpose = Purpose::new("talk.conversation");

/// The room's kept conversation id, derived from the room id alone.
pub fn conversation_of(room: Id) -> ConversationId {
    ConversationId(Id::of(
        PURPOSE_TALK_CONVERSATION,
        &[room.to_stored().as_slice()],
    ))
}

/// The kept `memory.turn` row key of `(room, turn)`.
pub fn turn_row_key(room: Id, turn: Id) -> RowKey {
    turn_key(conversation_of(room), TurnId(turn))
}

/// The kept `memory.message` row key of `(room, turn, message)`.
pub fn message_row_key(room: Id, turn: Id, message: Id) -> RowKey {
    message_key(conversation_of(room), TurnId(turn), MessageId(message))
}

/// Validated Talk wake proven under the caller's act and view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProvedRoomWake {
    pub author: Id,
    pub sources: Vec<RowKey>,
}

/// Result of attempting to prove a Talk room wake (allowing a held read to bubble cleanly).
pub(crate) enum RoomProofOutcome {
    Proved(ProvedRoomWake),
    Held(HeldAct),
}

enum TalkCall<T> {
    Done(T),
    Held(HeldAct),
}

/// A wake is its words and its place in the branch, whoever marks it: the marks that stand on a turn and on its
/// messages take no part in what is compared here.
fn without_marks(mut seen: TurnSeen) -> TurnSeen {
    seen.reactions.clear();
    for message in &mut seen.messages {
        message.reactions.clear();
    }
    seen
}

fn call_talk_room(core: &dyn CoreCalls, room: Id) -> Result<TalkCall<RoomPage>, Refusal> {
    let args = ReadRoomArgs {
        room,
        after: None,
        rows: Some(1),
        order: Some(RoomOrder::NewestFirst),
        limit: Some(0),
    };
    let input = ActInput {
        args: encode(&args),
        ..ActInput::default()
    }
    .encode();
    let bytes = match core.call_verb(&outside::TALK_READ_ROOM, &input) {
        InnerCall::Done(bytes) => bytes,
        InnerCall::Held(held) => return Ok(TalkCall::Held(held)),
        InnerCall::Refused(refusal) => return Err(refusal),
        InnerCall::DoneNotAtHand(_) => {
            return Err(Refusal::new(
                words::UNREADABLE,
                "talk.read.room did not return a live answer",
            ));
        }
    };
    let (page, _) = postcard::take_from_bytes::<RoomPage>(&bytes).map_err(|_| {
        Refusal::new(
            words::UNREADABLE,
            "the answer of talk.read.room does not decode as RoomPage",
        )
    })?;
    Ok(TalkCall::Done(page))
}

/// The turn with the notes it shows this reader, each by its id. A note that Talk withholds, one that is erased and
/// one the view does not hold are nothing that was said to this reader.
fn call_talk_turn(
    core: &dyn CoreCalls,
    view: &dyn View,
    room: Id,
    turn: Id,
) -> Result<TalkCall<Option<(TurnSeen, Vec<RowKey>)>>, Refusal> {
    let input = ActInput {
        args: encode(&ReadTurnArgs { room, turn }),
        ..ActInput::default()
    }
    .encode();
    let bytes = match core.call_verb(&outside::TALK_READ_TURN, &input) {
        InnerCall::Done(bytes) => bytes,
        InnerCall::Held(held) => return Ok(TalkCall::Held(held)),
        InnerCall::Refused(refusal) => return Err(refusal),
        InnerCall::DoneNotAtHand(_) => {
            return Err(Refusal::new(
                words::UNREADABLE,
                "talk.read.turn did not return a live answer",
            ));
        }
    };
    let (read, _) = postcard::take_from_bytes::<TurnReadWithNotes>(&bytes).map_err(|_| {
        Refusal::new(
            words::UNREADABLE,
            "the answer of talk.read.turn does not decode as TurnReadWithNotes",
        )
    })?;
    let mut notes: Vec<RowKey> = Vec::new();
    for held in read.turn_notes.iter().filter(|held| held.turn == turn) {
        for part in &held.parts {
            if let NotePartState::Shown(facts) = &part.state {
                let key = RowKey::by_id(TABLE_ENTITY, facts.note);
                if !notes.contains(&key) && view.get(&key).is_some() {
                    notes.push(key);
                }
            }
        }
    }
    let seen = read.read.turn.map(without_marks);
    Ok(TalkCall::Done(seen.map(|seen| (seen, notes))))
}

fn call_talk_span(
    core: &dyn CoreCalls,
    room: Id,
    after: Id,
    through: Id,
    session: Id,
) -> Result<TalkCall<SpanRead>, Refusal> {
    let args = ReadSpanArgs {
        room,
        after,
        through,
        session: Some(session),
        include_forks: false,
    };
    let input = ActInput {
        args: encode(&args),
        ..ActInput::default()
    }
    .encode();
    let bytes = match core.call_verb(&outside::TALK_READ_SPAN, &input) {
        InnerCall::Done(bytes) => bytes,
        InnerCall::Held(held) => return Ok(TalkCall::Held(held)),
        InnerCall::Refused(refusal) => return Err(refusal),
        InnerCall::DoneNotAtHand(_) => {
            return Err(Refusal::new(
                words::UNREADABLE,
                "talk.read.span did not return a live answer",
            ));
        }
    };
    let (mut span, _) = postcard::take_from_bytes::<SpanRead>(&bytes).map_err(|_| {
        Refusal::new(
            words::UNREADABLE,
            "the answer of talk.read.span does not decode as SpanRead",
        )
    })?;
    span.turns = span.turns.into_iter().map(without_marks).collect();
    Ok(TalkCall::Done(span))
}

fn read_stored_turn(
    view: &dyn View,
    place: Place,
    room: Id,
    turn: Id,
) -> Result<Option<(TurnBody, TalkTurnKept)>, Refusal> {
    let key = turn_row_key(room, turn);
    let Some(row) = view.get(&key) else {
        return Ok(None);
    };
    if row.kind != TABLE_TURN || row.place != place {
        return Ok(None);
    }
    let body: TurnBody = row.read_in_form().map_err(|_| {
        Refusal::new(
            words::UNREADABLE,
            "kept memory.turn row does not decode as TurnBody",
        )
    })?;
    let kept: TalkTurnKept = decode_stored_form(&body.kept).map_err(|_| {
        Refusal::new(
            words::UNREADABLE,
            "kept memory.turn row carries unreadable Talk metadata",
        )
    })?;
    if kept.room != room || conversation_of(room) != body.conversation {
        return Err(Refusal::new(
            words::UNREADABLE,
            "kept memory.turn row disagrees with its room-derived conversation key",
        ));
    }
    Ok(Some((body, kept)))
}

fn validate_complete_wake_turn(
    view: &dyn View,
    place: Place,
    room: Id,
    turn: Id,
    seen: &TurnSeen,
    shows_a_note: bool,
) -> Result<(RowKey, Vec<RowKey>), Refusal> {
    if seen.turn != turn || seen.row.room != room {
        return Err(Refusal::new(
            words::AMBIGUOUS_FACT,
            "talk.read.turn answered a different room or turn id",
        ));
    }
    if seen.end != TalkEnd::Complete || seen.row.end != TalkEnd::Complete {
        return Err(Refusal::new(
            words::STALE_ATTEMPT,
            "room wake turn is not complete",
        ));
    }
    if seen.messages.is_empty() && !shows_a_note {
        return Err(Refusal::new(
            words::STALE_ATTEMPT,
            "room wake turn carries no shown messages",
        ));
    }
    if let Some(last) = seen.messages.last()
        && last.row.end != Some(TalkEnd::Complete)
    {
        return Err(Refusal::new(
            words::STALE_ATTEMPT,
            "room wake turn does not end in a Complete final message",
        ));
    }

    let Some((t_body, _t_kept)) = read_stored_turn(view, place, room, turn)? else {
        return Err(Refusal::new(
            words::NOT_HOLDER,
            "the named memory.turn row is not shown at this call place",
        ));
    };
    let follows_ok = match seen.row.follows {
        Some(f) => t_body.follows.map(|x| x.0) == Some(f),
        None => match t_body.follows {
            None => true,
            Some(f) => read_stored_turn(view, place, room, f.0)?.is_none(),
        },
    };
    let thread_ok = match seen.row.thread {
        Some(th) => t_body.thread.map(|x| x.0) == Some(th),
        None => match t_body.thread {
            None => true,
            Some(th) => read_stored_turn(view, place, room, th.0)?.is_none(),
        },
    };
    if t_body.session.0 != seen.row.session
        || t_body.author != seen.row.author
        || t_body.at != seen.row.at
        || !follows_ok
        || !thread_ok
    {
        return Err(Refusal::new(
            words::AMBIGUOUS_FACT,
            "talk.read.turn disagrees with the kept memory.turn row",
        ));
    }

    let conv = conversation_of(room);
    let t_key = turn_row_key(room, turn);
    let mut message_keys = Vec::with_capacity(seen.messages.len());
    let mut seen_msg_ids = BTreeSet::new();
    let mut expected_parent: Option<Id> = None;
    let mut full_text = String::new();
    let last_idx = seen.messages.len().saturating_sub(1);

    for (idx, m) in seen.messages.iter().enumerate() {
        let expected_order = u32::try_from(idx).map_err(|_| {
            Refusal::new(words::UNREADABLE, "room wake turn message order overflow")
        })?;
        if m.row.turn != turn
            || m.row.order != expected_order
            || m.row.parent != expected_parent
            || !seen_msg_ids.insert(m.message)
        {
            return Err(Refusal::new(
                words::STALE_ATTEMPT,
                "room wake turn messages are incomplete or out of order",
            ));
        }
        if idx < last_idx && m.row.end == Some(TalkEnd::Complete) {
            return Err(Refusal::new(
                words::UNREADABLE,
                "non-final message of room wake turn is marked Complete",
            ));
        }
        if idx == last_idx && m.row.end != Some(TalkEnd::Complete) {
            return Err(Refusal::new(
                words::STALE_ATTEMPT,
                "final message of room wake turn is not Complete",
            ));
        }
        let Some(part_text) = m.text.as_deref() else {
            return Err(Refusal::new(
                words::NOT_HOLDER,
                "room wake turn has a missing message body in the reader's view",
            ));
        };
        let m_key = message_row_key(room, turn, m.message);
        let m_row = view.get(&m_key).ok_or_else(|| {
            Refusal::new(
                words::NOT_HOLDER,
                "a message row of the room wake turn is not shown at this call place",
            )
        })?;
        if m_row.kind != TABLE_MESSAGE || m_row.place != place {
            return Err(Refusal::new(
                words::NOT_HOLDER,
                "a message row of the room wake turn does not stand at this call place",
            ));
        }
        let m_body: MessageBody = m_row.read_in_form().map_err(|_| {
            Refusal::new(
                words::UNREADABLE,
                "a kept memory.message row does not decode as MessageBody",
            )
        })?;
        let m_kept: TalkMessageKept = decode_stored_form(&m_body.kept).map_err(|_| {
            Refusal::new(
                words::UNREADABLE,
                "a kept memory.message row carries unreadable Talk metadata",
            )
        })?;
        // Talk supplies the current text; memory.message keeps the text as posted.
        if m_body.conversation != conv
            || m_body.turn != TurnId(turn)
            || m_body.order != m.row.order
            || m_kept.end != m.row.end
            || m_kept.parent != expected_parent
        {
            return Err(Refusal::new(
                words::AMBIGUOUS_FACT,
                "talk.read.turn message disagrees with its room-derived memory.message row",
            ));
        }
        full_text.push_str(part_text);
        message_keys.push(m_key);
        expected_parent = Some(m.message);
    }

    if full_text.trim().is_empty() && !shows_a_note {
        return Err(Refusal::new(
            words::STALE_ATTEMPT,
            "room wake turn has no non-empty shown text and no shown note",
        ));
    }

    Ok((t_key, message_keys))
}

fn find_branch_anchor(
    view: &dyn View,
    place: Place,
    room: Id,
    wake: &TurnSeen,
) -> Result<Id, Refusal> {
    let mut anchor = wake.turn;
    let mut visited = BTreeSet::from([wake.turn]);
    let mut cursor = wake.row.follows;

    while let Some(prev_id) = cursor {
        if !visited.insert(prev_id) {
            return Err(Refusal::new(
                words::UNREADABLE,
                "cycle detected while walking Talk branch predecessors",
            ));
        }
        let Some((prev_body, _)) = read_stored_turn(view, place, room, prev_id)? else {
            break;
        };
        if prev_body.session.0 != wake.row.session {
            break;
        }
        let prev_thread = prev_body.thread.map(|t| t.0);
        if prev_thread == wake.row.thread {
            anchor = prev_id;
            cursor = prev_body.follows.map(|t| t.0);
        } else if prev_thread.is_none() && wake.row.thread == Some(prev_id) {
            anchor = prev_id;
            break;
        } else {
            break;
        }
    }

    Ok(anchor)
}

/// Proves a Talk room wake under the current act via `talk.read.room`, `talk.read.turn`, and
/// `talk.read.span` (when the branch has a shown predecessor).
///
/// When `require_active_head` is true (fresh run start), `talk.read.room` must report
/// `head == Some(turn)`; subsequent tries stay anchored to the accepted wake while still rechecking
/// that the room, turn, ordered messages, place, and branch remain shown and complete.
pub(crate) fn prove_room_wake(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    room: Id,
    turn: Id,
    require_active_head: bool,
) -> Result<RoomProofOutcome, Refusal> {
    let page = match call_talk_room(core, room)? {
        TalkCall::Done(page) => page,
        TalkCall::Held(held) => return Ok(RoomProofOutcome::Held(held)),
    };
    if require_active_head && page.head != Some(turn) {
        return Err(Refusal::new(
            words::STALE_ATTEMPT,
            "room wake turn is not the room's shown active HEAD",
        ));
    }

    let (seen, note_keys) = match call_talk_turn(core, view, room, turn)? {
        TalkCall::Done(Some(read)) => read,
        TalkCall::Done(None) => {
            return Err(Refusal::new(
                words::NOT_HOLDER,
                "the named Talk turn is not shown to this reader",
            ));
        }
        TalkCall::Held(held) => return Ok(RoomProofOutcome::Held(held)),
    };

    let (t_key, message_keys) =
        validate_complete_wake_turn(view, cx.place, room, turn, &seen, !note_keys.is_empty())?;

    // Validate the selected branch via `talk.read.span` when a shown predecessor exists in the
    // same branch/session; single-turn wakes stay on `talk.read.turn` alone.
    let anchor = find_branch_anchor(view, cx.place, room, &seen)?;
    if anchor != turn {
        let anchor_seen = match call_talk_turn(core, view, room, anchor)? {
            TalkCall::Done(Some((t, _))) => t,
            TalkCall::Done(None) => {
                return Err(Refusal::new(
                    words::NOT_HOLDER,
                    "the shown Talk branch anchor is not readable via talk.read.turn",
                ));
            }
            TalkCall::Held(held) => return Ok(RoomProofOutcome::Held(held)),
        };
        let anchor_thread_ok = anchor_seen.row.thread == seen.row.thread
            || (anchor_seen.row.thread.is_none() && seen.row.thread == Some(anchor));
        if anchor_seen.turn != anchor
            || anchor_seen.row.room != room
            || anchor_seen.row.session != seen.row.session
            || !anchor_thread_ok
        {
            return Err(Refusal::new(
                words::AMBIGUOUS_FACT,
                "talk.read.turn anchor disagrees with the selected room and session",
            ));
        }
        let span = match call_talk_span(core, room, anchor, turn, seen.row.session)? {
            TalkCall::Done(span) => span,
            TalkCall::Held(held) => return Ok(RoomProofOutcome::Held(held)),
        };
        let Some(last) = span.turns.last() else {
            return Err(Refusal::new(
                words::AMBIGUOUS_FACT,
                "talk.read.span returned an empty branch",
            ));
        };
        if last != &seen {
            return Err(Refusal::new(
                words::AMBIGUOUS_FACT,
                "talk.read.span tail disagrees with the validated wake turn",
            ));
        }
        let mut prev_id = anchor;
        let mut seen_turns = BTreeSet::from([anchor]);
        for t in &span.turns {
            if t.row.room != room
                || t.row.session != seen.row.session
                || t.row.thread != seen.row.thread
                || t.row.follows != Some(prev_id)
                || !seen_turns.insert(t.turn)
            {
                return Err(Refusal::new(
                    words::AMBIGUOUS_FACT,
                    "talk.read.span returned an inconsistent branch chain",
                ));
            }
            prev_id = t.turn;
        }
    }

    let mut sources = vec![t_key];
    sources.extend(message_keys);
    sources.extend(note_keys);

    Ok(RoomProofOutcome::Proved(ProvedRoomWake {
        author: seen.row.author,
        sources,
    }))
}
