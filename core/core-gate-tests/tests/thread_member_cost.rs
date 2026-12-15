//! One test in its own binary: rows_read counts every read in the process.
use core_base::fingerprint::{Id, Purpose};
use core_decls::grant::Holder;
use core_gate::commit::commit_at;
use core_gate::judge::scope_of;
use core_gate::open::{OpenArgs, StoreAt, VERB_OPEN, plan_of};
use core_gate::view::Reader;
use core_gate::{CallId, Gate, Origin, ReceiptEnd, Times};
use core_people::{PersonId, PersonKind};
use core_rows::store::{Batch, Draft, RowKey, View};
use core_scope::thread::PrivateThread;
use core_scope::{Actor, ActorKind, KIND_THREAD_AUDIENCE, Moment, Place, TABLE_THREAD};
use core_secret::Keystore;
use core_store::rows_read;
use std::time::Instant;

fn id(n: u64) -> Id {
    Id::of(Purpose::new("test.gate.thread_cost"), &[&n.to_le_bytes()])
}

fn times(n: u64) -> Times {
    Times {
        recording: Moment(n),
        authority: Moment(n),
    }
}

fn thread(n: u64, world: u64, starter: u64) -> Draft {
    let place = Place::whole_world(id(world));
    let who = Actor {
        who: id(starter),
        kind: ActorKind::Human,
    };
    let t = PrivateThread::start(id(n), id(7), place, &who, Moment(2))
        .unwrap()
        .roster;
    Draft::new(
        RowKey::by_id(TABLE_THREAD, t.thread()),
        KIND_THREAD_AUDIENCE,
        place,
        t.to_bytes(),
    )
}

fn write(gate: &mut Gate, at: u64, batch: Batch) {
    let plan = plan_of(
        CallId::of(&[&at.to_le_bytes()]),
        VERB_OPEN,
        Holder::machine(gate.machine()),
        Origin::Host,
        ReceiptEnd::Applied,
        batch,
    );
    let start = Instant::now();
    commit_at(gate, plan, times(at)).unwrap();
    println!("commit_at at {at}: {:?}", start.elapsed());
}

fn measure(gate: &Gate) -> (Reader, u64) {
    let read = gate.read_state(times(2000));
    let scope = || scope_of(&read, &Holder::person(id(1)), read.folded.role_value());
    let _ = scope();
    let start = rows_read();
    let reader = scope();
    (reader, rows_read() - start)
}

#[test]
fn reads_only_memberships_and_their_places_even_after_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let open = |at| {
        let keys = Keystore::open(&dir.path().join("keys")).unwrap();
        let store = StoreAt::Folder(dir.path().join("vault"));
        let mut gate = OpenArgs::new(store, keys, times(at))
            .first_person("Founder")
            .open()
            .unwrap();
        gate.folded.people.admit(PersonId(id(1)), PersonKind::Human);
        gate
    };
    let mut gate = open(1);
    assert!(
        gate.read_state(times(1))
            .snapshot
            .scan(&TABLE_THREAD, b"")
            .is_empty()
    );
    let (_, baseline) = measure(&gate);
    // Three memberships across two places. At world 8, thread 13 excludes the reader.
    let fixed = Batch::new()
        .put(thread(10, 8, 1))
        .put(thread(11, 8, 1))
        .put(thread(12, 9, 1))
        .put(thread(13, 8, 2));
    write(&mut gate, 3, fixed);
    let (expected, _) = measure(&gate);
    let Reader::Value(scope) = &expected else {
        panic!("ordinary reader")
    };
    assert_eq!(scope.sights.len(), 1);
    assert_eq!(scope.sights[0].place, Place::whole_world(id(9)));
    let mut added = 0;
    for n in [0, 100, 1000] {
        if n > added {
            let mut batch = Batch::new();
            for i in added..n {
                batch = batch.put(thread(100 + i, 2000 + i, 2));
            }
            write(&mut gate, 4 + n, batch);
            added = n;
        }
        let (actual, total) = measure(&gate);
        assert_eq!(actual, expected);
        println!("unrelated={n} scope.thread reads={}", total - baseline);
        assert_eq!(total - baseline, 3 + 4);
    }
    drop(gate);
    let start = Instant::now();
    let reopened = open(1500);
    println!("reopen with 1004 threads: {:?}", start.elapsed());
    assert_eq!(measure(&reopened), (expected, baseline + 3 + 4));
}
