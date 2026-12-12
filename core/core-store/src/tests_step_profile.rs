//! The step profile's two places in the Store (row step-profile-of-notes-find-and-create): a snapshot copy that carries
//! a call's handle times each raw read in that call's body's span, and the write path of a folder store reads where the
//! store's build begins, where the journal's append is called and the ONE sync of the journal, in that order.

use crate::tests::{JOURNAL, T, commit, key, put, stamp};
use crate::{Change, Store, View};
use core_rows::time::{Step, StepClock, StepObserver};
use core_secret::FileKey;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// A steady clock one microsecond on at each reading, and the count of its readings.
fn counting() -> (Arc<StepObserver>, Arc<AtomicU64>) {
    let readings = Arc::new(AtomicU64::new(0));
    let count = readings.clone();
    let clock: StepClock = Arc::new(move || count.fetch_add(1, Ordering::Relaxed) + 1);
    (Arc::new(StepObserver::new(clock)), readings)
}

/// On the journal in a folder, one call's chain is whole: its body's four raw reads of a copy of the snapshot (a hit, a
/// miss, a scan, a range) are its `memory_reads`, a read after the body's span is not timed, and the commit reads the
/// store's build, the journal's append, the sync's entry and its return. Each read of the clock is one of those.
#[test]
fn a_folder_commit_reads_its_store_steps_in_order_and_a_copy_times_only_the_body_reads() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (store, mut w) = JOURNAL.open(dir.path(), &fk);
    commit(&mut w, put("a", "1"));
    let (observer, readings) = counting();
    let steps = observer.line_read();
    steps.begin(Step::Parse);
    steps.begin(Step::Admission);
    let mut snapshot = store.snapshot();
    snapshot.carry_steps(steps.clone());
    let copy = snapshot.clone();
    assert!(
        copy.get(&key("a")).is_some(),
        "before the body's span a read is not timed"
    );
    assert_eq!(readings.load(Ordering::Relaxed), 4);
    steps.begin(Step::PackBody);
    assert!(copy.get(&key("a")).is_some());
    assert!(copy.get(&key("none")).is_none(), "a miss is a read too");
    assert_eq!(copy.scan(&T, b"").len(), 1);
    assert_eq!(copy.scan_range(&T, b"", None, 10).len(), 1);
    steps.begin(Step::CommitPrepare);
    assert!(
        copy.get(&key("a")).is_some(),
        "after the body's span a read is not timed"
    );
    assert_eq!(readings.load(Ordering::Relaxed), 5 + 4 * 2 + 1);
    w.carry_steps(Some(steps.clone()));
    w.apply_proved(Change::from_batch(put("b", "2"), &stamp()))
        .expect("the commit lands");
    assert_eq!(
        readings.load(Ordering::Relaxed),
        14 + 4,
        "the store's build, the append, the sync's entry and its return"
    );
    steps.begin(Step::ReceiptView);
    steps.begin(Step::Reply);
    steps.end();
    let times = steps.times().expect("a whole chain");
    assert_eq!(
        (times.reads, times.of(Step::MemoryReads)),
        (4, 4),
        "four reads of one microsecond each"
    );
    assert_eq!(
        times.of(Step::JournalSync),
        1,
        "the sync is the span from its entry to its return"
    );
    assert_eq!(
        times.steps.iter().sum::<u64>() + 2,
        times.whole,
        "the whole span lies around the steps by its own two readings"
    );
    assert_eq!(
        store
            .snapshot()
            .get(&key("b"))
            .and_then(|row| row.read::<String>()),
        Some("2".to_string())
    );
}

/// With no handle carried, `apply_proved` reads nothing, and a handle carried goes with the one commit it was carried
/// for. A store whose engine reaches no disk by a sync of its own (in memory) reads nothing past the append's call:
/// the call's chain breaks off and gives no times.
#[test]
fn without_a_handle_nothing_is_read_and_an_engine_with_no_sync_of_its_own_breaks_the_chain_off() {
    let (store, mut w) = Store::open_in_memory();
    let (observer, readings) = counting();
    w.apply_proved(Change::from_batch(put("a", "1"), &stamp()))
        .expect("the commit lands");
    assert_eq!(readings.load(Ordering::Relaxed), 0);
    let steps = observer.line_read();
    for step in [
        Step::Parse,
        Step::Admission,
        Step::PackBody,
        Step::CommitPrepare,
    ] {
        steps.begin(step);
    }
    w.carry_steps(Some(steps.clone()));
    w.apply_proved(Change::from_batch(put("b", "2"), &stamp()))
        .expect("the commit lands");
    assert_eq!(
        readings.load(Ordering::Relaxed),
        6 + 2,
        "the store's build and the append's call alone"
    );
    w.apply_proved(Change::from_batch(put("c", "3"), &stamp()))
        .expect("the commit lands");
    assert_eq!(
        readings.load(Ordering::Relaxed),
        6 + 2,
        "the handle went with the one commit it was carried for"
    );
    steps.begin(Step::ReceiptView);
    steps.begin(Step::Reply);
    steps.end();
    assert_eq!(steps.times(), None);
    assert!(store.snapshot().get(&key("b")).is_some());
}
