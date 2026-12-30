//! Readers of published moments and LMDB records beside the single writer.

#![cfg(feature = "lmdb")]

use crate::tests::{BUILD, JOURNAL, commit, draft, key, put, value};
use crate::{Batch, Expected, LmdbOptions, Store, View, thread_rows_read, words};
use core_secret::FileKey;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier};

#[test]
fn concurrent_readers_see_monotonic_isolated_snapshots_beside_single_writer() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (store, mut writer) = JOURNAL.open(dir.path(), &fk);
    commit(&mut writer, put("a", "0").put(draft("b", "0")));
    let base_epoch = store.snapshot_epoch();
    assert!(base_epoch >= 1);

    let readers = 8;
    let commits = 40;
    let done = Arc::new(AtomicBool::new(false));
    let barrier = Arc::new(Barrier::new(readers + 1));
    let mut handles = Vec::with_capacity(readers);
    for _ in 0..readers {
        let store = store.clone();
        let done = done.clone();
        let barrier = barrier.clone();
        handles.push(std::thread::spawn(move || {
            let first = store.snapshot();
            barrier.wait();
            let mut last_seq = first.seq();
            let mut last_epoch = base_epoch;
            loop {
                let (epoch, snap) = store.snapshot_with_epoch();
                let isolated = snap.with_isolated_fault();
                assert!(epoch >= last_epoch);
                assert!(isolated.seq() >= last_seq);
                // Each commit publishes exactly one new pair in this run.
                assert_eq!(epoch - base_epoch, isolated.seq() - 1);
                last_epoch = epoch;
                last_seq = isolated.seq();

                let before = thread_rows_read();
                let a = value(&isolated, "a").unwrap();
                let b = value(&isolated, "b").unwrap();
                assert_eq!(a, b, "torn read across commits");
                assert_eq!(a, (last_seq - 1).to_string());
                assert_eq!(thread_rows_read() - before, 2);
                assert!(isolated.fault().is_none());
                assert!(store.durable_seq() >= last_seq);
                if done.load(Ordering::Acquire) {
                    break;
                }
            }
            // Both slots have been reused, but this reader still holds the initial pair.
            assert_eq!(value(&first, "a").as_deref(), Some("0"));
            assert_eq!(value(&first, "b").as_deref(), Some("0"));
        }));
    }

    barrier.wait();
    for n in 1..=commits {
        let text = n.to_string();
        let prev = store.snapshot().get(&key("a")).unwrap().version();
        let batch = Batch::new()
            .expect(key("a"), Expected::Version(prev))
            .put(draft("a", &text))
            .put(draft("b", &text));
        assert_eq!(commit(&mut writer, batch).seq, n + 1);
    }
    done.store(true, Ordering::Release);
    for handle in handles {
        handle.join().unwrap();
    }

    let (epoch, snap) = store.snapshot_with_epoch();
    assert_eq!(epoch, base_epoch + commits);
    assert_eq!(value(&snap, "a").as_deref(), Some("40"));
    assert_eq!(value(&snap, "b").as_deref(), Some("40"));
    let (shown_epoch, shown) = store.shown_with_epoch();
    assert_eq!((shown_epoch, shown.seq()), (epoch, snap.seq()));
    assert!(value(&shown, "a").is_none());

    // An isolated fault still sees same-sequence erasure, without reporting it to the store.
    let isolated = snap.with_isolated_fault();
    writer.compact_erasing(0).unwrap();
    let mark = store.unread_so_far();
    assert_eq!(isolated.fault().unwrap().word, words::MOMENT_GONE);
    assert!(store.unread_since(mark).is_none());
    assert_eq!(snap.fault().unwrap().word, words::MOMENT_GONE);
    assert_eq!(store.unread_since(mark).unwrap().word, words::MOMENT_GONE);
}

#[test]
fn lmdb_concurrent_read_transactions_scale_with_max_readers_beside_writer() {
    let dir = tempfile::tempdir().unwrap();
    let options = LmdbOptions::with_max_readers(384);
    let (store, mut writer) =
        Store::open_lmdb_with_options(dir.path(), FileKey::generate(), BUILD, options).unwrap();
    assert_eq!(store.lmdb_max_readers(), Some(384));

    for n in 1..=16 {
        commit(&mut writer, put(&format!("k{n}"), &format!("v{n}")));
    }
    assert!(store.lmdb_read_record(1).unwrap().is_some());

    let readers = 12;
    let done = Arc::new(AtomicBool::new(false));
    let barrier = Arc::new(Barrier::new(readers + 1));
    let mut handles = Vec::with_capacity(readers);
    for number in 1..=readers {
        let store = store.clone();
        let done = done.clone();
        let barrier = barrier.clone();
        handles.push(std::thread::spawn(move || {
            let initial = store.lmdb_read_record(number as u64);
            barrier.wait();
            let initial = initial.unwrap();
            assert!(initial.is_some(), "missing committed record {number}");
            loop {
                let raw = store.lmdb_read_record(number as u64).unwrap();
                assert_eq!(raw, initial, "changed committed record {number}");
                assert!(store.snapshot().seq() >= 16);
                if done.load(Ordering::Acquire) {
                    break;
                }
            }
        }));
    }

    barrier.wait();
    for n in 17..=40 {
        commit(&mut writer, put(&format!("k{n}"), &format!("v{n}")));
    }
    done.store(true, Ordering::Release);
    for handle in handles {
        handle.join().unwrap();
    }
    assert!(store.lmdb_read_record(40).unwrap().is_some());
    assert!(store.lmdb_active_readers().unwrap() > 0);

    writer.compact().unwrap();
    writer.scrub().unwrap();
    assert!(store.is_alive());
    assert_eq!(store.lmdb_max_readers(), Some(384));
    assert_eq!(value(&store.snapshot(), "k40").as_deref(), Some("v40"));
    assert!(store.lmdb_read_record(40).unwrap().is_none());
    commit(&mut writer, put("k41", "v41"));
    assert!(store.lmdb_read_record(41).unwrap().is_some());
}
