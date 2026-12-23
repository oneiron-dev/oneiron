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

// A reader of the old kind or place must be told the row left there, or it keeps serving the row.
#[test]
fn a_put_that_changes_kind_or_place_tells_readers_of_the_old_kind_or_place_the_row_left() {
    let (store, mut w) = Store::open_in_memory();
    commit(&mut w, put("a", "known"));
    let c = commit(&mut w, Batch::new().put(foreign("a")));
    assert_eq!(entries(&store.feed_since(c.seq - 1)), [("a".into(), K, true), ("a".into(), UNKNOWN, false)], "a put under another kind tells a reader of the old kind the row left, then puts it under the new");
    commit(&mut w, put("b", "1"));
    let c = commit(&mut w, Batch::new().put(Draft::new(key("b"), K, other_place(), vec![3])));
    let items = store.feed_items_since(c.seq - 1);
    assert_eq!(items.iter().map(|i| (i.entry.deleted, i.place.clone())).collect::<Vec<_>>(), [(true, place()), (false, other_place())], "a put in another place tells a reader of the old place the row left, then puts it in the new");
}
