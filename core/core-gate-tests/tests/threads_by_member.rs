//! Compare the Gate's scope and actual Memory reads to the original full-table rule.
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
use core_scope::{
    Actor, ActorKind, KIND_THREAD_AUDIENCE, Moment, Place, TABLE_THREAD, VaultStanding::Other,
};
use core_secret::{FileKey, Keystore};
use core_store::{Snapshot, Store, WriteHandle};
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
    read.folded = Folded::from_rows(&snapshot, &FoldContext::of(&read)).unwrap();
    let guest = id(2);
    read.folded.people.admit(PersonId(guest), PersonKind::Human);
    read.snapshot = snapshot;
    let view = &read.snapshot;
    // No other sights: no grants, rooms or projects in these stores.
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

fn sequence(gate: &Gate, member: bool, place: bool) {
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
    let empty = add(&a, 5).leave(&guest, Moment(5)).unwrap().roster;
    step(put(&empty), &[]);
    if member {
        assert!(
            store
                .snapshot()
                .indexed(&THREADS_BY_MEMBER, &guest.who.to_stored())
                .unwrap()
                .is_empty()
        );
    }
    let a = add(&a, 5);
    step(put(&a), &[5, 6, 7, 8, 9, 10, 11, 12]);
    let a = a.leave(&guest, Moment(7)).unwrap().roster;
    step(put(&a), &[5, 6]);
    let held = store.snapshot();
    let a = add(&a, 9);
    let both = &[5, 6, 9, 10, 11, 12];
    step(put(&a), both);
    let b = start(6);
    step(put(&b), &[]);
    let b = add(&b, 6);
    step(put(&b), &[6, 9, 10, 11, 12]);
    let b = b.leave(&guest, Moment(10)).unwrap().roster;
    step(put(&b), &[6, 9]);
    drop((store, writer));

    let (store, mut writer) = open();
    check(gate, store.snapshot(), &[6, 9]);
    let mut step = |batch, expected: &[u64]| {
        apply(&mut writer, 21, batch);
        check(gate, store.snapshot(), expected);
    };
    let delete = |t: &PrivateThread| Batch::new().delete(RowKey::by_id(TABLE_THREAD, t.thread()));
    step(delete(&b), both);
    let left = a.leave(&guest, Moment(11)).unwrap().roster;
    let right = a.remove(&maker, guest.who, Moment(10)).unwrap().roster;
    step(put(&left), &[5, 6, 9, 10]);
    let merged = left.merge(&right).unwrap();
    step(put(&merged), &[5, 6, 9]);
    step(put(&right), &[5, 6, 9]);
    step(put(&right.merge(&left).unwrap()), &[5, 6, 9]);
    let erased = merged.erase(guest.who, maker.who, Moment(10)).roster;
    step(put(&erased), &[]);
    let back = erased
        .add_let_back_in(&maker, Other, guest.who, FromNow, Moment(11))
        .unwrap()
        .roster;
    step(put(&back), &[11, 12]);
    step(delete(&back), &[]);
    check(gate, held, &[5, 6]);
}

#[test]
fn scope_and_visible_rows_match_a_scan_with_both_either_or_neither_index() {
    let gate = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), NOW)
        .first_person("Founder")
        .open()
        .unwrap();
    for (member, place) in [(true, true), (true, false), (false, true), (false, false)] {
        sequence(&gate, member, place);
    }
}
