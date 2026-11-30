//! Tests of the third pass: the pilot's finding PF-1, one test per form of it, held as card T8
//! decided it (the feed tells every change of every key, whatever its kind; a put under another
//! kind or place is a removal and a put), and the crash point that goes with the call it was armed for. Tests of behaviour on
//! disk run against each engine of [`disks`].

use crate::tests::*;
use crate::*;
use core_base::register::Name;
use core_rows::scope::Moment;
use core_secret::FileKey;
use std::collections::BTreeMap;
use std::sync::Arc;

fn resync(reader: &[u8], through: u64, at: u64) -> Op {
    Op::Resync { reader: reader.to_vec(), through, at: Moment(at) }
}
fn ack(reader: &[u8], through: u64, at: u64) -> Op {
    Op::Acknowledge { reader: reader.to_vec(), through, at: Moment(at) }
}
fn foreign(k: &str) -> Draft {
    Draft::new(key(k), UNKNOWN, place(), vec![0xfe, 0x01])
}

/// What a reader (an index, a hook) holds: the rows of the fresh state it resynced from, with
/// every page it read applied in order, each with its kind (a kind this machine does not know
/// marks the row unknown). PF-1 was a reader holding a row that had left its sight.
#[derive(Debug, Default, PartialEq)]
struct ReaderCopy(BTreeMap<RowKey, Name>);

impl ReaderCopy {
    fn of(state: &Snapshot) -> ReaderCopy {
        ReaderCopy(state.scan(&T, b"").into_iter().map(|(k, r)| (RowKey::new(T, k), r.kind)).collect())
    }
    /// Reads every page there is, applies it, and acknowledges it.
    fn catch_up(&mut self, store: &Store, w: &mut WriteHandle, reader: &[u8], at: u64) -> Vec<FeedItem> {
        let page = store.read_feed(reader, 100).unwrap();
        for item in &page.items {
            if item.entry.deleted {
                self.0.remove(&item.entry.key);
            } else {
                self.0.insert(item.entry.key.clone(), item.entry.kind.clone());
            }
        }
        ops(w, vec![ack(reader, page.through, at)]).unwrap();
        page.items
    }
}

fn entries(feed: &[FeedEntry]) -> Vec<(String, Name, bool)> {
    feed.iter().map(|e| (String::from_utf8(e.key.key.clone()).unwrap(), e.kind.clone(), e.deleted)).collect()
}

