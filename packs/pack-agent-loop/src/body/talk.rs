//! A Talk wake must agree with the current view of the entire turn. A message
//! cause needs that same proof, including its own membership in the turn.

use super::encode;
use crate::outside;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::conversation::{
    ConversationId, MessageBody, MessageId, TABLE_MESSAGE, TABLE_TURN, TurnBody, TurnId,
    message_key, turn_key,
};
use core_pack_api::rows::form::decode as decode_stored_form;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActInput, CoreCalls, InnerCall};
use forms_talk::{
    End as TalkEnd, MessageKept as TalkMessageKept, ReadSpanArgs, ReadTurnArgs, SpanRead,
    TurnKept as TalkTurnKept, TurnRead, TurnSeen,
};
use std::collections::BTreeSet;

pub(crate) const PURPOSE_TALK_CONVERSATION: Purpose = Purpose::new("talk.conversation");

pub(crate) fn conversation_of(room: Id) -> ConversationId {
    ConversationId(Id::of(
        PURPOSE_TALK_CONVERSATION,
        &[room.to_stored().as_slice()],
    ))
}

pub(crate) fn turn_row_key(room: Id, turn: Id) -> RowKey {
    turn_key(conversation_of(room), TurnId(turn))
}

pub(crate) fn message_row_key(room: Id, turn: Id, message: Id) -> RowKey {
    message_key(conversation_of(room), TurnId(turn), MessageId(message))
}

/// One validated, complete, readable Talk turn with all of its room-derived source keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ValidatedTurn {
    pub room: Id,
    pub turn: Id,
    pub session: Id,
    pub author: Id,
    pub at: Moment,
    pub place: Place,
    pub follows: Option<Id>,
    pub thread: Option<Id>,
    pub turn_key: RowKey,
    pub message_keys: Vec<RowKey>,
    pub text: String,
}

impl ValidatedTurn {
    /// All kept row keys that back this turn's words: `memory.turn` followed by every ordered
    /// `memory.message` row.
    pub(crate) fn source_keys(&self) -> Vec<RowKey> {
        let mut keys = Vec::with_capacity(1 + self.message_keys.len());
        keys.push(self.turn_key.clone());
        keys.extend(self.message_keys.iter().cloned());
        keys
    }
}

/// Validated Talk wake turn together with its direct shown predecessor and oldest shown branch
/// anchor in the same branch/session, exposed internally for the history reader.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ValidatedWake {
    pub wake: ValidatedTurn,
    /// Direct shown predecessor on the selected branch/session, if any.
    pub predecessor: Option<Id>,
    /// Oldest shown anchor on the selected branch/session (`wake.turn` for a single-turn wake).
    pub anchor: Id,
    seen: TurnSeen,
}

/// Validated branch ending at `wake`: `predecessors` holds only earlier complete, readable turns
/// of the selected branch/session, oldest first (never containing `wake` itself, siblings, or
/// unrelated threads).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ResolvedBranch {
    pub anchor: Id,
    pub predecessors: Vec<ValidatedTurn>,
}

// Reactions can change independently of the turn and its ordered messages.
fn without_marks(mut seen: TurnSeen) -> TurnSeen {
    seen.reactions.clear();
    for message in &mut seen.messages {
        message.reactions.clear();
    }
    seen
}

fn call_talk_turn(core: &dyn CoreCalls, room: Id, turn: Id) -> Option<TurnSeen> {
    let input = ActInput {
        args: encode(&ReadTurnArgs { room, turn }),
        ..ActInput::default()
    }
    .encode();
    let InnerCall::Done(bytes) = core.call_verb(&outside::TALK_READ_TURN, &input) else {
        return None;
    };
    let (read, _) = postcard::take_from_bytes::<TurnRead>(&bytes).ok()?;
    read.turn.map(without_marks)
}

fn call_talk_span(
    core: &dyn CoreCalls,
    room: Id,
    after: Id,
    through: Id,
    session: Id,
) -> Option<SpanRead> {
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
    let InnerCall::Done(bytes) = core.call_verb(&outside::TALK_READ_SPAN, &input) else {
        return None;
    };
    let (mut span, _) = postcard::take_from_bytes::<SpanRead>(&bytes).ok()?;
    span.turns = span.turns.into_iter().map(without_marks).collect();
    Some(span)
}

