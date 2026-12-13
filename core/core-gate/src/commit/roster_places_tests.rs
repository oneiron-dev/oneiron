//! Row m3-go-post-finds-its-room-by-key: the places of every room's and private thread's roster that the commit's kept
//! floors judge a kept put by ([`roster_places`]) are kept beside the store until a room or a thread changes. They are
//! the places a fold of both tables gives, before and after each change (a roster made, rewritten at another place,
//! removed), on an old snapshot, on a view that keeps nothing and on a second store; while neither table changes, a
//! later moment's check reads neither again; and a verdict of `check_kept_rows_over` follows a roster that came or went.

use super::*;
use core_base::fingerprint::Purpose;
use core_rows::conversation::{
    ConversationBody, ConversationId, SessionBody, SessionId, TABLE_CONVERSATION, TABLE_SESSION,
    TABLE_TURN, TurnBody, TurnId, Within, conversation_key, session_key, turn_key,
};
use core_rows::scope::{Axis, Moment, level};
use core_rows::store::{Change, Expected, Row, Stamp};
use core_scope::reader::Sources;
use core_scope::{KIND_ROOM_ROSTER, KIND_THREAD_AUDIENCE, TABLE_ROOM, TABLE_THREAD};
use core_store::{Store, WriteHandle};
use std::cell::Cell;

const P: Purpose = Purpose::new("test.gate.roster_places");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}

fn place(axis: &str) -> Place {
    Place {
        relationship: Axis::One(id(axis)),
        ..Place::whole_world(id("world"))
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

fn room(name: &str, at: Place) -> Batch {
    Batch::new().put(Draft::new(
        RowKey::by_id(TABLE_ROOM, id(name)),
        KIND_ROOM_ROSTER,
        at,
        format!("the roster of {name}").into_bytes(),
    ))
}

fn thread(name: &str, at: Place) -> Batch {
    Batch::new().put(Draft::new(
        RowKey::by_id(TABLE_THREAD, id(name)),
        KIND_THREAD_AUDIENCE,
        at,
        format!("the audience of {name}").into_bytes(),
    ))
}

/// The places as the check folded them before this row: both tables scanned, rooms first.
fn scanned(view: &dyn View) -> Vec<Place> {
    [TABLE_ROOM, TABLE_THREAD]
        .iter()
        .flat_map(|table| view.scan(table, b""))
        .map(|(_, row)| row.place)
        .collect()
}

/// A view that counts the rows the view beneath it gives, and keeps what that view keeps.
struct Counted<'v> {
    view: &'v dyn View,
    rows: Cell<usize>,
}

impl View for Counted<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        let row = self.view.get(key);
        self.rows.set(self.rows.get() + usize::from(row.is_some()));
        row
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let rows = self.view.scan(table, prefix);
        self.rows.set(self.rows.get() + rows.len());
        rows
    }
    fn seq(&self) -> u64 {
        self.view.seq()
    }
    fn kept_from(&self, what: &[u8], tables: &[Name]) -> Option<Vec<u8>> {
        self.view.kept_from(what, tables)
    }
    fn keep_from(&self, what: &[u8], tables: &[Name], value: &[u8]) {
        self.view.keep_from(what, tables, value);
    }
}

/// A view that gives the rows of the one beneath it and keeps nothing.
struct Plain<'v>(&'v dyn View);

impl View for Plain<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.scan(table, prefix)
    }
    fn seq(&self) -> u64 {
        self.0.seq()
    }
}

/// The rows `roster_places` reads on `view`, and that it gives the places a scan of both tables gives there.
fn reads(view: &dyn View, step: &str) -> usize {
    let counted = Counted {
        view,
        rows: Cell::new(0),
    };
    assert_eq!(
        roster_places(&counted),
        scanned(view),
        "{step}: the kept places are the scanned ones"
    );
    assert_eq!(
        roster_places(&Plain(view)),
        scanned(view),
        "{step}: a view that keeps nothing folds the same places"
    );
    counted.rows.get()
}

