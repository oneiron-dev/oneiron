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

#[test]
fn the_destination_found_by_place_is_the_one_the_scan_finds_through_every_change() {
    let mut s = Stores::new();
    s.agree("no room and no thread");
    let one = room_at(place("one"), 1);
    s.apply(1, put_room(&one, place("one")));
    s.agree("a room at one");
    let two = room_at(place("two"), 2);
    s.apply(2, put_room(&two, place("two")));
    s.agree("a room at two");
    // A second room at an occupied place is refused by name where a room is made (`scope.room.make`); a row of one
    // that arrives all the same is passed over as the scan passes it: the first room in key order stands for the place.
    let second = room_at(place("one"), 3);
    s.apply(3, put_room(&second, place("one")));
    s.agree("a second room at one");
    s.apply(
        4,
        Batch::new().put(Draft::new(
            RowKey::by_id(TABLE_ROOM, id("broken")),
            KIND_ROOM_ROSTER,
            place("broken"),
            b"no roster".to_vec(),
        )),
    );
    s.agree("a room row that does not decode");
    // The place a room's roster names decides, not the place its row is stamped at.
    let stamped = room_at(place("three"), 5);
    s.apply(5, put_room(&stamped, place("stamped")));
    s.agree("a roster at three stamped at another place");
    let old = (s.kept.0.snapshot(), s.plain.0.snapshot());
    s.keep_late();
    s.agree("the late store keeps the indexes over the rows it holds");
    let thread = thread_at("a thread", &one, place("one"), 6);
    s.apply(6, put_thread(&thread));
    s.agree("a thread at one stands before its room");
    let (a, b) = (
        thread_at("a", &two, place("three"), 7),
        thread_at("b", &two, place("three"), 8),
    );
    s.apply(7, put_thread(&a).and(put_thread(&b)));
    s.agree("two threads at three");
    let b_more = b
        .add(&ana(), id("bob"), History::Full, Moment(9))
        .expect("ana adds bob")
        .roster;
    s.apply(9, put_thread(&b_more));
    s.agree("a thread's roster changed");
    let two_more = two
        .add(&ana(), id("bob"), History::Full, None, Moment(10))
        .expect("ana adds bob")
        .roster;
    s.apply(10, put_room(&two_more, place("two")));
    s.agree("a room's roster changed");
    s.apply(
        11,
        Batch::new().delete(RowKey::by_id(TABLE_THREAD, thread.thread())),
    );
    s.agree("the thread at one removed");
    s.apply(
        12,
        Batch::new().delete(RowKey::by_id(TABLE_ROOM, one.room())),
    );
    s.agree("the first room made at one removed");
    assert_eq!(
        destination_roster(&s.kept.0.snapshot(), &place("one")),
        second.roster(),
        "the other room at one stands for it"
    );
    s.apply(
        13,
        Batch::new().delete(RowKey::by_id(TABLE_ROOM, second.room())),
    );
    s.agree("both rooms at one removed");
    s.apply(
        14,
        Batch::new()
            .delete(RowKey::by_id(TABLE_ROOM, two.room()))
            .delete(RowKey::by_id(TABLE_THREAD, a.thread())),
    );
    s.agree("the room at two and a thread at three removed");
    for at in [place("one"), place("two"), place("three")] {
        assert_eq!(
            destination_roster(&old.0, &at),
            scanned(&old.1, &at),
            "an old snapshot finds what stood at its moment, at {at:?}"
        );
    }
    let first = [&one, &second]
        .into_iter()
        .min_by_key(|room| RowKey::by_id(TABLE_ROOM, room.room()))
        .expect("two rooms");
    assert_eq!(
        destination_roster(&old.0, &place("one")),
        first.roster(),
        "the old snapshot still finds the first room in key order at one"
    );
}

#[test]
fn a_destination_found_by_place_reads_the_rows_at_that_place_alone() {
    let mut kept = Store::open_in_memory();
    keep_both(&mut kept.1);
    let mine = room_at(place("mine"), 1);
    apply(&mut kept.1, 1, put_room(&mine, place("mine")));
    let reads = |store: &Store| {
        let snapshot = store.snapshot();
        let counted = Counted::over(&snapshot);
        assert_eq!(
            destination_roster(&counted, &place("mine")),
            mine.roster(),
            "the room at the act's place"
        );
        counted.rows.get()
    };
    assert_eq!(reads(&kept.0), 1, "the room at the place and no other row");
    for n in 0..40 {
        let other = room_at(place(&format!("seat {n}")), 2 + n);
        apply(&mut kept.1, 2 + n, put_room(&other, *other.place()));
    }
    assert_eq!(
        reads(&kept.0),
        1,
        "the same row with forty rooms more elsewhere"
    );
    let (plain, mut w) = Store::open_in_memory();
    apply(&mut w, 1, put_room(&mine, place("mine")));
    assert_eq!(
        reads(&plain),
        1,
        "a store that keeps no index scans the one room it holds"
    );
    apply(
        &mut w,
        2,
        put_room(&room_at(place("elsewhere"), 2), place("elsewhere")),
    );
    assert_eq!(
        reads(&plain),
        2,
        "and every room it holds: the scan the index spares"
    );
}
