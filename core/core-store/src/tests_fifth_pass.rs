//! Tests of the fifth pass (the second run of the core wave): the judged door as one call, the
//! fail-stop of a write of large bytes, and the scrub's count of LMDB's free pages.

use crate::tests::*;
use crate::tests_fourth_pass::RefusingFiles;
use crate::*;
use core_base::register::Refusal;
use core_secret::FileKey;
use std::sync::Arc;

/// The judged door is one call (ST-2's crash points): a step armed for a judged call whose
/// judgement refuses is disarmed with that call and does not cut the call after it; and a
/// stopped store runs no judgement.
#[test]
fn a_judgement_that_refuses_ends_its_call_and_a_stopped_store_judges_nothing() {
    for d in disks() {
        let dir = tempfile::tempdir().unwrap();
        let fk = Arc::new(FileKey::generate());
        let (store, mut w) = d.open(dir.path(), &fk);
        assert!(w.stop_after_step(1));
        let refused = w.apply_judged(|_| Err(Refusal::new(words::STALE, "the judgement refuses"))).unwrap_err();
        assert_eq!(refused.word, words::STALE, "{}", d.name);
        commit(&mut w, put("a", "1"));
        assert!(w.stop_after_step(1));
        assert_eq!(w.apply_judged_proved(|_| Err(Refusal::new(words::STALE, "refused again"))).unwrap_err().word, words::STALE);
        commit(&mut w, put("b", "1"));
        assert_eq!(store.snapshot().seq(), 2, "{}: neither commit was cut by a step armed for a refused call", d.name);

        // Stopped by a step of its own, the store refuses the next judged call before it judges.
        assert!(w.stop_after_step(2));
        assert_eq!(w.apply_judged(|_| Ok(Change::from_batch(put("c", "1"), &stamp()))).unwrap_err().word, words::STOPPED);
        let mut judged = false;
        let after = w.apply_judged(|_| {
            judged = true;
            Ok(Change::from_batch(put("d", "1"), &stamp()))
        });
        assert_eq!(after.unwrap_err().word, words::STOPPED, "{}", d.name);
        assert!(!judged, "{}: a stopped store runs no judgement", d.name);
    }
}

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

/// Old-fix property ST15: the bytes of a blob are checked against its hash before they are given.
/// A file changed on the disk, or the sealed file of another blob put under its name, reads as
/// `store.damaged` and gives no bytes.
#[test]
fn a_blob_changed_on_the_disk_reads_as_damaged_and_gives_no_bytes() {
    for d in disks() {
        let dir = tempfile::tempdir().unwrap();
        let fk = Arc::new(FileKey::generate());
        let (store, mut w) = d.open(dir.path(), &fk);
        let (one, other) = (w.stage_blob(b"the bytes of one blob").unwrap(), w.stage_blob(b"the bytes of another").unwrap());
        ops(&mut w, vec![Op::UseBlob { hash: one }, Op::UseBlob { hash: other }]).unwrap();
        assert_eq!(store.blob(&one).unwrap().as_deref(), Some(&b"the bytes of one blob"[..]), "{}", d.name);
        let file = |h: &BlobHash| dir.path().join("blobs").join(h.to_hex());
        // The sealed file of another blob under this blob's name.
        std::fs::copy(file(&other), file(&one)).unwrap();
        assert_eq!(store.blob(&one).unwrap_err().word, words::DAMAGED, "{}", d.name);
        // One byte of the file changed.
        let mut bytes = std::fs::read(file(&other)).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        std::fs::write(file(&other), bytes).unwrap();
        assert_eq!(store.blob(&other).unwrap_err().word, words::DAMAGED, "{}", d.name);
    }
}
