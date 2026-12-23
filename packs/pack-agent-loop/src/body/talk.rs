//! Internal Talk turn and branch reader for `pack-agent-loop`.
//!
//! Derives the **new turn** from `talk.read.turn` (supporting both `memory.turn` and kept
//! `memory.message` causes via their containing turn), verifies IDs, place, completeness,
//! room-derived message keys, contiguous order/parent chain, and view agreement, and resolves the
//! selected branch via `talk.read.span` from a shown anchor through the wake (reading the
//! exclusive anchor separately, verifying the wake once, and keeping single-turn wakes on
//! `talk.read.turn` alone).

use super::encode;
use crate::outside;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::reaction_chain::Reactor;
use core_pack_api::rows::conversation::{
    ConversationId, MessageBody, MessageId, TABLE_MESSAGE, TABLE_TURN, TurnBody, TurnId,
    message_key, turn_key,
};
use core_pack_api::rows::form::decode as decode_stored_form;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActInput, CoreCalls, InnerCall};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Talk's conversation fingerprint purpose (`packs/pack-talk/src/kept_forms.rs:14-20`).
pub(crate) const PURPOSE_TALK_CONVERSATION: Purpose = Purpose::new("talk.conversation");

/// The room's kept conversation id, derived from the room id alone.
pub(crate) fn conversation_of(room: Id) -> ConversationId {
    ConversationId(Id::of(
        PURPOSE_TALK_CONVERSATION,
        &[room.to_stored().as_slice()],
    ))
}

/// The kept `memory.turn` row key of `(room, turn)`.
pub(crate) fn turn_row_key(room: Id, turn: Id) -> RowKey {
    turn_key(conversation_of(room), TurnId(turn))
}

/// The kept `memory.message` row key of `(room, turn, message)`.
pub(crate) fn message_row_key(room: Id, turn: Id, message: Id) -> RowKey {
    message_key(conversation_of(room), TurnId(turn), MessageId(message))
}