fn read_stored_turn(
    view: &dyn View,
    expected_place: Option<Place>,
    room: Id,
    turn: Id,
) -> Option<(Place, TurnBody)> {
    let key = turn_row_key(room, turn);
    let row = view.get(&key)?;
    if row.kind != TABLE_TURN {
        return None;
    }
    if let Some(place) = expected_place
        && row.place != place
    {
        return None;
    }
    let body: TurnBody = row.read_in_form().ok()?;
    let kept: TalkTurnKept = decode_stored_form(&body.kept).ok()?;
    if kept.room != room || conversation_of(room) != body.conversation {
        return None;
    }
    Some((row.place, body))
}

fn resolve_cause_coords(
    expected_place: Option<Place>,
    view: &dyn View,
    source: &RowKey,
) -> Option<(Id, Id, Place, Option<Id>)> {
    let message = if source.table == TABLE_MESSAGE && source.key.len() == 99 {
        Some(Id::from_stored(&source.key[66..])?)
    } else if source.table == TABLE_TURN && source.key.len() == 66 {
        None
    } else {
        return None;
    };
    let conversation = ConversationId(Id::from_stored(&source.key[..33])?);
    let turn = Id::from_stored(&source.key[33..66])?;
    let row = view.get(source)?;
    if row.kind != source.table || expected_place.is_some_and(|place| place != row.place) {
        return None;
    }
    let key = turn_key(conversation, TurnId(turn));
    let turn_row = if message.is_some() {
        let body: MessageBody = row.read_in_form().ok()?;
        if body.conversation != conversation || body.turn != TurnId(turn) {
            return None;
        }
        let containing = view.get(&key)?;
        if containing.kind != TABLE_TURN || containing.place != row.place {
            return None;
        }
        containing
    } else {
        row
    };
    let body: TurnBody = turn_row.read_in_form().ok()?;
    let kept: TalkTurnKept = decode_stored_form(&body.kept).ok()?;
    if body.conversation != conversation || conversation_of(kept.room) != conversation {
        return None;
    }
    let expected_key = match message {
        Some(id) => message_row_key(kept.room, turn, id),
        None => key,
    };
    (expected_key == *source).then_some((kept.room, turn, turn_row.place, message))
}

fn validate_complete_turn(
    view: &dyn View,
    expected_place: Option<Place>,
    room: Id,
    turn: Id,
    seen: &TurnSeen,
) -> Option<ValidatedTurn> {
    if seen.turn != turn || seen.row.room != room {
        return None;
    }
    if seen.end != TalkEnd::Complete || seen.row.end != TalkEnd::Complete {
        return None;
    }
    if seen.messages.is_empty() || seen.messages.last()?.row.end != Some(TalkEnd::Complete) {
        return None;
    }

    let (turn_place, t_body) = read_stored_turn(view, expected_place, room, turn)?;
    // Talk may hide a link only when the linked row is also absent from this view.
    let matches_link = |stored: Option<TurnId>, shown: Option<Id>| match shown {
        Some(id) => stored == Some(TurnId(id)),
        None => {
            stored.is_none_or(|id| read_stored_turn(view, Some(turn_place), room, id.0).is_none())
        }
    };
    if t_body.session.0 != seen.row.session
        || t_body.author != seen.row.author
        || t_body.at != seen.row.at
        || !matches_link(t_body.follows, seen.row.follows)
        || !matches_link(t_body.thread, seen.row.thread)
    {
        return None;
    }

    let conv = conversation_of(room);
    let t_key = turn_row_key(room, turn);
    let mut message_keys = Vec::with_capacity(seen.messages.len());
    let mut seen_msg_ids = BTreeSet::new();
    let mut expected_parent: Option<Id> = None;
    let mut full_text = String::new();
    let last_idx = seen.messages.len() - 1;

    for (idx, m) in seen.messages.iter().enumerate() {
        let expected_order = u32::try_from(idx).ok()?;
        if m.row.turn != turn
            || m.row.order != expected_order
            || m.row.parent != expected_parent
            || !seen_msg_ids.insert(m.message)
        {
            return None;
        }
        if idx < last_idx && m.row.end == Some(TalkEnd::Complete) {
            return None;
        }
        // Known missing body (`None`) is NOT empty text: fail closed.
        let part_text = m.text.as_deref()?;
        let m_key = message_row_key(room, turn, m.message);
        let m_row = view.get(&m_key)?;
        if m_row.kind != TABLE_MESSAGE || m_row.place != turn_place {
            return None;
        }
        let m_body: MessageBody = m_row.read_in_form().ok()?;
        let m_kept: TalkMessageKept = decode_stored_form(&m_body.kept).ok()?;
        // Talk supplies the current text; memory.message keeps the text as posted.
        if m_body.conversation != conv
            || m_body.turn != TurnId(turn)
            || m_body.order != m.row.order
            || m_kept.end != m.row.end
            || m_kept.parent != expected_parent
        {
            return None;
        }
        full_text.push_str(part_text);
        message_keys.push(m_key);
        expected_parent = Some(m.message);
    }

    if full_text.trim().is_empty() {
        return None;
    }

    Some(ValidatedTurn {
        room,
        turn,
        session: seen.row.session,
        author: seen.row.author,
        at: seen.row.at,
        place: turn_place,
        follows: seen.row.follows,
        thread: seen.row.thread,
        turn_key: t_key,
        message_keys,
        text: full_text,
    })
}

