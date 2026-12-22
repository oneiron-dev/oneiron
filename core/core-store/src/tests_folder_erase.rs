//! Need G38, the erase's own doors and the ends that must wait: an erase binds none of the bytes
//! it erases while an ordinary move of bytes stands; a tree whose end is not durable, or whose
//! live manifest cannot be read, is not removed until the disk or the host says it may be.

use crate::tests::*;
use crate::tests_folder::{id, lease, open_cut, put_op, source};
use crate::*;
use core_secret::FileKey;
use std::sync::Arc;
use std::sync::atomic::Ordering;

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
