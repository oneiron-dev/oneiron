//! Need G38, the erase's side of a materialized folder: the proof over the folders a build that
//! laid them left on the disk. Nothing in this crate lays one, so each test writes the tree and
//! its manifest as that build did.

use crate::folder::FolderEntry;
use crate::tests::*;
use crate::*;
use core_base::fingerprint::Id;
use core_secret::FileKey;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn lease(row: &str) -> FolderLease {
    FolderLease {
        row: key(row),
        machine: Id::of(P, &[b"machine-1"]),
        attempt: Id::of(P, &[b"try-1"]),
    }
}

fn put_op(k: &str) -> Op {
    let d = draft(k, k);
    Op::Put {
        key: d.key.clone(),
        row: Row::new(d.kind, d.place, stamp(), d.body),
    }
}

/// Puts the row `k` with a blob of `bytes` it uses, and gives the folder entry laid from it at `path`.
fn source(w: &mut WriteHandle, k: &str, path: &str, bytes: &[u8]) -> FolderEntry {
    let hash = w.stage_blob(bytes).unwrap();
    ops(w, vec![put_op(k), Op::UseBlobFor { key: key(k), hash }]).unwrap();
    FolderEntry {
        relative_path: path.to_string(),
        row: key(k),
        hash,
    }
}

/// The manifest of a folder, by the names it has on the disk.
#[derive(serde::Serialize)]
struct Manifest {
    lease: FolderLease,
    entries: Vec<FolderEntry>,
}

fn manifest(dir: &Path, lease: &FolderLease, state: &str) -> PathBuf {
    dir.join("folders")
        .join(format!("{}.{state}", lease.id().to_hex()))
}

/// Writes the folder of `lease` with the files of `laid` beside the closed store in `dir`: live
/// (`state` is `lease`) or with its removal owed (`owed`). Gives the place of its tree.
fn left_on_disk(
    dir: &Path,
    lease: &FolderLease,
    state: &str,
    laid: &[(&FolderEntry, &[u8])],
) -> PathBuf {
    let tree = dir.join("folders").join(lease.id().to_hex());
    std::fs::create_dir_all(&tree).unwrap();
    for (entry, bytes) in laid {
        std::fs::write(tree.join(&entry.relative_path), bytes).unwrap();
    }
    let entries = laid.iter().map(|(entry, _)| (*entry).clone()).collect();
    let stored = core_rows::form::encode(&Manifest {
        lease: lease.clone(),
        entries,
    })
    .unwrap();
    std::fs::write(manifest(dir, lease, state), stored).unwrap();
    tree
}

fn named(w: &WriteHandle, row: &str) -> Vec<FolderLease> {
    let mut leases = w.folder_copies_of(&key(row)).unwrap();
    leases.sort_by_key(|l| l.row.key.clone());
    leases
}

