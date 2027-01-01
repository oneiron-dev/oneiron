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
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActInput, CoreCalls, InnerCall};
use forms_talk::{
    End as TalkEnd, MessageKept as TalkMessageKept, NotePartFacts, NotePartSeen, NotePartState,
    ReadSpanArgs, ReadTurnArgs, SpanRead, TurnKept as TalkTurnKept, TurnReadWithNotes, TurnSeen,
};
use std::collections::BTreeSet;

const PURPOSE_TALK_CONVERSATION: Purpose = Purpose::new("talk.conversation");

fn conversation_of(room: Id) -> ConversationId {
    ConversationId(Id::of(
        PURPOSE_TALK_CONVERSATION,
        &[room.to_stored().as_slice()],
    ))
}

fn turn_row_key(room: Id, turn: Id) -> RowKey {
    turn_key(conversation_of(room), TurnId(turn))
}

fn message_row_key(room: Id, turn: Id, message: Id) -> RowKey {
    message_key(conversation_of(room), TurnId(turn), MessageId(message))
}

pub(super) struct ReplyTo {
    pub room: Id,
    pub turn: Id,
    pub place: Place,
    pub thread: Option<Id>,
}

pub(super) struct Wake {
    pub text: String,
    pub sources: Vec<RowKey>,
    seen: TurnSeen,
    place: Place,
    anchor: Id,
}

// Reactions can change independently of the turn and its ordered messages.
fn without_marks(mut seen: TurnSeen) -> TurnSeen {
    seen.reactions.clear();
    for message in &mut seen.messages {
        message.reactions.clear();
    }
    seen
}

fn call_talk_turn(
    core: &dyn CoreCalls,
    room: Id,
    turn: Id,
) -> Option<(TurnSeen, Vec<NotePartSeen>)> {
    let input = ActInput {
        args: encode(&ReadTurnArgs { room, turn }),
        ..ActInput::default()
    }
    .encode();
    let InnerCall::Done(bytes) = core.call_verb(&outside::TALK_READ_TURN, &input) else {
        return None;
    };
    let (read, _) = postcard::take_from_bytes::<TurnReadWithNotes>(&bytes).ok()?;
    let notes = read.turn_notes.into_iter().filter(|held| held.turn == turn);
    let parts = notes.flat_map(|held| held.parts).collect();
    Some((without_marks(read.read.turn?), parts))
}

/// The notes a turn shows this reader, each once. Of one that is withheld or erased nothing is said, not even that it
/// was there; one the view does not hold is none that was shown.
fn shown_notes(view: &dyn View, parts: &[NotePartSeen]) -> Vec<(RowKey, String)> {
    let mut shown: Vec<(RowKey, String)> = Vec::new();
    for part in parts {
        let NotePartState::Shown(facts) = &part.state else {
            continue;
        };
        let key = RowKey::by_id(TABLE_ENTITY, facts.note);
        if !shown.iter().any(|(held, _)| *held == key) && view.get(&key).is_some() {
            shown.push((key, note_line(facts)));
        }
    }
    shown
}

