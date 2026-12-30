//! The threads of a room, and the project one of them was turned into. A thread is a trunk turn and the turns whose
//! `thread` names it; a private thread's stand at a place of their own, and the threads of one trunk turn at two places
//! are two threads.
//!
//! `talk.read.threads` finds the replies by the room's indexes (`room_index`), which name turns and moments and show
//! nothing by themselves: a reply counts, and gives a thread its last moment, where a point read of its turn gives this
//! act the turn. So a thread this reader may read nothing of is in no answer. `talk.room.link_origin` writes the one row
//! that says which turn a project's home room was born from.

use super::room_index;
use crate::body::{Call, done, refuse};
use crate::forms::{LinkOriginArgs, Linked, ReadThreadsArgs, ThreadLinks, ThreadName, ThreadsRead};
use crate::kept_forms::{
    conversation_of, conversation_prefix_of, conversation_row_key_in, message_row_key_in, own_id,
    turn_row_key_in,
};
use crate::{keys, kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::conversation::{ConversationId, TABLE_MESSAGE, TABLE_TURN, TurnId};
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use serde::{Deserialize, Serialize};
use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};

/// The row of a home room's origin (`kinds::ROOM_ORIGIN`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct RoomOrigin {
    /// A turn of another room: the project came of its thread.
    origin: Id,
    project: Id,
}

fn origin_key_in(conv: ConversationId) -> RowKey {
    RowKey::new(
        kinds::ROOM_ORIGIN,
        [conversation_row_key_in(conv).key.as_slice(), b"/origin"].concat(),
    )
}

/// `talk.room.link_origin`: the home room, at its project's place, keeps the turn it was born from. The first link
/// stands: the same one again writes nothing, another is refused.
// The room that turn stands in is no part of the input, so nothing here says that there is such a turn. A read of that
// room's threads says it: it takes a link by the turn's key in the room it reads.
pub(crate) fn link_origin(call: &Call<'_>, args: LinkOriginArgs) -> Result<Answer, Refusal> {
    let refused = |why: &str| Err(refuse(words::LINK_REFUSED, why.into()));
    let Axis::One(project) = call.cx.place.project else {
        return refused(
            "the place of this call is no project's: no thread was turned into one here",
        );
    };
    if super::roster_out_of_sight(call, args.room) {
        return Err(refuse(
            words::NOT_IN_ROOM,
            "no room of that id at this place whose roster this act may read".into(),
        ));
    }
    let conv = conversation_of(args.room);
    let own = turn_row_key_in(conv, args.origin);
    if call.view.get(&own).is_some() {
        return refused(
            "the origin is a turn of this very room: a home room is born from another's",
        );
    }
    let key = origin_key_in(conv);
    let link = RoomOrigin {
        origin: args.origin,
        project,
    };
    let linked = |batch| Ok(done(&Linked { room: args.room }, batch));
    if let Some(row) = call.view.get(&key) {
        return match row.read_in_form::<RoomOrigin>() {
            Ok(stands) if stands == link => linked(Batch::new()),
            _ => refused("the room was linked to its origin before: that link stands"),
        };
    }
    let row = Draft::in_form(key.clone(), kinds::ROOM_ORIGIN, call.cx.place, &link)
        .map_err(|e| super::form_refused("the room's origin", e))?;
    linked(Batch::new().expect(key, Expected::Absent).put(row))
}

/// Extracts the thread a turn row belongs to without decoding `TurnBody::text` or re-encoding.
fn row_thread(room: Id, here: Place, id: Id, row: &Row) -> Option<ThreadName> {
    if !room_index::turn_kept(row).is_some_and(|k| k.room == room) {
        return None;
    }
    let root = row
        .field_in_form::<Option<TurnId>>("thread")
        .ok()?
        .map_or(id, |t| t.0);
    Some(ThreadName {
        root,
        place: (!here.is_inside(&row.place)).then_some(row.place),
    })
}

