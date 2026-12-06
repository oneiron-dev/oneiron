//! Need G50, the read of a conversation's rows: a conversation, a session, a turn and a later message written at the
//! place of a room or a private thread are given only to a reader that room's or thread's ROSTER admits, and to the
//! Owner. Memory's one read test (`crate::read`, every read of Memory's ends there: its verbs, a body's view, a write's
//! target, a lineage or mark row given where its row is) asks [`roster_admits`] beside the place and band rule, so a
//! sight of the whole world (a holder of vault-wide read, a Grant at a wider place) or of the room around a thread
//! never stands in for the roster. A reader it refuses is given the word of an absent row.
//!
//! The roster's own judge (`core_scope::RoomRoster::read_by`, `PrivateThread::read_by`): the reader is IN the room or
//! thread NOW, and the row was written inside one of the windows that membership lets them see (`sights_of`: from
//! the join on, or the whole history when they were added with it). A member who left reads none of it; a member
//! added later reads only what their sight reaches. It can NOT reach: a row made FROM such a row (a stub, a summary,
//! a claim), which is judged by its sources' place and band (the held-row rule carries that; see LEAD.md); a row of
//! another table.

use core_rows::conversation::KEPT_TABLES;
use core_rows::store::{Row, RowKey, View};
use core_scope::room::{RoomRoster, RoomState};
use core_scope::thread::{PrivateThread, ThreadState};
use core_scope::{ScopeValue, Sight, TABLE_ROOM, TABLE_THREAD};

/// True when the reader of `own` may be given the row at `key`, as far as the rosters go: always for a row of another
/// table, a row at no room's or thread's place, and the Owner (`core_scope::reader::owner_access`); else every roster
/// whose place holds the row's place must admit the reader (in it now, the row's moment inside their sight of it).
/// A roster row that does not read admits no one.
pub fn roster_admits(view: &dyn View, own: &ScopeValue, key: &RowKey, row: &Row) -> bool {
    if !KEPT_TABLES.contains(&key.table) || core_scope::reader::owner_access(own, &row.place, row.stamp.when) {
        return true;
    }
    let sees = |sights: Vec<Sight>| sights.iter().any(|s| s.window.contains(row.stamp.when));
    let rooms = view.scan(&TABLE_ROOM, b"").into_iter().filter(|(_, r)| row.place.is_inside(&r.place)).all(|(_, r)| {
        RoomRoster::from_bytes(&r.body).is_ok_and(|room| room.state_of(&own.reader) == RoomState::In && sees(room.sights_of(&own.reader)))
    });
    rooms
        && view.scan(&TABLE_THREAD, b"").into_iter().filter(|(_, r)| row.place.is_inside(&r.place)).all(|(_, r)| {
            PrivateThread::from_bytes(&r.body).is_ok_and(|thread| thread.state_of(&own.reader) == ThreadState::In && sees(thread.sights_of(&own.reader)))
        })
}
