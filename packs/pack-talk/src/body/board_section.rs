//! Talk's state section. Index entries name candidates only: no turn contributes to a
//! count, a line or its excerpt unless the reader's own view gives it back.

use super::room_index;
use crate::body::{Call, done, refuse};
use crate::forms::End;
use crate::kept_forms::{conversation_prefix, message_of, own_id, turn_of, turn_row_key};
use crate::{kinds, verbs, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::conversation::{
    ConversationBody, TABLE_CONVERSATION, TABLE_MESSAGE, TABLE_TURN, Within,
};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, RowKey, View};
use forms_board::{
    Cell, CellValue, Count, Part, SectionAnswer, SectionRequest, TypedRow, WhoFilter,
};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

/// For a private place disjoint from the trunk, the conversation and its room markers
/// may be invisible. Keep the turn ids of such places instead of scanning the room.
fn rooms(call: &Call<'_>) -> BTreeMap<Id, BTreeSet<Id>> {
    let mut rooms = BTreeMap::new();
    let mut known = BTreeSet::new();
    for (key, row) in call.view.scan(&TABLE_CONVERSATION, &[]) {
        if let Ok(body) = row.read_in_form::<ConversationBody>()
            && let Some(Within::Room(room)) = body.within
        {
            known.insert(key);
            rooms.insert(room, BTreeSet::new());
        }
    }
    let mut apart = BTreeMap::<_, BTreeSet<Id>>::new();
    for (key, row) in call.view.scan(&kinds::ROOM_BY_PLACE, &[]) {
        if let Some((conversation, suffix)) = key.split_first_chunk::<33>()
            && !known.contains(conversation.as_slice())
            && suffix.starts_with(b"/by_place/p/")
            && let Some(id) = row.read::<Id>()
        {
            apart.entry(*conversation).or_default().insert(id);
        }
    }
    for (conversation, ids) in apart {
        let room = ids.iter().find_map(|id| {
            let key = RowKey::new(TABLE_TURN, [conversation, id.to_stored()].concat());
            let (turn, ..) = turn_of(&call.view.get(&key)?)?;
            (turn_row_key(turn.room, *id) == key).then_some(turn.room)
        });
        if let Some(room) = room {
            rooms.insert(room, ids);
        }
    }
    rooms
}

fn candidates(call: &Call<'_>, room: Id, mut ids: BTreeSet<Id>) -> BTreeSet<Id> {
    let replies = room_index::thread_replies(call, room);
    let asks = room_index::asks_by_index_uncached(call, room);
    if ids.is_empty() && (replies.is_none() || asks.is_none()) {
        let legacy = call.view.scan(&TABLE_TURN, &conversation_prefix(room));
        ids.extend(legacy.iter().filter_map(|(key, _)| own_id(key)));
    }
    let trunk = replies.map(|(place, links)| {
        ids.extend(links.into_iter().map(|(_, _, id)| id));
        place
    });
    ids.extend(
        room_index::turns_apart(call, room, trunk)
            .into_iter()
            .map(|(_, id)| id),
    );
    if let Some(index) = asks {
        ids.extend(index.asks.into_iter().map(|ask| ask.id));
    }
    ids
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Activity {
    id: Id,
    at: Moment,
    author: Id,
    addressed: bool,
}

fn complete(call: &Call<'_>, room: Id, id: Id) -> Option<(Place, Option<Id>, Activity)> {
    let row = call.view.get(&turn_row_key(room, id))?;
    let (turn, ..) = turn_of(&row)?;
    if turn.room != room || room_index::answer_end(call, room, id, turn.end) != End::Complete {
        return None;
    }
    let reader = call.cx.for_whom.id;
    let activity = Activity {
        id,
        at: turn.at,
        author: turn.author,
        addressed: turn.author != reader && turn.addressed_to.contains(&reader),
    };
    Some((row.place, turn.thread, activity))
}

#[derive(Serialize, Deserialize)]
struct Attention {
    room: Id,
    root: Id,
    latest: Activity,
    replies: usize,
    unread: usize,
}

fn in_room(call: &Call<'_>, room: Id, ids: BTreeSet<Id>, rows: &mut Vec<Attention>) {
    let reader = call.cx.for_whom.id;
    let mut threads = BTreeMap::<_, Vec<Activity>>::new();
    let mut roots = BTreeMap::new();
    let ids = candidates(call, room, ids);
    let keys: Vec<_> = ids.iter().map(|id| turn_row_key(room, *id)).collect();
    call.view.ahead(&keys);
    for id in ids {
        let Some((place, thread, turn)) = complete(call, room, id) else {
            continue;
        };
        if let Some(root) = thread {
            threads.entry((root, place)).or_default().push(turn);
        } else {
            roots.insert(id, Some((place, turn)));
            if turn.addressed {
                threads.entry((id, place)).or_default();
            }
        }
    }
    for ((root, place), replies) in threads {
        let anchor = *roots.entry(root).or_insert_with(|| {
            let (place, _, turn) = complete(call, room, root)?;
            Some((place, turn))
        });
        // A visible trunk author participates in each thread on that root. An
        // address on the trunk itself belongs only to the row at the trunk place.
        let mine = replies
            .iter()
            .chain(anchor.as_ref().map(|(_, turn)| turn))
            .filter(|turn| turn.author == reader)
            .map(|turn| turn.at)
            .max();
        let later = |turn: &Activity| turn.id != root && mine.is_some_and(|at| turn.at > at);
        let unread = replies.iter().filter(|turn| later(turn)).count();
        let trunk = anchor.filter(|(at, _)| *at == place).map(|(_, turn)| turn);
        let latest = replies
            .iter()
            .copied()
            .chain(trunk)
            .filter(|turn| later(turn) || (turn.addressed && mine.is_none_or(|at| turn.at >= at)))
            .max_by_key(|turn| (turn.at, turn.id));
        if let Some(latest) = latest {
            rows.push(Attention {
                room,
                root,
                latest,
                replies: replies.len(),
                unread,
            });
        }
    }
}

fn excerpt(call: &Call<'_>, key: &RowKey, turn: Id) -> String {
    let mut messages: Vec<_> = call
        .view
        .scan(&TABLE_MESSAGE, &key.key)
        .into_iter()
        .filter_map(|(key, row)| {
            let (message, text, _) = message_of(&row)?;
            (message.turn == turn).then_some((message.order, key, text))
        })
        .collect();
    messages.sort_unstable();
    let preview: String = messages
        .iter()
        .flat_map(|(_, _, text)| text.split_whitespace())
        .flat_map(|word| word.chars().chain(std::iter::once(' ')))
        .take(160)
        .collect();
    preview.trim_end().to_owned()
}

/// Reads the rows the answer names, so that the act was handed them and did not only weigh them.
fn named(call: &Call<'_>, rows: &[RowKey]) {
    for key in rows {
        let _ = call.view.get(key);
    }
}

impl Attention {
    fn key(&self) -> RowKey {
        turn_row_key(self.room, self.latest.id)
    }

    fn kind(&self) -> &'static str {
        if self.unread > 0 {
            "thread_reply"
        } else {
            "addressed"
        }
    }

    fn typed(&self, call: &Call<'_>) -> TypedRow {
        let key = self.key();
        let cell = |label: &str, value| Cell {
            label: label.to_owned(),
            value,
        };
        let root = turn_row_key(self.room, self.root);
        named(call, &[key.clone(), root.clone()]);
        let preview = excerpt(call, &key, self.latest.id);
        let cells = vec![
            cell("room", CellValue::Text(self.room.to_hex())),
            cell("thread", CellValue::Row(root)),
            cell("latest_turn", CellValue::Row(key.clone())),
            cell("latest_author", CellValue::Person(self.latest.author)),
            cell("latest_at", CellValue::At(self.latest.at)),
            cell("reply_count", CellValue::Int(self.replies as i64)),
            cell("unread_replies", CellValue::Int(self.unread as i64)),
            cell("kind", CellValue::Text(self.kind().to_owned())),
            cell("excerpt", CellValue::Text(preview)),
        ];
        TypedRow {
            key,
            cells,
            verbs: vec![verbs::READ_THREAD, verbs::TURN_POST],
            pinned: self.unread > 0,
        }
    }
}

