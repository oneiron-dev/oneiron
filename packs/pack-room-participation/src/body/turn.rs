//! The one reading of a turn. `talk` writes a turn as the core's row of one ([`TurnBody`]) and keeps its own fields in
//! it ([`TurnKept`], of the crate `forms-talk`). Both forms are named here and spelt nowhere in this pack, so a renamed
//! or changed field stops the build; the four bodies that read a turn (`hear`, `claim`, `who`, `offer`) read it here.

use super::id_of_key;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::conversation::{
    ConversationId, MessageId, TABLE_MESSAGE, TABLE_TURN, TurnBody, TurnId, message_key, turn_key,
};
use core_pack_api::rows::form::decode;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey, View};
use forms_talk::{End, TurnKept, TurnPlacing};
use std::collections::{BTreeMap, BTreeSet};

/// The stamped fields of a turn that this pack reads. Its text is not among them (ROOM-I1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StampedTurn {
    /// The turn's own id, never its conversation's.
    pub id: Id,
    pub room: Id,
    /// The trunk turn whose thread it stands in; `None` on the trunk.
    pub thread: Option<Id>,
    pub author: Id,
    /// The people it addresses, as `talk` resolved them under the room's roster.
    pub addressed_to: Vec<Id>,
}

/// The turn whose row stands at `key`. `None` for a row of another kind, and for a turn that keeps no fields in the
/// form of a posted one (an imported session's turn keeps its source's own words about it, and addresses nobody).
pub fn stamped_turn(key: &RowKey, row: &Row) -> Option<StampedTurn> {
    posted_turn(key, row).map(|post| post.turn)
}

pub(super) struct PostedTurn {
    pub turn: StampedTurn,
    pub at: Moment,
    pub once_for: Option<Id>,
    pub answers: Option<Id>,
    pub end: End,
    pub participants: Vec<Id>,
}

pub(super) fn posted_turn(key: &RowKey, row: &Row) -> Option<PostedTurn> {
    if row.kind != TABLE_TURN {
        return None;
    }
    let body: TurnBody = row.read_in_form().ok()?;
    let kept: TurnKept = decode(&body.kept).ok()?;
    let turn = StampedTurn {
        id: id_of_key(key)?,
        room: kept.room,
        thread: body.thread.map(|trunk| trunk.0),
        author: body.author,
        addressed_to: kept.addressed_to,
    };
    Some(PostedTurn {
        turn,
        at: body.at,
        once_for: kept.once_for.map(|slot| slot.turn),
        answers: kept.answers,
        end: kept.end,
        participants: kept.thread_participants,
    })
}

// NAMES[talk]: kept_forms::conversation_of.
fn conversation(room: Id) -> ConversationId {
    ConversationId(Id::of(
        Purpose::new("talk.conversation"),
        &[&room.to_stored()],
    ))
}

fn visible_post(key: &RowKey, row: &Row, place: &Place, room: Id) -> Option<PostedTurn> {
    if !row.place.is_inside(place) {
        return None;
    }
    posted_turn(key, row).filter(|post| post.turn.room == room)
}

/// The stamped turn `id` as visible to a post at `place` in `room` and `thread`.
/// A private thread's root turn stands at the room's trunk place rather than inside
/// the private thread's place; `view.get` already enforces the Gate's sight check.
pub(super) fn turn_for_post(
    view: &dyn View,
    place: &Place,
    room: Id,
    thread: Option<Id>,
    id: Id,
) -> Option<StampedTurn> {
    let key = turn_key(conversation(room), TurnId(id));
    let row = view.get(&key)?;
    let inside = row.place.is_inside(place);
    if !inside && thread != Some(id) {
        return None;
    }
    let turn = stamped_turn(&key, &row)?;
    (turn.room == room && (inside || turn.thread.is_none())).then_some(turn)
}