// ---- Exact wire projections of `pack-talk` forms (`packs/pack-talk/src/forms.rs`, `kept_forms.rs`) ----

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum TalkEnd {
    Complete,
    Incomplete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum TalkTurnMark {
    JobEnd,
    Carried,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum TalkOnceScope {
    Author,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TalkOnceFor {
    pub turn: Id,
    pub scope: TalkOnceScope,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum TalkAskHow {
    GoOn,
    MakeAgain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TalkAskAgain {
    pub turn: Id,
    pub how: TalkAskHow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TalkQuoteArgs {
    pub message: Id,
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TalkAnsweredLink {
    pub message: Id,
    pub turn: Id,
    pub author: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TalkTurn {
    pub room: Id,
    pub session: Id,
    pub author: Id,
    pub at: Moment,
    pub follows: Option<Id>,
    pub thread: Option<Id>,
    pub answers: Option<Id>,
    pub addressed_to: Vec<Id>,
    pub once_for: Option<TalkOnceFor>,
    pub regenerates: Option<Id>,
    pub asks_again: Option<TalkAskAgain>,
    pub started_session: Option<Id>,
    pub end: TalkEnd,
    pub mark: Option<TalkTurnMark>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TalkMessage {
    pub turn: Id,
    pub order: u32,
    pub parent: Option<Id>,
    pub answers: Option<Id>,
    pub quote: Option<TalkQuoteArgs>,
    pub end: Option<TalkEnd>,
}

/// A mark on a message or on a turn (`ReactionSeen` and `ReactorSeen` of Talk's forms).
type TalkMark = (String, Vec<(Reactor, Option<String>)>);

/// The last field of a message and of a turn, then the marks that stand there: Talk's bytes hold
/// `reactions` after it. A wake is its words and its place in the branch, whoever marks it, so the
/// marks are read past and take no part in what is compared here.
mod then_marks {
    use super::TalkMark;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub(super) fn serialize<T: Serialize, S: Serializer>(
        last: &T,
        to: S,
    ) -> Result<S::Ok, S::Error> {
        (last, Vec::<TalkMark>::new()).serialize(to)
    }

    pub(super) fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        from: D,
    ) -> Result<T, D::Error> {
        <(T, Vec<TalkMark>)>::deserialize(from).map(|(last, _)| last)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TalkMessageSeen {
    pub message: Id,
    pub row: TalkMessage,
    #[serde(with = "then_marks")]
    pub text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TalkTurnSeen {
    pub turn: Id,
    pub row: TalkTurn,
    pub messages: Vec<TalkMessageSeen>,
    pub end: TalkEnd,
    #[serde(default, with = "then_marks")]
    pub answered: Option<TalkAnsweredLink>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TalkTurnKept {
    pub room: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addressed_to: Vec<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub once_for: Option<TalkOnceFor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regenerates: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asks_again: Option<TalkAskAgain>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_session: Option<Id>,
    pub end: TalkEnd,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<TalkTurnMark>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TalkMessageKept {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<TalkQuoteArgs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<TalkEnd>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TalkReadTurnArgs {
    pub room: Id,
    pub turn: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TalkTurnReadHead {
    pub turn: Option<TalkTurnSeen>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TalkReadSpanArgs {
    pub room: Id,
    pub after: Id,
    pub through: Id,
    pub session: Option<Id>,
    pub include_forks: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TalkSpanRead {
    pub turns: Vec<TalkTurnSeen>,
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
    seen: TalkTurnSeen,
}

/// Validated branch ending at `wake`: `predecessors` holds only earlier complete, readable turns
/// of the selected branch/session, oldest first (never containing `wake` itself, siblings, or
/// unrelated threads).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ResolvedBranch {
    pub wake: ValidatedWake,
    pub anchor: Id,
    pub predecessors: Vec<ValidatedTurn>,
}

fn call_talk_turn(core: &dyn CoreCalls, room: Id, turn: Id) -> Option<TalkTurnSeen> {
    let input = ActInput {
        args: encode(&TalkReadTurnArgs { room, turn }),
        ..ActInput::default()
    }
    .encode();
    let InnerCall::Done(bytes) = core.call_verb(&outside::TALK_READ_TURN, &input) else {
        return None;
    };
    let (read, _) = postcard::take_from_bytes::<TalkTurnReadHead>(&bytes).ok()?;
    read.turn
}

fn call_talk_span(
    core: &dyn CoreCalls,
    room: Id,
    after: Id,
    through: Id,
    session: Id,
) -> Option<TalkSpanRead> {
    let args = TalkReadSpanArgs {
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
    let (span, _) = postcard::take_from_bytes::<TalkSpanRead>(&bytes).ok()?;
    Some(span)
}

fn read_stored_turn(
    view: &dyn View,
    expected_place: Option<Place>,
    room: Id,
    turn: Id,
) -> Option<(Place, TurnBody, TalkTurnKept)> {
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
    Some((row.place, body, kept))
}

fn resolve_cause_coords(
    expected_place: Option<Place>,
    view: &dyn View,
    source: &RowKey,
) -> Option<(Id, Id, Place, Option<Id>)> {
    if source.table == TABLE_TURN {
        if source.key.len() != 66 {
            return None;
        }
        let key_conv = Id::from_stored(&source.key[..33])?;
        let key_turn = Id::from_stored(&source.key[33..66])?;
        let row = view.get(source)?;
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
        if body.conversation != ConversationId(key_conv)
            || conversation_of(kept.room) != body.conversation
            || turn_row_key(kept.room, key_turn) != *source
        {
            return None;
        }
        return Some((kept.room, key_turn, row.place, None));
    }

    if source.table == TABLE_MESSAGE {
        if source.key.len() != 99 {
            return None;
        }
        let key_conv = Id::from_stored(&source.key[..33])?;
        let key_turn = Id::from_stored(&source.key[33..66])?;
        let key_msg = Id::from_stored(&source.key[66..99])?;
        let msg_row = view.get(source)?;
        if msg_row.kind != TABLE_MESSAGE {
            return None;
        }
        if let Some(place) = expected_place
            && msg_row.place != place
        {
            return None;
        }
        let msg_body: MessageBody = msg_row.read_in_form().ok()?;
        if msg_body.conversation != ConversationId(key_conv) || msg_body.turn != TurnId(key_turn) {
            return None;
        }
        let containing_turn_key = turn_key(ConversationId(key_conv), TurnId(key_turn));
        let turn_row = view.get(&containing_turn_key)?;
        if turn_row.kind != TABLE_TURN || turn_row.place != msg_row.place {
            return None;
        }
        let turn_body: TurnBody = turn_row.read_in_form().ok()?;
        let turn_kept: TalkTurnKept = decode_stored_form(&turn_body.kept).ok()?;
        if turn_body.conversation != ConversationId(key_conv)
            || conversation_of(turn_kept.room) != turn_body.conversation
            || turn_row_key(turn_kept.room, key_turn) != containing_turn_key
            || message_row_key(turn_kept.room, key_turn, key_msg) != *source
        {
            return None;
        }
        return Some((turn_kept.room, key_turn, turn_row.place, Some(key_msg)));
    }

    None
}

fn validate_complete_turn(
    view: &dyn View,
    expected_place: Option<Place>,
    room: Id,
    turn: Id,
    seen: &TalkTurnSeen,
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

    let (turn_place, t_body, _t_kept) = read_stored_turn(view, expected_place, room, turn)?;
    let follows_ok = match seen.row.follows {
        Some(f) => t_body.follows.map(|x| x.0) == Some(f),
        None => t_body
            .follows
            .is_none_or(|f| read_stored_turn(view, Some(turn_place), room, f.0).is_none()),
    };
    let thread_ok = match seen.row.thread {
        Some(th) => t_body.thread.map(|x| x.0) == Some(th),
        None => t_body
            .thread
            .is_none_or(|th| read_stored_turn(view, Some(turn_place), room, th.0).is_none()),
    };
    if t_body.session.0 != seen.row.session
        || t_body.author != seen.row.author
        || t_body.at != seen.row.at
        || !follows_ok
        || !thread_ok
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
        if idx == last_idx && m.row.end != Some(TalkEnd::Complete) {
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
        if m_body.conversation != conv
            || m_body.turn != TurnId(turn)
            || m_body.order != m.row.order
            || m_body.text != part_text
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

/// Walks `follows` backwards via point reads in `view` within the same room, place, session, and
/// branch (no scans, no siblings, no unrelated threads). Returns the ordered ancestor chain
/// `[closest_predecessor, ..., oldest_anchor]` (empty for a single-turn wake).
fn shown_branch_ancestors(view: &dyn View, wake: &ValidatedTurn) -> Option<Vec<Id>> {
    let mut ancestors = Vec::new();
    let mut visited = BTreeSet::from([wake.turn]);
    let mut cursor = wake.follows;

    while let Some(prev_id) = cursor {
        if !visited.insert(prev_id) {
            return None;
        }
        let Some((_prev_place, prev_body, _)) =
            read_stored_turn(view, Some(wake.place), wake.room, prev_id)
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

/// Reads and validates a `memory.turn` or kept `memory.message` cause via `talk.read.turn`,
/// exposing the validated wake turn and its direct shown predecessor / branch anchor internally
/// for the history reader.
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
    if let Some(req_msg) = required_message {
        let req_key = message_row_key(room, turn, req_msg);
        if !wake.message_keys.contains(&req_key) {
            return None;
        }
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

/// Resolves and validates the selected branch from a shown anchor through `validated.wake` via
/// `talk.read.span` (reading the exclusive anchor separately via `talk.read.turn`, verifying the
/// wake once, and keeping single-turn wakes on `talk.read.turn` alone).
///
/// `predecessors` holds only earlier complete, readable turns of the selected branch/session,
/// oldest first — never containing `wake` itself, siblings, unrelated threads, or earlier
/// sessions.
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

    let ancestors = shown_branch_ancestors(view, wake)?;
    let anchor = match explicit_anchor {
        Some(requested) => {
            if requested == wake.turn {
                requested
            } else if ancestors.contains(&requested) {
                requested
            } else {
                // Never accept an unproved/caller-pasted anchor off the shown branch/session.
                return None;
            }
        }
        None => ancestors.last().copied().unwrap_or(wake.turn),
    };

    if anchor == wake.turn {
        return Some(ResolvedBranch {
            wake: validated.clone(),
            anchor,
            predecessors: Vec::new(),
        });
    }

    // Exclusive anchor: read the anchor separately via `talk.read.turn`.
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

    // Read the exact branch span `(anchor, wake]` via `talk.read.span`.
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

    // Collect only earlier complete, readable turns of the selected branch/session, oldest first.
    let mut predecessors = Vec::new();
    if let Some(valid_anchor) =
        validate_complete_turn(view, Some(place), wake.room, anchor, &anchor_seen)
    {
        predecessors.push(valid_anchor);
    }
    for earlier in &span.turns[..span.turns.len() - 1] {
        if let Some(valid_earlier) =
            validate_complete_turn(view, Some(place), wake.room, earlier.turn, earlier)
        {
            predecessors.push(valid_earlier);
        }
    }

    Some(ResolvedBranch {
        wake: validated.clone(),
        anchor,
        predecessors,
    })
}
