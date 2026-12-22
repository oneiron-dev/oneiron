//! Tests of the fifth pass (the second run of the core wave): the judged door as one call, the
//! fail-stop of a write of large bytes, and the scrub's count of LMDB's free pages.

use crate::tests::*;
use crate::tests_fourth_pass::RefusingFiles;
use crate::*;
use core_base::register::Refusal;
use core_secret::FileKey;
use std::sync::Arc;

/// A write of large bytes that the files refuse at each of its writes (the file written, as on a full disk; its
/// rename; the flush of the folder) refuses with its own word and leaves no file of them; the store stays open, the
/// same bytes are staged again and a commit binds them, and the next open goes on from every commit before it. The
/// store still stops when the removal of the failed files is refused too (the next open sweeps them).
/// Old-fix property ST14 of brief 06 (the table in `NOTES.md`); the found medium of fo/c-gate-20 (need G3).
#[test]
fn st_2_a_write_of_large_bytes_that_fails_leaves_no_file_and_the_store_open() {
    let fk = Arc::new(FileKey::generate());
    for n in 1..=3 {
        let dir = tempfile::tempdir().unwrap();
        let files = Arc::new(RefusingFiles::new(dir.path()));
        let (store, mut w) = Store::open_on(files.clone(), fk.clone(), BUILD).unwrap();
        commit(&mut w, put("a", "1"));
        files.refuse_in(n);
        assert_eq!(w.stage_blob(b"large bytes").unwrap_err().word, crate::files::STAGING_NOT_WRITTEN, "write {n}");
        assert_eq!(std::fs::read_dir(dir.path().join("blobs")).unwrap().count(), 0, "no file of them, write {n}");
        let hash = w.stage_blob(b"large bytes").expect("the store goes on");
        w.apply(Change::from_batch(put("b", "1").use_blob(key("b"), hash), &stamp())).expect("a commit binds them");
        drop((store, w));
        let (store, _w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
        assert_eq!((value(&store.snapshot(), "a").as_deref(), value(&store.snapshot(), "b").as_deref()), (Some("1"), Some("1")));
        assert_eq!(store.blob_uses(&hash), 1, "write {n}");
    }
}

/// Card T11, store-23: LMDB's two meta pages are no free pages. A file just copied without its
/// free pages lists no such carrier, and a second scrub makes no second copy.
#[cfg(feature = "lmdb")]
#[test]
fn a_scrub_of_an_lmdb_file_with_no_free_page_copies_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (store, mut w) = LMDB.open(dir.path(), &fk);
    for i in 0..40 {
        commit(&mut w, put("a", &format!("{i}")));
    }
    let first = w.scrub().unwrap();
    assert!(first.free_pages_copied_away, "forty records dropped by the compaction leave free pages");
    assert!(!store.old_carriers().unwrap().iter().any(|c| matches!(c, Carrier::FreePages { .. })));
    let second = w.scrub().unwrap();
    assert!(!second.free_pages_copied_away, "nothing to copy away: {second:?}");
    assert!(second.compacted.is_none());
}