/// Old-fix property ST25 of brief 06 (the table in `NOTES.md`).
#[test]
fn st_8_pf_1_form_1_a_put_under_another_kind_tells_a_reader_of_the_old_kind_that_the_row_left() {
    let fk = Arc::new(FileKey::generate());
    for d in disks() {
        let dir = tempfile::tempdir().unwrap();
        let feed = {
            let (store, mut w) = d.open(dir.path(), &fk);
            w.set_kinds(&known()).unwrap();
            ops(&mut w, vec![resync(b"index", 0, 0)]).unwrap(); // 1
            let mut copy = ReaderCopy::default();
            commit(&mut w, put("a", "known")); // 2
            copy.catch_up(&store, &mut w, b"index", 1); // 3
            assert_eq!(copy.0.get(&key("a")), Some(&K));

            // The same key put again under a kind this machine does not know (PF-1, form 1).
            let c = commit(&mut w, Batch::new().put(foreign("a"))); // 4
            assert_eq!(
                entries(&store.feed_since(c.seq - 1)),
                [("a".into(), K, true), ("a".into(), UNKNOWN, false)],
                "{}: a delete under the old kind, then the put, in one commit",
                d.name
            );
            let told = copy.catch_up(&store, &mut w, b"index", 2); // 5
            assert_eq!(told.len(), 2, "{}: the put of the unknown kind is told too (card T8)", d.name);
            assert!(told[0].entry.deleted && told[0].entry.kind == K && told[0].place == place());
            assert!(!told[1].entry.deleted && told[1].entry.kind == UNKNOWN);
            assert_eq!(copy, ReaderCopy::of(&store.snapshot()), "{}: the reader holds the row as unknown", d.name);
            assert_eq!(copy.0.get(&key("a")), Some(&UNKNOWN));

            // A put under the same kind is one entry, as before.
            let c = commit(&mut w, put("b", "1")); // 6
            commit(&mut w, put("b", "2")); // 7
            assert_eq!(entries(&store.feed_since(c.seq - 1)), [("b".into(), K, false), ("b".into(), K, false)]);

            // Inside one change, each change of kind is told against the row the steps before it left.
            let c = commit(&mut w, Batch::new().put(draft("c", "1")).put(foreign("c")).put(draft("c", "2"))); // 8
            assert_eq!(
                entries(&store.feed_since(c.seq - 1)),
                [
                    ("c".into(), K, false),
                    ("c".into(), K, true),
                    ("c".into(), UNKNOWN, false),
                    ("c".into(), UNKNOWN, true),
                    ("c".into(), K, false)
                ]
            );
            // The row of the unknown kind goes back to a known one: its readers are told the put.
            let c = commit(&mut w, put("a", "known again")); // 9
            assert_eq!(entries(&store.feed_since(c.seq - 1)), [("a".into(), UNKNOWN, true), ("a".into(), K, false)]);
            copy.catch_up(&store, &mut w, b"index", 3);
            assert_eq!(copy, ReaderCopy::of(&store.snapshot()), "{}", d.name);

            // A put that moves the row to another place, kind unchanged, is a removal under the old
            // place and a put under the new (card T8).
            let elsewhere = Draft::new(key("b"), K, other_place(), vec![3]);
            let c = commit(&mut w, Batch::new().put(elsewhere)); // 11
            let moved = &store.read_feed(b"index", 100).unwrap().items;
            assert_eq!(entries(&store.feed_since(c.seq - 1)), [("b".into(), K, true), ("b".into(), K, false)]);
            assert_eq!((moved[0].place, moved[1].place), (place(), other_place()), "{}", d.name);
            copy.catch_up(&store, &mut w, b"index", 4);
            assert_eq!(copy, ReaderCopy::of(&store.snapshot()), "{}", d.name);
            store.feed_since(0)
        };
        // The records replay to the same feed, and so does the image of a compaction.
        let (store, mut w) = d.open(dir.path(), &fk);
        assert_eq!(store.feed_since(0), feed, "{}: replayed", d.name);
        w.compact().unwrap();
        drop((store, w));
        let (store, _w) = d.open(dir.path(), &fk);
        assert_eq!(store.feed_since(0), feed, "{}: from the image", d.name);
    }
}

