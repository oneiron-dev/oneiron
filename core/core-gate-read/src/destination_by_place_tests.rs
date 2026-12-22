//! Row m3-go-post-finds-its-room-by-key: an act's destination is found by its place ([`ROOMS_BY_PLACE`],
//! [`THREADS_BY_PLACE`]), and it is the destination a scan of every private thread and every room finds, before and
//! after each change of the rooms and threads: a room made, a second room at an occupied place, a room row that does
//! not decode, a roster stamped at another place than its own, a thread started, two threads at one place, a roster
//! changed, a thread and a room removed. It holds on a store that keeps the indexes from its open, on one that never
//! keeps them, on one that takes them after its rows stand (as a store opened again does), and on an old snapshot.
//! Where the indexes are kept only the rows at the place are read, however many rooms stand elsewhere.

use super::*;
use core_rows::store::{Batch, Change, Draft, Row, RowIndex, Stamp};
use core_scope::log::History;
use core_scope::roles::RoomRoles;
use core_scope::{
    Actor, ActorKind, KIND_ROOM_ROSTER, KIND_THREAD_AUDIENCE, TABLE_ROOM, TABLE_THREAD,
};
use core_store::{Store, WriteHandle};
use std::cell::Cell;

const P: Purpose = Purpose::new("test.gate.destination_by_place");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}

fn place(axis: &str) -> Place {
    Place {
        relationship: Axis::One(id(axis)),
        ..Place::whole_world(id("world"))
    }
}

/// A place inside `place("one")` and not equal to it.
fn inside_one() -> Place {
    Place {
        project: Axis::One(id("a project")),
        ..place("one")
    }
}

fn ana() -> Actor {
    Actor {
        who: id("ana"),
        kind: ActorKind::Human,
    }
}

/// The destination as the Gate found it before this row: every private thread and then every room, scanned.
fn scanned(view: &dyn View, place: &Place) -> Roster {
    let threads: Vec<PrivateThread> = view
        .scan(&TABLE_THREAD, b"")
        .into_iter()
        .filter_map(|(_, row)| PrivateThread::from_bytes(&row.body).ok())
        .collect();
    if let Some(roster) = core_scope::thread::destination_at(&threads, place) {
        return roster;
    }
    for (_, row) in view.scan(&TABLE_ROOM, b"") {
        if let Ok(room) = RoomRoster::from_bytes(&row.body)
            && room.place() == place
        {
            return room.roster();
        }
    }
    nobody_at(place)
}

/// A view that counts the rows the view beneath it gives, and keeps what that view keeps.
struct Counted<'v> {
    view: &'v dyn View,
    rows: Cell<usize>,
}

impl<'v> Counted<'v> {
    fn over(view: &'v dyn View) -> Counted<'v> {
        Counted {
            view,
            rows: Cell::new(0),
        }
    }
    fn add(&self, n: usize) {
        self.rows.set(self.rows.get() + n);
    }
}

impl View for Counted<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        let row = self.view.get(key);
        self.add(usize::from(row.is_some()));
        row
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let rows = self.view.scan(table, prefix);
        self.add(rows.len());
        rows
    }
    fn seq(&self) -> u64 {
        self.view.seq()
    }
    fn indexed(&self, index: &RowIndex, key: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        let rows = self.view.indexed(index, key)?;
        self.add(rows.len());
        Some(rows)
    }
}

fn apply(w: &mut WriteHandle, at: u64, batch: Batch) {
    let stamp = Stamp {
        who: id("ana"),
        when: Moment(at),
        basis: id("act"),
        machine: id("machine"),
    };
    w.apply(Change::from_batch(batch, &stamp))
        .expect("the batch applies");
}

fn room_at(place: Place, at: u64) -> RoomRoster {
    RoomRoster::make_at(place, RoomRoles::shipped(), &ana(), Moment(at))
        .expect("ana makes a room")
        .roster
}

fn put_room(room: &RoomRoster, stamped_at: Place) -> Batch {
    Batch::new().put(Draft::new(
        RowKey::by_id(TABLE_ROOM, room.room()),
        KIND_ROOM_ROSTER,
        stamped_at,
        room.to_bytes(),
    ))
}

fn put_thread(thread: &PrivateThread) -> Batch {
    Batch::new().put(Draft::new(
        RowKey::by_id(TABLE_THREAD, thread.thread()),
        KIND_THREAD_AUDIENCE,
        *thread.place(),
        thread.to_bytes(),
    ))
}

fn thread_at(name: &str, room: &RoomRoster, place: Place, at: u64) -> PrivateThread {
    PrivateThread::start(id(name), room.room(), place, &ana(), Moment(at))
        .expect("ana starts a thread")
        .roster
}

/// The stores the same changes are made in: one keeps both indexes from its open, one keeps none, and one takes
/// them only when [`Stores::keep_late`] is called, over the rows it holds then.
struct Stores {
    kept: (Store, WriteHandle),
    plain: (Store, WriteHandle),
    late: (Store, WriteHandle),
}

fn keep_both(w: &mut WriteHandle) {
    w.keep_index(ROOMS_BY_PLACE);
    w.keep_index(THREADS_BY_PLACE);
}

impl Stores {
    fn new() -> Stores {
        let mut kept = Store::open_in_memory();
        keep_both(&mut kept.1);
        Stores {
            kept,
            plain: Store::open_in_memory(),
            late: Store::open_in_memory(),
        }
    }
    fn apply(&mut self, at: u64, batch: Batch) {
        for (_, w) in [&mut self.kept, &mut self.plain, &mut self.late] {
            apply(w, at, batch.clone());
        }
    }
    fn keep_late(&mut self) {
        keep_both(&mut self.late.1);
    }
    /// At every place asked, each store finds the destination the scan finds on the store that keeps no index.
    fn agree(&self, step: &str) {
        let places = [
            place("home"),
            place("one"),
            inside_one(),
            place("two"),
            place("three"),
            place("broken"),
            place("stamped"),
            place("nowhere"),
        ];
        let plain = self.plain.0.snapshot();
        for at in &places {
            let want = scanned(&plain, at);
            for (store, name) in [
                (&self.kept.0, "kept"),
                (&self.plain.0, "plain"),
                (&self.late.0, "late"),
            ] {
                assert_eq!(
                    destination_roster(&store.snapshot(), at),
                    want,
                    "{step}: the {name} store at {at:?}"
                );
            }
        }
    }
}