/// `talk.read.threads`.
pub(crate) fn read(call: &Call<'_>, args: ReadThreadsArgs) -> Result<Answer, Refusal> {
    let (room, here) = (args.room, call.cx.place);
    let conv = conversation_of(room);
    let turns: RefCell<BTreeMap<Id, Option<ThreadName>>> = RefCell::default();
    let root_ats: RefCell<BTreeMap<Id, Option<Moment>>> = RefCell::default();
    let turn_thread = |id: Id| -> Option<ThreadName> {
        if let Some(held) = turns.borrow().get(&id) {
            return *held;
        }
        let thread = call
            .view
            .get(&turn_row_key_in(conv, id))
            .and_then(|row| row_thread(room, here, id, &row));
        turns.borrow_mut().insert(id, thread);
        thread
    };
    let root_at = |id: Id| -> Option<Moment> {
        if let Some(held) = root_ats.borrow().get(&id) {
            return *held;
        }
        let at = call.view.get(&turn_row_key_in(conv, id)).and_then(|row| {
            let thread = row_thread(room, here, id, &row)?;
            turns.borrow_mut().entry(id).or_insert(Some(thread));
            row.field_in_form::<Moment>("at").ok()
        });
        root_ats.borrow_mut().insert(id, at);
        at
    };

    // Every reply by its thread, oldest first.
    let mut replies: BTreeMap<ThreadName, Vec<(Moment, Id)>> = BTreeMap::new();
    let (trunk, linked) = match room_index::thread_replies(call, room) {
        Some((trunk, linked)) => (Some(trunk), linked),
        // A room written before its index is read whole, as its page is, populating the caches once.
        None => (
            None,
            whole_room(
                call,
                room,
                conv,
                here,
                &mut turns.borrow_mut(),
                &mut root_ats.borrow_mut(),
            ),
        ),
    };
    for (root, at, reply) in linked {
        let thread = ThreadName { root, place: None };
        replies.entry(thread).or_default().push((at, reply));
    }
    let apart = room_index::turns_apart(call, room, trunk);
    for (at, id) in &apart {
        if let Some(thread) = turn_thread(*id).filter(|thread| thread.root != *id) {
            replies.entry(thread).or_default().push((*at, *id));
        }
    }

    let whole_messages: OnceCell<BTreeMap<Id, Id>> = OnceCell::new();
    let of_message = |message: Id| {
        let under = |turn: &Id| {
            call.view
                .get(&message_row_key_in(conv, *turn, message))
                .is_some()
        };
        let private = || apart.iter().map(|(_, turn)| *turn).find(under);
        room_index::turn_of_message(call, room, message)
            .or_else(|| {
                trunk.is_none().then(|| {
                    whole_messages
                        .get_or_init(|| whole_room_messages(call, conv))
                        .get(&message)
                        .copied()
                })?
            })
            .or_else(private)
    };
    let of: Vec<(Id, ThreadName)> = args
        .of
        .iter()
        .filter_map(|id| {
            Some((
                *id,
                turn_thread(*id).or_else(|| turn_thread(of_message(*id)?))?,
            ))
        })
        .collect();
    // The project of each thread that was turned into one: of two such rooms, the one linked first.
    let mut projects: BTreeMap<ThreadName, (Moment, Id)> = BTreeMap::new();
    for (_, row) in call.view.scan(&kinds::ROOM_ORIGIN, &[]) {
        let Ok(born) = row.read_in_form::<RoomOrigin>() else {
            continue;
        };
        if let Some(thread) = turn_thread(born.origin) {
            let link = (row.stamp.when, born.project);
            let first = projects.entry(thread).or_insert(link);
            *first = link.min(*first);
        }
    }
    let named: BTreeSet<ThreadName> = of
        .iter()
        .map(|(_, thread)| *thread)
        .chain(projects.keys().copied())
        .collect();
    for thread in &named {
        replies.entry(*thread).or_default();
    }

    let shown = |thread: &ThreadName, reply: &Id| turn_thread(*reply).is_some_and(|t| t == *thread);
    for held in replies.values_mut() {
        if !held.is_sorted() {
            held.sort_unstable();
        }
        held.dedup();
    }
    let mut last_pos: BTreeMap<ThreadName, usize> = BTreeMap::new();
    let mut threads: Vec<ThreadLinks> = replies
        .iter()
        .filter_map(|(thread, held)| {
            let last = held
                .iter()
                .enumerate()
                .rev()
                .find(|(_, (_, reply))| shown(thread, reply));
            if let Some((idx, _)) = last {
                last_pos.insert(*thread, idx);
            }
            (last.is_some() || named.contains(thread)).then(|| ThreadLinks {
                thread: *thread,
                root_at: root_at(thread.root),
                last_reply_at: last.map(|(_, (at, _))| *at),
                replies: None,
                project: projects.get(thread).map(|(_, project)| *project),
            })
        })
        .collect();
    threads.sort_unstable_by_key(|thread| thread.stands().order());
    let from = args.after.map(|after| after.order());
    let counted = threads
        .iter_mut()
        .filter(|thread| from.is_none_or(|from| from < thread.stands().order()))
        .take(args.rows as usize);
    for links in counted {
        let count = match last_pos.get(&links.thread) {
            None => 0,
            Some(&0) => 1,
            Some(&last_idx) => {
                1 + replies[&links.thread][..last_idx]
                    .iter()
                    .filter(|(_, reply)| shown(&links.thread, reply))
                    .count() as u64
            }
        };
        links.replies = Some(count);
    }
    let fresh_for = call.body.int(call.cx, &keys::THREAD_FRESH_FOR)?;
    let read = ThreadsRead {
        threads,
        of,
        fresh_for: u64::try_from(fresh_for).unwrap_or(0),
    };
    Ok(done(&read, Batch::new()))
}