// The condition changed with card T8 (the test keeps its name, rule 5 of the wave): a change of the
// kinds known moves no reader and takes no commit; a row deleted while its kind is unknown is told.
/// Old-fix property ST25 of brief 06 (the table in `NOTES.md`).
#[test]
fn st_8_pf_1_form_2_a_change_of_the_kinds_known_puts_every_reader_in_a_gap() {
    let fk = Arc::new(FileKey::generate());
    for d in disks() {
        let dir = tempfile::tempdir().unwrap();
        let feed = {
            let (store, mut w) = d.open(dir.path(), &fk);
            w.set_kinds(&known()).unwrap();
            ops(&mut w, vec![resync(b"index", 0, 0), resync(b"idle", 0, 0)]).unwrap(); // 1
            let mut copy = ReaderCopy::default();
            commit(&mut w, put("a", "1")); // 2
            copy.catch_up(&store, &mut w, b"index", 1); // 3

            // The kind is made unknown: no commit, no reader moved, the feed kept whole.
            let before = store.snapshot();
            let kept = store.feed_since(0);
            let c = w.set_kinds(&table_of(vec![])).unwrap();
            assert_eq!(c.seq, before.seq(), "{}: the table takes no commit number", d.name);
            assert_eq!(store.feed_since(0), kept, "{}: registering a table does not clear the feed", d.name);
            assert_eq!(store.feed_pruned_through(), 0);
            assert!(store.read_feed(b"index", 10).unwrap().items.is_empty());
            assert_eq!(store.read_feed(b"idle", 10).unwrap().items.len(), 1, "{}: the idle reader is at its place", d.name);

            // The row is deleted while its kind is unknown (PF-1, form 2): the reader is told.
            commit(&mut w, Batch::new().delete(key("a"))); // 4
            let told = copy.catch_up(&store, &mut w, b"index", 2); // 5
            assert_eq!(told.len(), 1, "{}", d.name);
            assert!(told[0].entry.deleted && told[0].entry.kind == K);
            assert!(!copy.0.contains_key(&key("a")), "{}: the deleted row is not held for ever", d.name);

            // The kind is known again: still no gap; the next put is told as usual.
            w.set_kinds(&known()).unwrap();
            commit(&mut w, put("b", "2")); // 6
            copy.catch_up(&store, &mut w, b"index", 3); // 7
            assert_eq!(copy, ReaderCopy::of(&store.snapshot()), "{}", d.name);
            store.feed_since(0)
        };
        // A store opened again with another table keeps the feed and every reader's place
        // (the second reader's finding: a reopen with a new kind cleared it).
        let (store, mut w) = d.open(dir.path(), &fk);
        let more = KindDecl::new(UNKNOWN, T, Shape::Record).stays_on_one_machine("a kind that arrives at a reopen");
        w.set_kinds(&table_of(vec![KindDecl::new(K, T, Shape::Table), more])).unwrap();
        assert_eq!(store.feed_since(0), feed, "{}", d.name);
        let idle = store.read_feed(b"idle", 100).unwrap();
        assert_eq!(idle.items.len(), 3, "{}: put a, delete a, put b", d.name);
        let idle_at = store.cursor(b"idle").expect("the idle reader has its place");
        w.compact().unwrap();
        drop((store, w));
        let (store, _w) = d.open(dir.path(), &fk);
        assert_eq!(store.feed_since(0), feed, "{}: from the image", d.name);
        // The idle reader's place and the page it reads from there are in the image too.
        assert_eq!(store.cursor(b"idle"), Some(idle_at), "{}: the idle cursor, from the image", d.name);
        assert_eq!(store.read_feed(b"idle", 100).unwrap(), idle, "{}: the idle reader's page, from the image", d.name);
    }
    // The table's rows: a reader at a place stays at its place when it reads; one with no place does not read.
    assert!(FEED_PLACE_LIFE.go(FeedPlace::Place, FeedMove::Read, FeedPlace::Place).is_ok());
    assert!(!FEED_PLACE_LIFE.allows(FeedPlace::NoCursor, FeedMove::Read));
}

/// Old-fix property ST24 of brief 06 (the table in `NOTES.md`).
#[test]
fn a_table_that_changes_no_kind_known_takes_no_commit_and_moves_no_reader() {
    let (store, mut w) = Store::open_in_memory();
    // Before the first commit there is no row and no reader, and every state ever taken is the
    // empty one: a new store still waits for its first commit at 0.
    assert_eq!(w.set_kinds(&known()).unwrap().seq, 0);
    assert_eq!(w.set_kinds(&table_of(vec![])).unwrap().seq, 0);
    assert_eq!(w.set_kinds(&known()).unwrap().seq, 0);
    assert_eq!((store.snapshot().seq(), store.feed_pruned_through()), (0, 0));
    ops(&mut w, vec![resync(b"r", 0, 0)]).unwrap(); // 1
    commit(&mut w, put("a", "1")); // 2
    // Another declaration of a kind already known: what is shown is the same.
    let stays = || KindDecl::new(K, T, Shape::Table).stays_on_one_machine("only the travel class changes");
    assert_eq!(w.set_kinds(&table_of(vec![stays()])).unwrap().seq, 2);
    assert!(!store.kind(&K).unwrap().travels());
    assert_eq!(store.read_feed(b"r", 10).unwrap().items.len(), 1, "the reader is at its place");
    // The same table again: nothing at all.
    assert_eq!(w.set_kinds(&table_of(vec![stays()])).unwrap().seq, 2);
    assert_eq!(store.feed_pruned_through(), 0);
}