fn note_line(facts: &NotePartFacts) -> String {
    let one_line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = one_line(&facts.title);
    match &facts.kind {
        Some(kind) => format!("[Attached note ({}): {title}]", one_line(kind)),
        None => format!("[Attached note: {title}]"),
    }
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

fn read_stored_turn(view: &dyn View, place: Place, room: Id, turn: Id) -> Option<TurnBody> {
    let row = view.get(&turn_row_key(room, turn))?;
    if row.kind != TABLE_TURN || row.place != place {
        return None;
    }
    let body: TurnBody = row.read_in_form().ok()?;
    let kept: TalkTurnKept = decode_stored_form(&body.kept).ok()?;
    (kept.room == room && conversation_of(room) == body.conversation).then_some(body)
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

fn visit_complete_turn(
    view: &dyn View,
    place: Place,
    room: Id,
    turn: Id,
    seen: &TurnSeen,
    shows_a_note: bool,
    mut part: impl FnMut(RowKey, &str),
) -> Option<()> {
    if seen.turn != turn || seen.row.room != room {
        return None;
    }
    if seen.end != TalkEnd::Complete || seen.row.end != TalkEnd::Complete {
        return None;
    }
    match seen.messages.last() {
        Some(last) if last.row.end != Some(TalkEnd::Complete) => return None,
        None if !shows_a_note => return None,
        _ => {}
    }

    let t_body = read_stored_turn(view, place, room, turn)?;
    // Talk may hide a link only when the linked row is also absent from this view.
    let matches_link = |stored: Option<TurnId>, shown: Option<Id>| match shown {
        Some(id) => stored == Some(TurnId(id)),
        None => stored.is_none_or(|id| read_stored_turn(view, place, room, id.0).is_none()),
    };
    let follows = matches_link(t_body.follows, seen.row.follows);
    let thread = matches_link(t_body.thread, seen.row.thread);
    if t_body.session.0 != seen.row.session
        || t_body.author != seen.row.author
        || t_body.at != seen.row.at
        || !follows
        || !thread
    {
        return None;
    }

    let conv = conversation_of(room);
    let mut seen_msg_ids = BTreeSet::new();
    let mut expected_parent: Option<Id> = None;
    let mut has_words = shows_a_note;
    let last_idx = seen.messages.len().saturating_sub(1);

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
        let part_text = m.text.as_deref()?;
        let m_key = message_row_key(room, turn, m.message);
        let m_row = view.get(&m_key)?;
        if m_row.kind != TABLE_MESSAGE || m_row.place != place {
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
        has_words |= !part_text.trim().is_empty();
        part(m_key, part_text);
        expected_parent = Some(m.message);
    }

    has_words.then_some(())
}

/// Stop at the oldest shown turn of this session and thread, including a shown thread root.
fn shown_anchor(view: &dyn View, place: Place, wake: &TurnSeen) -> Option<Id> {
    let mut anchor = wake.turn;
    let mut visited = BTreeSet::from([anchor]);
    let mut cursor = wake.row.follows;
    while let Some(id) = cursor {
        if !visited.insert(id) {
            return None;
        }
        let Some(prior) = read_stored_turn(view, place, wake.row.room, id) else {
            break;
        };
        if prior.session.0 != wake.row.session {
            break;
        }
        if prior.thread.map(|t| t.0) != wake.row.thread {
            if prior.thread.is_none() && wake.row.thread == Some(id) {
                anchor = id;
            }
            break;
        }
        anchor = id;
        cursor = prior.follows.map(|t| t.0);
    }
    Some(anchor)
}

pub(super) fn read_cause_turn(
    expected_place: Option<Place>,
    view: &dyn View,
    core: &dyn CoreCalls,
    source: &RowKey,
) -> Option<Wake> {
    let (room, turn, place, required_message) = resolve_cause_coords(expected_place, view, source)?;
    let (seen, parts) = call_talk_turn(core, room, turn)?;
    let notes = shown_notes(view, &parts);
    let mut text = String::new();
    let mut sources = Vec::with_capacity(1 + seen.messages.len());
    sources.push(turn_row_key(room, turn));
    visit_complete_turn(
        view,
        place,
        room,
        turn,
        &seen,
        !notes.is_empty(),
        |key, words| {
            text.push_str(words);
            sources.push(key);
        },
    )?;
    if required_message.is_some() && !sources.contains(source) {
        return None;
    }
    for (key, line) in notes {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&line);
        sources.push(key);
    }
    let anchor = shown_anchor(view, place, &seen)?;
    Some(Wake {
        text,
        sources,
        seen,
        place,
        anchor,
    })
}

impl Wake {
    /// Talk spans exclude their anchor and include the waking turn. Check they agree with
    /// the turn read before using this branch for a model request or room post.
    pub(super) fn reply_to(&self, view: &dyn View, core: &dyn CoreCalls) -> Option<ReplyTo> {
        let room = self.seen.row.room;
        let session = self.seen.row.session;
        let thread = self.seen.row.thread;
        let turn = self.seen.turn;
        let target = ReplyTo {
            room,
            turn,
            thread,
            place: self.place,
        };
        if self.anchor == turn {
            return Some(target);
        }
        let (root, _) = call_talk_turn(core, room, self.anchor)?;
        if root.turn != self.anchor || root.row.room != room || root.row.session != session {
            return None;
        }
        if root.row.thread != thread && !(root.row.thread.is_none() && thread == Some(self.anchor))
        {
            return None;
        }
        read_stored_turn(view, self.place, room, self.anchor)?;
        let span = call_talk_span(core, room, self.anchor, turn, session)?;
        let (last, earlier) = span.turns.split_last()?;
        if last != &self.seen {
            return None;
        }
        let mut previous = self.anchor;
        let mut visited = BTreeSet::from([previous]);
        for t in &span.turns {
            if t.row.room != room
                || t.row.session != session
                || t.row.thread != thread
                || t.row.follows != Some(previous)
                || !visited.insert(t.turn)
            {
                return None;
            }
            previous = t.turn;
        }
        // The Gate records which rows a reader was served. Keep the reads of
        // earlier turns even though only the wake contributes text. A missing
        // or incomplete predecessor still leaves the wake usable.
        for seen in std::iter::once(&root).chain(earlier) {
            let _ = visit_complete_turn(view, self.place, room, seen.turn, seen, false, |_, _| {});
        }
        Some(target)
    }
}