/// Ends the weighing of [`attention`] on every way out of it.
struct Weighing<'a>(&'a dyn View);

impl Drop for Weighing<'_> {
    fn drop(&mut self) {
        let _ = self.0.weighs(false);
    }
}

/// Every thread that wants the reader, newest first. Nothing here hangs on the clock or on a
/// Setting: the Gate keeps the count, with everything it was served and its proof, until a
/// table it was read from changes ([`View::counted`]). Rows are only weighed here; what the
/// answer names is read again by [`fill`]. Nothing in here may keep a sum of its own ([`View::kept`]).
fn attention(call: &Call<'_>) -> Result<Vec<Attention>, Refusal> {
    let view = call.view.view;
    let _ = view.weighs(true);
    let _weighing = Weighing(view);
    let what = encoded(&("talk.board_section.v1", call.cx.for_whom.id, call.cx.place));
    let counted = view.counted(&what, &mut || {
        let mut all = Vec::new();
        for (room, ids) in rooms(call) {
            in_room(call, room, ids, &mut all);
        }
        all.sort_unstable_by_key(|r| (Reverse(r.latest.at), r.room, r.root, r.latest.id));
        Ok(encoded(&all))
    })?;
    Ok(postcard::from_bytes(&counted).expect("the count was encoded here"))
}

fn encoded<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

pub(in crate::body) fn fill(call: &Call<'_>, request: SectionRequest) -> Result<Answer, Refusal> {
    if request.part != Part::State {
        return Ok(done(&SectionAnswer::default(), Batch::new()));
    }
    let layout = &request.layout;
    if let Some(WhoFilter::Class(_) | WhoFilter::Group(_)) = layout.who {
        return Err(refuse(
            words::NOT_BUILT,
            "talk filters by a person, not by class or group".into(),
        ));
    }
    let all = attention(call)?;
    let total = all.len() as u64;
    let mut counts = Vec::new();
    for (label, unread) in [("unread_threads", true), ("addressed", false)] {
        let matching = all.iter().filter(|r| (r.unread > 0) == unread);
        let count = matching.clone().count() as u64;
        if unread || count != 0 {
            let rows: Vec<_> = matching.take(8).map(Attention::key).collect();
            named(call, &rows);
            counts.push(Count {
                label: label.to_owned(),
                count,
                rows,
            });
        }
    }
    let start = request
        .after
        .as_ref()
        .and_then(|after| all.iter().position(|r| r.key() == *after).map(|i| i + 1))
        .unwrap_or_default();
    let rows = all[start..]
        .iter()
        .filter(|r| {
            let who = match layout.who {
                Some(WhoFilter::Actor(id)) => r.latest.author == id,
                _ => true,
            };
            who && (!layout.folded || layout.keep.contains(&r.key()))
                && (layout.status.is_empty()
                    || layout
                        .status
                        .iter()
                        .any(|s| s == r.kind() || (r.unread > 0 && s == "unread_threads")))
        })
        .take(request.rows_max as usize)
        .map(|r| r.typed(call))
        .collect();
    Ok(done(
        &SectionAnswer {
            rows,
            total,
            counts,
        },
        Batch::new(),
    ))
}