#[test]
fn a_crash_point_armed_for_a_call_that_ends_without_reaching_it_cuts_no_later_call() {
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    let opened: Vec<(&str, (Store, WriteHandle))> = std::iter::once(("memory", Store::open_in_memory_on(Arc::new(StepFiles::new(None)))))
        .chain(disks().into_iter().map(|d| (d.name, d.open(&dir.path().join(d.name), &fk))))
        .collect();
    for (name, (store, mut w)) in opened {
        w.set_kinds(&known()).unwrap();
        ops(&mut w, vec![resync(b"r", 0, 0)]).unwrap();
        commit(&mut w, put("a", "1"));
        let mut value = 0;
        let mut lands = |w: &mut WriteHandle, what: &str| {
            value += 1;
            let c = w.apply(Change::from_batch(put("c", &value.to_string()), &stamp()));
            assert!(c.is_ok(), "{name}: the commit after {what} was cut: {c:?}");
        };
        for n in 1..=WriteHandle::COMMIT_STEPS {
            assert!(w.stop_after_step(n));
            let stale = put("b", "x").expect(key("a"), Expected::Absent);
            assert_eq!(w.apply(Change::from_batch(stale, &stamp())).unwrap_err().word, words::STALE);
            lands(&mut w, "a refused change");
            assert!(w.stop_after_step(n));
            assert_eq!(w.apply_proved(Change { expects: vec![], ops: vec![ack(b"r", 999, 1)] }).unwrap_err().word, words::CURSOR_AHEAD);
            lands(&mut w, "a refused proved change");
            assert!(w.stop_after_step(n));
            assert_eq!(w.set_kinds(&known()).unwrap().seq, store.snapshot().seq());
            lands(&mut w, "the same table of kinds");
            assert!(w.stop_after_step(n));
            assert_eq!(w.prune_feed(Moment(0), u64::MAX).unwrap(), store.feed_pruned_through());
            lands(&mut w, "a prune with nothing to prune");
            assert!(w.stop_after_step(n));
            assert_eq!(w.compact_when_larger(u64::MAX).unwrap(), None);
            lands(&mut w, "a compaction not needed");
        }
        // A table of kinds that writes a record never reaches step 7 ("blobs freed").
        assert!(w.stop_after_step(7));
        let stays = KindDecl::new(K, T, Shape::Table).stays_on_one_machine("a record without a commit number");
        w.set_kinds(&table_of(vec![stays])).unwrap();
        lands(&mut w, "a table of kinds armed at a step it has not");
        // A commit has no step of a compaction; the compaction after it runs whole.
        for n in 1..=WriteHandle::COMPACTION_STEPS {
            assert!(w.stop_after_compaction_step(n));
            lands(&mut w, "a compaction step armed");
            w.compact().unwrap();
            assert!(w.stop_after_compaction_step(n));
            assert_eq!(w.compact_when_larger(u64::MAX).unwrap(), None);
            w.compact().unwrap();
        }
        // A call that reaches the step still stops there.
        assert!(w.stop_after_step(5));
        assert_eq!(w.apply(Change::from_batch(put("e", "5"), &stamp())).unwrap_err().word, words::STOPPED, "{name}");
    }
}

// ---------------------------------------------------------------------------------------------
// PF-2: the LMDB engine closes its environment with its store (found by the pilot's LMDB run)
// ---------------------------------------------------------------------------------------------

/// The shape PF-2 had for a caller: a store folder erased and made again in the same process was
/// opened to heed's cached environment of the deleted files, and the erased rows came back.
#[cfg(feature = "lmdb")]
#[test]
fn lmdb_a_store_folder_erased_and_made_again_opens_empty() {
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("vault");
    {
        let (_store, mut w) = LMDB.open(&folder, &fk);
        commit(&mut w, put("a", "erased"));
    }
    std::fs::remove_dir_all(&folder).unwrap();
    let (store, _w) = LMDB.open(&folder, &fk);
    assert_eq!(store.snapshot().seq(), 0, "a new folder is a new store");
    assert!(store.snapshot().get(&key("a")).is_none(), "the erased row does not come back");
    drop((store, _w));
    // A folder made again under another key opens as new, not as a store of the old key.
    std::fs::remove_dir_all(&folder).unwrap();
    let other = Arc::new(FileKey::generate());
    assert!(LMDB.open_with(&folder, &other, BUILD).is_ok());
}

/// The run's failure itself, cut to its cause: one process opens and drops more stores than
/// glibc has thread keys (1,024; LMDB takes one per open environment).
#[cfg(feature = "lmdb")]
#[test]
fn lmdb_a_process_opens_more_than_1024_stores_one_after_another() {
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    for i in 0..1_100 {
        let folder = dir.path().join(format!("s{i}"));
        let opened = LMDB.open_with(&folder, &fk, BUILD);
        assert!(opened.is_ok(), "store {i}: {:?}", opened.err());
        drop(opened);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