/// The replies of a room this act is shown no index of: each one's thread, moment and id, from the turns the view gives,
/// caching every scanned turn's thread and root moment to avoid redundant point-gets.
fn whole_room(
    call: &Call<'_>,
    room: Id,
    conv: ConversationId,
    here: Place,
    turns: &mut BTreeMap<Id, Option<ThreadName>>,
    root_ats: &mut BTreeMap<Id, Option<Moment>>,
) -> Vec<(Id, Moment, Id)> {
    let mut out = Vec::new();
    for (key, row) in call.view.scan(&TABLE_TURN, &conversation_prefix_of(conv)) {
        let Some(id) = own_id(&key) else {
            continue;
        };
        if !room_index::turn_kept(&row).is_some_and(|k| k.room == room) {
            continue;
        }
        let Ok(raw_thread) = row.field_in_form::<Option<TurnId>>("thread") else {
            continue;
        };
        let Ok(at) = row.field_in_form::<Moment>("at") else {
            continue;
        };
        let raw_thread = raw_thread.map(|t| t.0);
        let thread = ThreadName {
            root: raw_thread.unwrap_or(id),
            place: (!here.is_inside(&row.place)).then_some(row.place),
        };
        turns.insert(id, Some(thread));
        if let Some(root) = raw_thread {
            out.push((root, at, id));
        } else {
            root_ats.insert(id, Some(at));
        }
    }
    out
}

/// Maps every visible Talk message id of an unindexed room to its turn id in one scan without
/// decoding message text.
fn whole_room_messages(call: &Call<'_>, conv: ConversationId) -> BTreeMap<Id, Id> {
    let mut out = BTreeMap::new();
    for (key, row) in call
        .view
        .scan(&TABLE_MESSAGE, &conversation_prefix_of(conv))
    {
        let Some(message) = own_id(&key) else {
            continue;
        };
        if room_index::message_kept(&row).is_none() {
            continue;
        }
        let turn = (key.len() == 99)
            .then(|| Id::from_stored(&key[33..66]))
            .flatten()
            .or_else(|| row.field_in_form::<TurnId>("turn").ok().map(|t| t.0));
        if let Some(turn) = turn {
            out.insert(message, turn);
        }
    }
    out
}
