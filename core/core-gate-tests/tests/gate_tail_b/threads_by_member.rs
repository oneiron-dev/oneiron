//! A reader sees only moments shared by every private thread at the same place.
//! Check the Gate's indexes against both a full scan and the membership intervals.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::Holder;
use core_gate::folded::{FoldContext, Folded};
use core_gate::judge::{THREADS_BY_MEMBER, THREADS_BY_PLACE, scope_of};
use core_gate::open::{OpenArgs, StoreAt};
use core_gate::view::Reader;
use core_gate::{Gate, Times};
use core_people::{PersonId, PersonKind};
use core_rows::memory::{EntityBody, EntityId, TABLE_ENTITY, entity_draft};
use core_rows::store::{Batch, Change, Draft, RowKey, Stamp, View};
use core_scope::log::History::FromNow;
use core_scope::reader::{Proved, reader_scope};
use core_scope::thread::{PrivateThread, sights_of_every_thread};
use core_scope::{Actor, ActorKind, KIND_THREAD_AUDIENCE, Moment, Place, TABLE_THREAD};
use core_secret::{FileKey, Keystore};
use core_store::{Snapshot, Store, WriteHandle};
use proofs_harness::proptest::prelude::*;
use std::sync::Arc;

fn id(n: u64) -> Id {
    Id::of(
        Purpose::new("test.gate.threads_by_member"),
        &[&n.to_le_bytes()],
    )
}

fn human(n: u64) -> Actor {
    Actor {
        who: id(n),
        kind: ActorKind::Human,
    }
}

fn apply(writer: &mut WriteHandle, at: u64, batch: Batch) {
    let stamp = Stamp {
        who: id(1),
        when: Moment(at),
        basis: id(50),
        machine: id(51),
    };
    writer.apply(Change::from_batch(batch, &stamp)).unwrap();
}

fn put(thread: &PrivateThread) -> Batch {
    // The row stamp is deliberately not the decoded place.
    Batch::new().put(Draft::new(
        RowKey::by_id(TABLE_THREAD, thread.thread()),
        KIND_THREAD_AUDIENCE,
        Place::whole_world(id(99)),
        thread.to_bytes(),
    ))
}

const NOW: Times = Times {
    recording: Moment(30),
    authority: Moment(30),
};

fn check(gate: &Gate, snapshot: Snapshot, expected: &[u64]) {
    let mut read = gate.read_state(NOW);
    read.folded = Arc::new(Folded::from_rows(&snapshot, &FoldContext::of(&read)).unwrap());
    let guest = id(2);
    Arc::make_mut(&mut read.folded)
        .people
        .admit(PersonId(guest), PersonKind::Human);
    read.snapshot = snapshot;
    let view = &read.snapshot;
    let threads: Vec<_> = view
        .scan(&TABLE_THREAD, b"")
        .into_iter()
        .map(|(_, row)| PrivateThread::from_bytes(&row.body).unwrap())
        .collect();
    let sights = sights_of_every_thread(&threads, &guest);
    let scanned = reader_scope(guest, NOW.authority, Proved::Sights(&sights));
    let actual = scope_of(&read, &Holder::person(guest), read.folded.role_value());
    let Reader::Value(scope) = actual else {
        panic!("ordinary guest")
    };
    assert_eq!(scope, scanned);
    let mut visible = Vec::new();
    for at in 4..=12 {
        let key = RowKey::by_id(TABLE_ENTITY, id(100 + at));
        let row = core_memory::read_row_by_one_reader(view, &scope, &key);
        assert_eq!(
            row,
            core_memory::read_row_by_one_reader(view, &scanned, &key)
        );
        if row.is_some() {
            visible.push(at);
        }
    }
    assert_eq!(visible, expected);
}

fn sequence(
    gate: &Gate,
    [member, place]: [bool; 2],
    [join, leave, rejoin, quit, remove, second]: [u64; 6],
) {
    let folder = tempfile::tempdir().unwrap();
    let key = Arc::new(FileKey::generate());
    let open = || {
        let (store, mut writer) = Store::open(folder.path(), key.clone(), "threads").unwrap();
        if member {
            writer.keep_index(THREADS_BY_MEMBER);
        }
        if place {
            writer.keep_index(THREADS_BY_PLACE);
        }
        (store, writer)
    };
    let (store, mut writer) = open();
    let here = Place::whole_world(id(3));
    for at in 4..=12 {
        let body = EntityBody::new(Name::new("test.note"), at.to_string());
        let draft = entity_draft(EntityId(id(100 + at)), here, &body);
        apply(&mut writer, at, Batch::new().put(draft));
    }
    let maker = human(1);
    let guest = human(2);
    let start = |n| {
        PrivateThread::start(id(n), id(4), here, &maker, Moment(3))
            .unwrap()
            .roster
    };
    let add = |t: &PrivateThread, at| {
        t.add(&maker, guest.who, FromNow, Moment(at))
            .unwrap()
            .roster
    };
    let mut step = |batch, expected: &[u64]| {
        apply(&mut writer, 20, batch);
        check(gate, store.snapshot(), expected);
    };
    let a = start(5);
    step(put(&a), &[]);
    let a = add(&a, join);
    step(put(&a), &(join..13).collect::<Vec<_>>());
    let a = a.leave(&guest, Moment(leave)).unwrap().roster;
    let first: Vec<_> = (join..leave).collect();
    step(put(&a), &first);
    let held = store.snapshot();
    let a = add(&a, rejoin);
    let both: Vec<_> = (join..leave).chain(rejoin..13).collect();
    step(put(&a), &both);
    let b = add(&start(6), second);
    let common: Vec<_> = both.iter().copied().filter(|t| *t >= second).collect();
    step(put(&b), &common);
    drop((store, writer));

    let (store, mut writer) = open();
    let mut step = |batch, expected: &[u64]| {
        apply(&mut writer, 21, batch);
        check(gate, store.snapshot(), expected);
    };
    step(
        Batch::new().delete(RowKey::by_id(TABLE_THREAD, b.thread())),
        &both,
    );
    let left = a.leave(&guest, Moment(quit)).unwrap().roster;
    let right = a.remove(&maker, guest.who, Moment(remove)).unwrap().roster;
    let end = quit.min(remove);
    let visible: Vec<_> = both.into_iter().filter(|t| *t < end).collect();
    let merged = left.merge(&right).unwrap();
    step(put(&merged), &visible);
    step(put(&right.merge(&left).unwrap()), &visible);
    let erased = merged.erase(guest.who, maker.who, Moment(end)).roster;
    step(put(&erased), &[]);
    check(gate, held, &first);
}

fn gate() -> Gate {
    OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), NOW)
        .first_person("Founder")
        .open()
        .unwrap()
}

#[test]
fn scope_and_visible_rows_match_a_scan_with_both_either_or_neither_index() {
    let gate = gate();
    for indexes in [[true, true], [true, false], [false, true], [false, false]] {
        sequence(&gate, indexes, [5, 7, 9, 11, 10, 6]);
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 32,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn overlapping_threads_narrow_both_periods_of_membership(
        indexes in any::<[bool; 2]>(),
        join in 4u64..=5,
        leave in 6u64..=7,
        rejoin in 8u64..=9,
        quit in 10u64..=13,
        remove in 10u64..=13,
        second in 4u64..=13,
    ) {
        sequence(&gate(), indexes, [join, leave, rejoin, quit, remove, second]);
    }
}