/// A post usually names its turn directly, or answers a message of its head.
/// Only a message elsewhere needs the room's message-to-turn lookup.
pub(super) fn post_target(view: &dyn View, place: &Place, placing: &TurnPlacing) -> Option<Id> {
    if let Some(slot) = placing.once_for {
        return Some(slot.turn);
    }
    let Some(id) = placing.answers else {
        return placing.head.or(placing.thread);
    };
    let room = placing.room;
    if turn_for_post(view, place, room, placing.thread, id).is_some() {
        return Some(id);
    }
    Some(message_target(view, place, room, placing.thread, placing.head, id))
}

pub(super) fn message_target(
    view: &dyn View,
    place: &Place,
    room: Id,
    thread: Option<Id>,
    head: Option<Id>,
    id: Id,
) -> Id {
    for turn in head.into_iter().chain(thread) {
        let key = message_key(conversation(room), TurnId(turn), MessageId(id));
        if let Some(row) = view.get(&key)
            && row.kind == TABLE_MESSAGE
            && (row.place.is_inside(place)
                || (thread == Some(turn) && turn_for_post(view, place, room, thread, turn).is_some()))
            && row.field_in_form::<TurnId>("turn").ok() == Some(TurnId(turn))
        {
            return turn;
        }
    }
    RoomTurns::read(view, place, room, Some(id)).target(id)
}

/// For a participation witness, stop at the first match. A page is not a limit
/// on history: an agent named only on the last page still takes part.
pub(super) fn any_turn(
    view: &dyn View,
    place: &Place,
    room: Id,
    matches: impl Fn(&StampedTurn) -> bool,
) -> bool {
    let mut from = conversation(room).0.to_stored().to_vec();
    let end = from.iter().rposition(|&b| b != u8::MAX).map(|i| {
        let mut past = from[..=i].to_vec();
        past[i] += 1;
        past
    });
    let mut limit = 1;
    loop {
        let page = view.scan_range(&TABLE_TURN, &from, end.as_deref(), limit);
        let full = page.len() == limit;
        for (key, row) in page {
            let key = RowKey::new(TABLE_TURN, key);
            if visible_post(&key, &row, place, room).is_some_and(|post| matches(&post.turn)) {
                return true;
            }
            from = key.key;
        }
        if !full {
            return false;
        }
        from.push(0);
        limit = (limit * 2).min(64);
    }
}

/// Visible posts of one room, including answers not in the reader's list of recent turns.
/// `once_for` names a turn. `answers` can name a message: follow its key to its turn.
#[derive(Default)]
pub(super) struct RoomTurns {
    pub posts: BTreeMap<Id, PostedTurn>,
    pub answerers: BTreeMap<Id, BTreeSet<Id>>,
    messages: BTreeMap<Id, Id>,
}

impl RoomTurns {
    pub fn target(&self, id: Id) -> Id {
        self.messages.get(&id).copied().unwrap_or(id)
    }

    pub fn read(view: &dyn View, place: &Place, room: Id, pending_answer: Option<Id>) -> Self {
        let prefix = conversation(room).0.to_stored();
        let mut seen = Self::default();
        for (key, row) in view.scan(&TABLE_TURN, &prefix) {
            let key = RowKey::new(TABLE_TURN, key);
            if let Some(post) = visible_post(&key, &row, place, room) {
                seen.posts.insert(post.turn.id, post);
            }
        }
        let links = seen
            .posts
            .values()
            .filter_map(|p| p.answers)
            .chain(pending_answer);
        let messages: BTreeSet<_> = links.filter(|id| !seen.posts.contains_key(id)).collect();
        if !messages.is_empty() {
            for (key, row) in view.scan(&TABLE_MESSAGE, &prefix) {
                if row.kind == TABLE_MESSAGE
                    && row.place.is_inside(place)
                    && let Some(message) = id_of_key(&RowKey::new(TABLE_MESSAGE, key))
                    && messages.contains(&message)
                    && let Ok(TurnId(turn)) = row.field_in_form("turn")
                {
                    seen.messages.insert(message, turn);
                }
            }
        }
        for post in seen.posts.values() {
            let answer = post.answers.map(|id| seen.target(id));
            for target in post.once_for.into_iter().chain(answer) {
                seen.answerers
                    .entry(target)
                    .or_default()
                    .insert(post.turn.author);
            }
        }
        seen
    }
}