/// The promise of the erase: a delete of a source row revokes every lease laid from it, whole. The
/// proof names those leases and every other lease live at the erase, also after a reopen, and a
/// live folder is not touched; a delete of a folder's own row revokes that folder the same way. A
/// folder whose removal is owed goes whole at the open, also where its holder took the rights
/// away; the proof is empty once the last such folder is gone.
#[test]
fn g38_after_an_erase_no_byte_of_the_erased_row_stays_in_any_folder() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let erased: &[u8] = b"erased-bytes-0001";
    let folders = dir.path().join("folders");
    let [one, two, ended] = ["area-1", "area-2", "area-3"].map(lease);
    let (a, b);
    {
        let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
        a = source(&mut w, "src-a", "a.txt", erased);
        b = source(&mut w, "src-b", "b.txt", b"bytes of b");
        ops(&mut w, vec![put_op("area-1"), put_op("area-2")]).unwrap();
    }
    left_on_disk(
        dir.path(),
        &one,
        "lease",
        &[(&a, erased), (&b, b"bytes of b")],
    );
    left_on_disk(dir.path(), &two, "lease", &[(&b, b"bytes of b")]);
    let gone = left_on_disk(dir.path(), &ended, "owed", &[(&a, erased)]);
    std::fs::create_dir(gone.join("shut")).unwrap();
    std::fs::write(gone.join("shut/note.txt"), b"unsaved").unwrap();
    std::fs::set_permissions(gone.join("shut"), PermissionsExt::from_mode(0o500)).unwrap();
    {
        let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
        assert!(
            !gone.exists(),
            "the open left a folder whose removal was owed"
        );
        assert_eq!(named(&w, "src-a"), vec![one.clone()]);
        ops(&mut w, vec![Op::Delete { key: key("src-a") }]).unwrap();
        assert_eq!(
            named(&w, "src-a"),
            vec![one.clone(), two.clone()],
            "a lease live at the erase may hold a copy"
        );
        assert_eq!(
            ops(
                &mut w,
                vec![Op::UseBlobFor {
                    key: key("area-1"),
                    hash: a.hash
                }]
            )
            .unwrap_err()
            .word,
            words::BLOB_MISSING,
            "no commit binds them"
        );
    }
    {
        let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
        assert_eq!(
            named(&w, "src-a"),
            vec![one.clone(), two.clone()],
            "a reopen forgets no part of the erase"
        );
        assert!(
            any_file_holds(&folders, erased),
            "a folder whose holder may run was touched"
        );
        ops(&mut w, vec![Op::Delete { key: key("area-2") }]).unwrap();
        assert_eq!(named(&w, "area-2"), vec![two.clone()]);
    }
    // An end of a lease is this one rename of its manifest.
    for l in [&one, &two] {
        std::fs::rename(
            manifest(dir.path(), l, "lease"),
            manifest(dir.path(), l, "owed"),
        )
        .unwrap();
    }
    let (_store, w) = JOURNAL.open(dir.path(), &fk);
    assert_eq!((named(&w, "src-a"), named(&w, "area-2")), (vec![], vec![]));
    assert_eq!(
        std::fs::read_dir(&folders).unwrap().count(),
        0,
        "no tree, no manifest, no debt is left"
    );
}

/// The door of the hold at an erase: the erase takes nothing from an act that staged the same
/// bytes itself; the act's hold keeps their file until the act gives it back, and then they go.
#[test]
fn g38_an_erase_never_takes_back_an_acts_hold() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let a = source(
        &mut JOURNAL.open(dir.path(), &fk).1,
        "src-a",
        "a.txt",
        b"bytes of a",
    );
    left_on_disk(dir.path(), &lease("area"), "lease", &[(&a, b"bytes of a")]);
    let file = dir.path().join("blobs").join(a.hash.to_hex());
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    assert_eq!(w.stage_blob(b"bytes of a").unwrap(), a.hash);
    ops(&mut w, vec![Op::Delete { key: key("src-a") }]).unwrap();
    assert!(file.exists(), "the erase took the act's own hold");
    w.unstage_blob(&a.hash).unwrap();
    assert!(!file.exists(), "the bytes outlive the act's hold");
}

/// The wait of a holder the Store cannot name: a live manifest that cannot be read at the open
/// leaves its tree on the disk (its holder may run) and the proof of every erase refused.
#[test]
fn g38_a_tree_whose_live_manifest_cannot_be_read_stays_and_refuses_every_proof() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let a = source(
        &mut JOURNAL.open(dir.path(), &fk).1,
        "src-a",
        "a.txt",
        b"bytes of a",
    );
    let tree = left_on_disk(dir.path(), &lease("area"), "lease", &[(&a, b"bytes of a")]);
    std::fs::write(
        manifest(dir.path(), &lease("area"), "lease"),
        b"not a manifest",
    )
    .unwrap();
    let (_store, w) = JOURNAL.open(dir.path(), &fk);
    assert!(
        tree.join("a.txt").exists(),
        "the open removed a tree whose holder may run"
    );
    assert_eq!(
        w.folder_copies_of(&key("src-a")).unwrap_err().word,
        folder_words::ERASE_OWED
    );
}
