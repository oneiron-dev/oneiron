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
    conversation_prefix, conversation_row_key, message_of, message_row_key, own_id, turn_of,
    turn_row_key,
};
use crate::{keys, kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::conversation::{TABLE_MESSAGE, TABLE_TURN};
use core_pack_api::rows::scope::{Axis, Moment};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

/// The row of a home room's origin (`kinds::ROOM_ORIGIN`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct RoomOrigin {
    /// A turn of another room: the project came of its thread.
    origin: Id,
    project: Id,
}

fn origin_key(room: Id) -> RowKey {
    RowKey::new(
        kinds::ROOM_ORIGIN,
        [conversation_row_key(room).key.as_slice(), b"/origin"].concat(),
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
    let own = turn_row_key(args.room, args.origin);
    if call.view.get(&own).is_some() {
        return refused(
            "the origin is a turn of this very room: a home room is born from another's",
        );
    }
    let key = origin_key(args.room);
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

/// A turn as a point read gives it to this act: the thread it stands in (a trunk turn: the one that hangs on it) and
/// its moment.
#[derive(Clone, Copy)]
struct Stands {
    thread: ThreadName,
    at: Moment,
}

/// `talk.read.threads`.
pub(crate) fn read(call: &Call<'_>, args: ReadThreadsArgs) -> Result<Answer, Refusal> {
    let (room, here) = (args.room, call.cx.place);
    let turns: RefCell<BTreeMap<Id, Option<Stands>>> = RefCell::default();
    let turn = |id: Id| -> Option<Stands> {
        if let Some(held) = turns.borrow().get(&id) {
            return *held;
        }
        let stands = call.view.get(&turn_row_key(room, id)).and_then(|row| {
            let (turn, ..) = turn_of(&row)?;
            let thread = ThreadName {
                root: turn.thread.unwrap_or(id),
                place: (!here.is_inside(&row.place)).then_some(row.place),
            };
            Some(Stands {
                thread,
                at: turn.at,
            })
        });
        turns.borrow_mut().insert(id, stands);
        stands
    };

    // Every reply by its thread, oldest first.
    let mut replies: BTreeMap<ThreadName, Vec<(Moment, Id)>> = BTreeMap::new();
    let (trunk, linked) = match room_index::thread_replies(call, room) {
        Some((trunk, linked)) => (Some(trunk), linked),
        // A room written before its index is read whole, as its page is.
        None => (None, whole_room(call, room)),
    };
    for (root, at, reply) in linked {
        let thread = ThreadName { root, place: None };
        replies.entry(thread).or_default().push((at, reply));
    }
    let apart = room_index::turns_apart(call, room, trunk);
    for (at, id) in &apart {
        if let Some(stands) = turn(*id).filter(|stands| stands.thread.root != *id) {
            replies.entry(stands.thread).or_default().push((*at, *id));
        }
    }

    let of_message = |message: Id| {
        let under = |turn: &Id| {
            call.view
                .get(&message_row_key(room, *turn, message))
                .is_some()
        };
        let private = || apart.iter().map(|(_, turn)| *turn).find(under);
        room_index::turn_of_message(call, room, message)
            .or_else(|| {
                trunk
                    .is_none()
                    .then(|| whole_room_message(call, room, message))?
            })
            .or_else(private)
    };
    let of: Vec<(Id, ThreadName)> = args
        .of
        .iter()
        .filter_map(|id| Some((*id, turn(*id).or_else(|| turn(of_message(*id)?))?.thread)))
        .collect();
    // The project of each thread that was turned into one: of two such rooms, the one linked first.
    let mut projects: BTreeMap<ThreadName, (Moment, Id)> = BTreeMap::new();
    for (_, row) in call.view.scan(&kinds::ROOM_ORIGIN, &[]) {
        let Ok(born) = row.read_in_form::<RoomOrigin>() else {
            continue;
        };
        if let Some(stands) = turn(born.origin) {
            let link = (row.stamp.when, born.project);
            let first = projects.entry(stands.thread).or_insert(link);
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

    let shown = |thread: &ThreadName, reply: &Id| {
        turn(*reply).is_some_and(|stands| stands.thread == *thread)
    };
    for held in replies.values_mut() {
        held.sort_unstable();
        held.dedup();
    }
    let mut threads: Vec<ThreadLinks> = replies
        .iter()
        .filter_map(|(thread, held)| {
            let last = held.iter().rev().find(|(_, reply)| shown(thread, reply));
            (last.is_some() || named.contains(thread)).then(|| ThreadLinks {
                thread: *thread,
                root_at: turn(thread.root).map(|root| root.at),
                last_reply_at: last.map(|(at, _)| *at),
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
        let held = replies[&links.thread].iter();
        links.replies = Some(
            held.filter(|(_, reply)| shown(&links.thread, reply))
                .count() as u64,
        );
    }
    let fresh_for = call.body.int(call.cx, &keys::THREAD_FRESH_FOR)?;
    let read = ThreadsRead {
        threads,
        of,
        fresh_for: u64::try_from(fresh_for).unwrap_or(0),
    };
    Ok(done(&read, Batch::new()))
}

/// The replies of a room this act is shown no index of: each one's thread, moment and id, from the turns the view gives.
fn whole_room(call: &Call<'_>, room: Id) -> Vec<(Id, Moment, Id)> {
    let rows = call.view.scan(&TABLE_TURN, &conversation_prefix(room));
    rows.iter()
        .filter_map(|(key, row)| {
            let (turn, ..) = turn_of(row)?;
            Some((turn.thread?, turn.at, own_id(key)?))
        })
        .collect()
}

/// The turn a message of such a room stands in.
fn whole_room_message(call: &Call<'_>, room: Id, message: Id) -> Option<Id> {
    let rows = call.view.scan(&TABLE_MESSAGE, &conversation_prefix(room));
    let row = rows.iter().find(|(key, _)| own_id(key) == Some(message));
    row.and_then(|(_, row)| message_of(row))
        .map(|(message, ..)| message.turn)
}
