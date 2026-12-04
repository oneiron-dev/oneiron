//! Need G38, the erase's own doors and the ends that must wait: an erase binds none of the bytes
//! it erases while an ordinary move of bytes stands; a tree whose end is not durable, or whose
//! live manifest cannot be read, is not removed until the disk or the host says it may be.

use crate::tests::*;
use crate::tests_folder::{id, lease, open_cut, put_op, source};
use crate::*;
use core_secret::FileKey;
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// The promise of an ordinary change (the chief's ruling on the same-change move): a delete of a
/// row and a bind of its bytes to another row in ONE change is a move, and it lands, also while a
/// folder was laid from the row.
#[test]
fn g38_an_ordinary_delete_and_a_bind_of_its_bytes_in_one_change_stand() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (store, mut w) = JOURNAL.open(dir.path(), &fk);
    let a = source(&mut w, "src-a", "a.txt", b"bytes that move");
    ops(&mut w, vec![put_op("area"), put_op("other")]).unwrap();
    w.materialize_folder(&id("machine-1"), &lease("area", "machine-1", "try-1"), std::slice::from_ref(&a)).unwrap();
    ops(&mut w, vec![Op::Delete { key: key("src-a") }, Op::UseBlobFor { key: key("other"), hash: a.hash }]).unwrap();
    assert_eq!(store.blob_uses(&a.hash), 1, "the bytes moved to the other row");
    assert!(store.snapshot().get(&key("src-a")).is_none());
}

/// The door of the erase (the same ruling): a change applied as an erase that binds the bytes of
/// a row it erases, to any row, is refused before anything is written.
#[test]
fn g38_an_erase_that_binds_the_bytes_it_erases_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (store, mut w) = JOURNAL.open(dir.path(), &fk);
    let a = source(&mut w, "src-a", "a.txt", b"bytes an erase takes");
    ops(&mut w, vec![put_op("area"), put_op("other")]).unwrap();
    w.materialize_folder(&id("machine-1"), &lease("area", "machine-1", "try-1"), std::slice::from_ref(&a)).unwrap();
    let seq = store.snapshot().seq();
    for bind in [Op::UseBlobFor { key: key("other"), hash: a.hash }, Op::UseBlob { hash: a.hash }] {
        let change = Change { expects: vec![], ops: vec![Op::Delete { key: key("src-a") }, bind] };
        assert_eq!(w.apply_erase(change).unwrap_err().word, folder_words::ERASE_BINDS_ERASED_BYTES);
    }
    assert_eq!(store.snapshot().seq(), seq, "nothing was written");
    assert!(store.snapshot().get(&key("src-a")).is_some());
    w.apply_erase(Change { expects: vec![], ops: vec![Op::Delete { key: key("src-a") }] }).unwrap();
}

/// The wait of an end that is not durable: when the flush of the end's rename fails, the tree is
/// not removed (a power cut could bring its live manifest back over a partial tree), not at the
/// end and not at a tick, until a flush of the folder succeeds.
#[test]
fn g38_a_tree_is_not_removed_before_its_end_is_durable() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (files, _store, mut w) = open_cut(dir.path(), &fk, false);
    let a = source(&mut w, "src-a", "a.txt", b"bytes of a");
    ops(&mut w, vec![put_op("area")]).unwrap();
    let l = lease("area", "machine-1", "try-1");
    w.materialize_folder(&id("machine-1"), &l, &[a]).unwrap();
    let tree = w.folder_place(&l).unwrap();
    w.suspend_folder(&l).unwrap();
    files.flushes_fail.store(true, Ordering::SeqCst);
    assert!(w.revoke_folder(&l).unwrap().cleanup_owed.is_some());
    assert!(w.finish_owed_folders().is_err());
    assert!(tree.join("a.txt").exists(), "no removal before the end is durable");
    files.flushes_fail.store(false, Ordering::SeqCst);
    w.finish_owed_folders().unwrap();
    assert!(!tree.exists());
}