#[test]
fn the_kept_roster_places_follow_every_change_of_the_rooms_and_threads() {
    let (store, mut w) = Store::open_in_memory();
    assert_eq!(
        reads(&store.snapshot(), "no roster"),
        0,
        "no roster: nothing to read"
    );
    let changes: Vec<(&str, Batch, usize)> = vec![
        ("a room", room("one", place("one")), 1),
        ("a thread", thread("t", place("thread")), 2),
        ("a second room", room("two", place("two")), 3),
        (
            "a room rewritten at another place",
            room("one", place("moved")),
            3,
        ),
        (
            "a thread removed",
            Batch::new().delete(RowKey::by_id(TABLE_THREAD, id("t"))),
            2,
        ),
        (
            "a room removed",
            Batch::new().delete(RowKey::by_id(TABLE_ROOM, id("one"))),
            1,
        ),
        (
            "the last room removed",
            Batch::new().delete(RowKey::by_id(TABLE_ROOM, id("two"))),
            0,
        ),
    ];
    for (n, (step, change, rows)) in changes.into_iter().enumerate() {
        let before = store.snapshot();
        let was = scanned(&before);
        apply(&mut w, 10 + n as u64, change);
        assert_eq!(
            reads(&store.snapshot(), step),
            rows,
            "{step}: the first check after the change folds both tables again"
        );
        assert_eq!(
            reads(&store.snapshot(), step),
            0,
            "{step}: a later moment with no change of either table reads neither"
        );
        apply(
            &mut w,
            20 + n as u64,
            Batch::new().put(Draft::new(
                RowKey::by_id(Name::new("test.other"), id(step)),
                Name::new("test.other"),
                place("home"),
                Vec::new(),
            )),
        );
        assert_eq!(
            reads(&store.snapshot(), step),
            0,
            "{step}: nor after a change of another table"
        );
        assert_eq!(
            roster_places(&before),
            was,
            "{step}: the moment before the change keeps its own places"
        );
    }
}

#[test]
fn a_second_store_keeps_its_own_roster_places() {
    let (first, mut w1) = Store::open_in_memory();
    let (second, mut w2) = Store::open_in_memory();
    apply(&mut w1, 1, room("one", place("one")));
    apply(
        &mut w2,
        1,
        room("two", place("two")).and(thread("t", place("thread"))),
    );
    assert_eq!(roster_places(&first.snapshot()), vec![place("one")]);
    assert_eq!(
        roster_places(&second.snapshot()),
        vec![place("two"), place("thread")]
    );
    assert_eq!(
        roster_places(&first.snapshot()),
        vec![place("one")],
        "the first store's places, kept, are its own"
    );
}

/// A conversation that names no room and no thread, born at `at` with its session and one turn.
fn at_home(name: &str, at: Place) -> Batch {
    let c = ConversationId::of(&[name.as_bytes()]);
    let conversation = ConversationBody {
        person: id("ana"),
        at: Moment(1),
        level: level::PRIVATE,
        within: None,
        kept: Vec::new(),
    };
    let turn = TurnBody {
        conversation: c,
        session: SessionId::of(&[b"s"]),
        author: id("ana"),
        at: Moment(1),
        follows: None,
        thread: None,
        text: format!("the words of {name}"),
        level: level::PRIVATE,
        kept: Vec::new(),
    };
    let session = SessionBody {
        conversation: c,
        at: Moment(1),
        anchor: None,
        seated: None,
        level: level::PRIVATE,
        kept: Vec::new(),
    };
    let key = turn_key(c, TurnId::of(&[name.as_bytes()]));
    Batch::new()
        .put(
            Draft::in_form(
                session_key(c, SessionId::of(&[b"s"])),
                TABLE_SESSION,
                at,
                &session,
            )
            .expect("a form encodes"),
        )
        .expect(conversation_key(c), Expected::Absent)
        .put(
            Draft::in_form(conversation_key(c), TABLE_CONVERSATION, at, &conversation)
                .expect("a form encodes"),
        )
        .expect(key.clone(), Expected::Absent)
        .put(Draft::in_form(key, TABLE_TURN, at, &turn).expect("a form encodes"))
}

#[test]
fn a_kept_put_is_judged_by_the_rosters_that_stand_when_it_is_checked() {
    let (store, mut w) = Store::open_in_memory();
    let check = |batch: &Batch| {
        check_kept_rows_over(
            &store.snapshot(),
            batch,
            &[],
            &Sources::Proved(Vec::new()),
            &[],
        )
        .map_err(|r| r.word)
    };
    let put = at_home("a person's own", place("thread"));
    assert_eq!(
        check(&put),
        Ok(()),
        "no roster at the place: a conversation that names none is born"
    );
    let named = Within::Thread(id("t"));
    apply(
        &mut w,
        1,
        Batch::new().put(Draft::new(
            core_memory::kept_readers::roster_key(named),
            KIND_THREAD_AUDIENCE,
            place("thread"),
            b"the thread's roster".to_vec(),
        )),
    );
    assert_eq!(
        check(&put),
        Err(KEPT_ROW_OUTSIDE_ITS_READING),
        "a roster at the place: it must name that roster"
    );
    assert_eq!(
        check(&put),
        Err(KEPT_ROW_OUTSIDE_ITS_READING),
        "and again from the kept places"
    );
    assert_eq!(
        check(&at_home("elsewhere", place("home"))),
        Ok(()),
        "a put at a place no roster holds is born"
    );
    apply(
        &mut w,
        2,
        Batch::new().delete(core_memory::kept_readers::roster_key(named)),
    );
    assert_eq!(
        check(&put),
        Ok(()),
        "the roster removed: the kept places do not hold it any more"
    );
    apply(&mut w, 3, room("a room", place("thread")));
    assert_eq!(
        check(&put),
        Err(KEPT_ROW_OUTSIDE_ITS_READING),
        "a room's roster at the place is judged as a thread's is"
    );
}