/// The branch in reverse order, stopping at the session or thread boundary.
fn shown_branch_ancestors(view: &dyn View, wake: &ValidatedTurn) -> Option<Vec<Id>> {
    let mut ancestors = Vec::new();
    let mut visited = BTreeSet::from([wake.turn]);
    let mut cursor = wake.follows;

    while let Some(prev_id) = cursor {
        if !visited.insert(prev_id) {
            return None;
        }
        let Some((_, prev_body)) = read_stored_turn(view, Some(wake.place), wake.room, prev_id)
        else {
            break;
        };
        if prev_body.session.0 != wake.session {
            break;
        }
        let prev_thread = prev_body.thread.map(|t| t.0);
        if prev_thread == wake.thread {
            ancestors.push(prev_id);
            cursor = prev_body.follows.map(|t| t.0);
        } else if prev_thread.is_none() && wake.thread == Some(prev_id) {
            ancestors.push(prev_id);
            break;
        } else {
            break;
        }
    }

    Some(ancestors)
}

pub(crate) fn read_cause_turn(
    expected_place: Option<Place>,
    view: &dyn View,
    core: &dyn CoreCalls,
    source: &RowKey,
) -> Option<ValidatedWake> {
    let (room, turn, turn_place, required_message) =
        resolve_cause_coords(expected_place, view, source)?;
    let seen = call_talk_turn(core, room, turn)?;
    let wake = validate_complete_turn(view, Some(turn_place), room, turn, &seen)?;
    if required_message.is_some() && !wake.message_keys.contains(source) {
        return None;
    }
    let ancestors = shown_branch_ancestors(view, &wake)?;
    let predecessor = ancestors.first().copied();
    let anchor = ancestors.last().copied().unwrap_or(wake.turn);
    Some(ValidatedWake {
        wake,
        predecessor,
        anchor,
        seen,
    })
}

/// Talk spans exclude their anchor and include the waking turn.
pub(crate) fn resolve_branch(
    expected_place: Option<Place>,
    view: &dyn View,
    core: &dyn CoreCalls,
    validated: &ValidatedWake,
    explicit_anchor: Option<Id>,
) -> Option<ResolvedBranch> {
    let wake = &validated.wake;
    let place = expected_place.unwrap_or(wake.place);
    if wake.place != place {
        return None;
    }

    let anchor = explicit_anchor.unwrap_or(validated.anchor);
    if anchor != validated.anchor
        && anchor != wake.turn
        && !shown_branch_ancestors(view, wake)?.contains(&anchor)
    {
        return None;
    }

    if anchor == wake.turn {
        return Some(ResolvedBranch {
            anchor,
            predecessors: Vec::new(),
        });
    }

    let anchor_seen = call_talk_turn(core, wake.room, anchor)?;
    if anchor_seen.turn != anchor
        || anchor_seen.row.room != wake.room
        || anchor_seen.row.session != wake.session
    {
        return None;
    }
    let anchor_thread_ok = anchor_seen.row.thread == wake.thread
        || (anchor_seen.row.thread.is_none() && wake.thread == Some(anchor));
    if !anchor_thread_ok {
        return None;
    }
    read_stored_turn(view, Some(place), wake.room, anchor)?;

    let span = call_talk_span(core, wake.room, anchor, wake.turn, wake.session)?;
    let last = span.turns.last()?;
    if last != &validated.seen {
        return None;
    }

    let mut prev_id = anchor;
    let mut visited = BTreeSet::from([anchor]);
    for t in &span.turns {
        if t.row.room != wake.room
            || t.row.session != wake.session
            || t.row.thread != wake.thread
            || t.row.follows != Some(prev_id)
            || !visited.insert(t.turn)
        {
            return None;
        }
        prev_id = t.turn;
    }

    let predecessors = std::iter::once(&anchor_seen)
        .chain(&span.turns[..span.turns.len() - 1])
        .filter_map(|seen| validate_complete_turn(view, Some(place), wake.room, seen.turn, seen))
        .collect();

    Some(ResolvedBranch {
        anchor,
        predecessors,
    })
}