/// The wait of a holder the Store cannot name: a live manifest that cannot be read at the open
/// leaves its tree on disk (its holder may run) and the proof of every erase refused, until the
/// host says, by the place it mounted, that the tree's holder is stopped.
#[test]
fn g38_a_tree_whose_live_manifest_cannot_be_read_waits_for_the_host() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let l = lease("area", "machine-1", "try-1");
    let tree;
    {
        let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
        let a = source(&mut w, "src-a", "a.txt", b"bytes of a");
        ops(&mut w, vec![put_op("area")]).unwrap();
        w.materialize_folder(&id("machine-1"), &l, &[a]).unwrap();
        tree = w.folder_place(&l).unwrap();
    }
    std::fs::write(dir.path().join("folders").join(format!("{}.lease", l.id().to_hex())), b"not a manifest").unwrap();
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    assert!(tree.join("a.txt").exists(), "the open removed a tree whose holder may run");
    assert_eq!(w.finish_owed_folders().unwrap_err().word, folder_words::ERASE_OWED);
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap_err().word, folder_words::ERASE_OWED);
    assert!(tree.exists());
    assert_eq!(w.suspend_folder(&l).unwrap_err().word, folder_words::NO_FOLDER, "no lease is served from an unread manifest");
    assert_eq!(w.unread_folder_places(), vec![tree.clone()]);
    assert_eq!(w.unread_folder_stopped(&tree.join("a.txt")).unwrap_err().word, folder_words::NO_FOLDER);
    w.unread_folder_stopped(&tree).unwrap();
    w.finish_owed_folders().unwrap();
    assert!(!tree.exists());
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap(), vec![]);
}

/// The promise of a row put back: a lease laid AFTER an erase, from a row of the erased key put
/// back with new bytes, saves its holder's edit of that row's file, while the lease the erase
/// revoked stays revoked and saves none of the erased row's files.
#[test]
fn g38_a_lease_laid_from_a_row_put_back_after_an_erase_saves_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    let old = source(&mut w, "src-a", "a.txt", b"bytes before the erase");
    ops(&mut w, vec![put_op("area-1"), put_op("area-2")]).unwrap();
    let revoked = lease("area-1", "machine-1", "try-1");
    w.materialize_folder(&id("machine-1"), &revoked, &[old]).unwrap();
    ops(&mut w, vec![Op::Delete { key: key("src-a") }]).unwrap();
    let new = source(&mut w, "src-a", "a.txt", b"bytes of the row put back");
    let later = lease("area-2", "machine-1", "try-1");
    w.materialize_folder(&id("machine-1"), &later, &[new]).unwrap();
    std::fs::write(w.folder_place(&later).unwrap().join("a.txt"), b"the holder's edit").unwrap();
    std::fs::write(dir.path().join("folders").join(revoked.id().to_hex()).join("a.txt"), b"an edit of the erased bytes").unwrap();
    for l in [&revoked, &later] {
        w.suspend_folder(l).unwrap();
    }
    let saved: Vec<(String, RowKey)> = w.collect_folder(&later).unwrap().staged.into_iter().map(|e| (e.relative_path, e.row)).collect();
    assert_eq!(saved, vec![("a.txt".to_string(), key("src-a"))]);
    assert_eq!(w.collect_folder(&revoked).unwrap(), FolderDelta::default(), "the erased row's file goes with it");
    assert_eq!(w.folder_place(&revoked).unwrap_err().word, folder_words::REVOKED_BY_ERASE);
}

/// The debt fails closed: while a stat of the erased bytes' file fails, the Store cannot tell
/// that the file is gone, so the erase's debt stays and its proof is refused; once the stat
/// answers, a tick pays it.
#[test]
fn g38_an_erase_debt_stays_while_a_stat_of_its_bytes_fails() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (files, _store, mut w) = open_cut(dir.path(), &fk, false);
    let a = source(&mut w, "src-a", "a.txt", b"bytes an erase takes");
    ops(&mut w, vec![put_op("area")]).unwrap();
    let l = lease("area", "machine-1", "try-1");
    w.materialize_folder(&id("machine-1"), &l, &[a]).unwrap();
    ops(&mut w, vec![Op::Delete { key: key("src-a") }]).unwrap();
    w.suspend_folder(&l).unwrap();
    files.blob_stats_fail.store(true, Ordering::SeqCst);
    w.revoke_folder(&l).unwrap();
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap_err().word, folder_words::ERASE_OWED, "a stat that fails reads as a file still there");
    assert!(dir.path().join("folders/erase-debt").exists());
    files.blob_stats_fail.store(false, Ordering::SeqCst);
    w.finish_owed_folders().unwrap();
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap(), vec![]);
}
