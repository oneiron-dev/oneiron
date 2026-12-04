//! Need G38, the materialized folder: its doors (a path that escapes, a lease of another row,
//! machine or try) and its promises (a save moves no pointer, a cleanup a crash cut finishes at
//! the next open, an erase leaves no byte of the row in any folder).

use crate::tests::*;
use crate::*;
use core_base::fingerprint::Id;
use core_secret::FileKey;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) fn id(text: &str) -> Id {
    Id::of(P, &[text.as_bytes()])
}

pub(super) fn lease(row: &str, machine: &str, attempt: &str) -> FolderLease {
    FolderLease { row: key(row), machine: id(machine), attempt: id(attempt) }
}

pub(super) fn put_op(k: &str) -> Op {
    let d = draft(k, k);
    Op::Put { key: d.key.clone(), row: Row::new(d.kind, d.place, stamp(), d.body) }
}

/// Puts the row `k` with a blob of `bytes` it uses, and gives the folder entry laid from it at `path`.
pub(super) fn source(w: &mut WriteHandle, k: &str, path: &str, bytes: &[u8]) -> FolderEntry {
    let hash = w.stage_blob(bytes).unwrap();
    ops(w, vec![put_op(k), Op::UseBlobFor { key: key(k), hash }]).unwrap();
    FolderEntry { relative_path: path.to_string(), row: key(k), hash }
}

/// The store's files, with the removals under `folders/` cut while `cut` is set (a crash there).
pub(super) struct CutFiles {
    inner: FolderFiles,
    pub(super) cut: AtomicBool,
}

impl CutFiles {
    fn refuse(&self, name: &str) -> io::Result<()> {
        if self.cut.load(Ordering::SeqCst) && name.starts_with("folders/") { Err(io::Error::other("a crash point")) } else { Ok(()) }
    }
}

impl StoreFiles for CutFiles {
    fn read(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        self.inner.read(name)
    }
    fn exists(&self, name: &str) -> io::Result<bool> {
        self.inner.exists(name)
    }
    fn list(&self, under: &str) -> io::Result<Vec<String>> {
        self.inner.list(under)
    }
    fn make_folder(&self, under: &str) -> io::Result<()> {
        self.inner.make_folder(under)
    }
    fn write_new(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        if name.ends_with("/second.txt") {
            self.refuse(name)?;
        }
        self.inner.write_new(name, bytes)
    }
    fn append(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.inner.append(name, bytes)
    }
    fn flush(&self, name: &str) -> io::Result<()> {
        self.inner.flush(name)
    }
    fn cut(&self, name: &str, len: u64) -> io::Result<()> {
        self.inner.cut(name, len)
    }
    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        self.inner.rename(from, to)
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        self.refuse(name)?;
        self.inner.remove(name)
    }
    fn flush_folder(&self, under: &str) -> io::Result<()> {
        self.inner.flush_folder(under)
    }
    fn list_folders(&self, under: &str) -> io::Result<Vec<String>> {
        self.inner.list_folders(under)
    }
    fn remove_tree(&self, under: &str) -> io::Result<()> {
        self.refuse(under)?;
        self.inner.remove_tree(under)
    }
    fn read_beneath(&self, under: &str, name: &Path) -> io::Result<Option<Vec<u8>>> {
        self.inner.read_beneath(under, name)
    }
    fn hash_beneath(&self, under: &str, name: &Path) -> io::Result<Option<BlobHash>> {
        self.inner.hash_beneath(under, name)
    }
    fn walk_beneath(&self, under: &str) -> io::Result<Vec<PathBuf>> {
        self.inner.walk_beneath(under)
    }
    fn remove_beneath_if(&self, under: &str, name: &Path, erased: &dyn Fn(Option<&BlobHash>) -> bool) -> io::Result<bool> {
        self.refuse(under)?;
        self.inner.remove_beneath_if(under, name, erased)
    }
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, core_base::register::Refusal> {
        self.inner.lock_writer()
    }
    fn folder(&self) -> Option<&Path> {
        self.inner.folder()
    }
}

pub(super) fn open_cut(dir: &Path, fk: &Arc<FileKey>, cut: bool) -> (Arc<CutFiles>, Store, WriteHandle) {
    let files = Arc::new(CutFiles { inner: FolderFiles::new(dir), cut: AtomicBool::new(cut) });
    let (store, w) = Store::open_on(files.clone(), fk.clone(), BUILD).unwrap();
    (files, store, w)
}

/// What the folder of `lease` holds on disk, by path.
fn on_disk(w: &WriteHandle, lease: &FolderLease) -> Vec<(String, Vec<u8>)> {
    let root = w.folder_place(lease).unwrap();
    let mut out = Vec::new();
    let mut todo = vec![root.clone()];
    while let Some(at) = todo.pop() {
        for e in std::fs::read_dir(&at).unwrap() {
            let path = e.unwrap().path();
            if path.is_dir() {
                todo.push(path);
            } else {
                let rel = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
                out.push((rel, std::fs::read(&path).unwrap()));
            }
        }
    }
    out.sort();
    out
}

/// The door of the path: a path that escapes the folder (or names no file in it, or clashes) is
/// refused before a byte is laid; and a link the holder plants to a file outside the folder is
/// never read by a save, so no outside byte becomes a staged digest.
#[test]
fn g38_a_path_that_escapes_the_folder_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    let a = source(&mut w, "src-a", "a.txt", b"bytes of a");
    ops(&mut w, vec![put_op("area")]).unwrap();
    let l = lease("area", "machine-1", "try-1");
    for bad in ["../a.txt", "/a.txt", "x/../../a.txt", "", "x//a.txt", "./a.txt", "x\\a.txt", "x/.."] {
        let entry = FolderEntry { relative_path: bad.to_string(), ..a.clone() };
        let refused = w.materialize_folder(&id("machine-1"), &l, &[entry]).unwrap_err();
        assert_eq!(refused.word, folder_words::PATH_ESCAPES, "{bad:?}");
    }
    let clash = [a.clone(), FolderEntry { relative_path: "a.txt/b".into(), ..a.clone() }];
    assert_eq!(w.materialize_folder(&id("machine-1"), &l, &clash).unwrap_err().word, folder_words::PATHS_CLASH);
    assert!(w.folder_leases().is_empty());
    assert!(!dir.path().join("folders").exists() || std::fs::read_dir(dir.path().join("folders")).unwrap().next().is_none());

    // A link to a file outside: the save reads nothing through it.
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("secret"), b"outside-bytes-0001").unwrap();
    w.materialize_folder(&id("machine-1"), &l, std::slice::from_ref(&a)).unwrap();
    let root = w.folder_place(&l).unwrap();
    std::fs::create_dir(root.join("sub")).unwrap();
    std::os::unix::fs::symlink(outside.path().join("secret"), root.join("link")).unwrap();
    std::os::unix::fs::symlink(outside.path(), root.join("sub/linked-folder")).unwrap();
    let delta = w.collect_folder(&l).unwrap();
    assert_eq!(delta, FolderDelta::default(), "a link is neither a change nor a file of the folder");
    let outside_hash = BlobHash::of(b"outside-bytes-0001");
    assert!(w.folder_copies_of(&key("src-a")).unwrap().len() == 1);
    assert!(!dir.path().join("blobs").join(outside_hash.to_hex()).exists(), "no outside byte was staged");
}

/// The door of the lease: a folder is laid only for this machine, served only to the exact lease
/// it was laid for (another try of the same row is "held by another"), and a source whose row
/// does not use the bytes is not admitted.
#[test]
fn g38_a_lease_of_another_row_or_machine_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    let a = source(&mut w, "src-a", "a.txt", b"bytes of a");
    let b = source(&mut w, "src-b", "b.txt", b"bytes of b");
    let l = lease("area", "machine-1", "try-1");

    let elsewhere = lease("area", "machine-2", "try-1");
    assert_eq!(w.materialize_folder(&id("machine-1"), &elsewhere, std::slice::from_ref(&a)).unwrap_err().word, folder_words::NOT_YOUR_LEASE);
    assert_eq!(w.materialize_folder(&id("machine-1"), &l, std::slice::from_ref(&a)).unwrap_err().word, folder_words::NOT_ADMITTED, "the lease's row must stand");
    ops(&mut w, vec![put_op("area")]).unwrap();
    let not_its_bytes = FolderEntry { hash: b.hash, ..a.clone() };
    assert_eq!(w.materialize_folder(&id("machine-1"), &l, &[not_its_bytes]).unwrap_err().word, folder_words::NOT_ADMITTED);
    assert!(w.folder_leases().is_empty());

    w.materialize_folder(&id("machine-1"), &l, &[a.clone(), b.clone()]).unwrap();
    assert_eq!(on_disk(&w, &l), vec![("a.txt".into(), b"bytes of a".to_vec()), ("b.txt".into(), b"bytes of b".to_vec())]);
    assert_eq!(w.materialize_folder(&id("machine-1"), &l, std::slice::from_ref(&a)).unwrap_err().word, folder_words::ALREADY_LAID);

    let other_try = lease("area", "machine-1", "try-2");
    let other_machine = lease("area", "machine-2", "try-1");
    let other_row = lease("another-area", "machine-1", "try-1");
    for wrong in [&other_try, &other_machine] {
        assert_eq!(w.collect_folder(wrong).unwrap_err().word, folder_words::NOT_YOUR_LEASE);
        assert_eq!(w.revoke_folder(wrong, FolderEnd::Drop).unwrap_err().word, folder_words::NOT_YOUR_LEASE);
        assert_eq!(w.folder_place(wrong).unwrap_err().word, folder_words::NOT_YOUR_LEASE);
    }
    assert_eq!(w.materialize_folder(&id("machine-1"), &other_try, std::slice::from_ref(&a)).unwrap_err().word, folder_words::NOT_YOUR_LEASE);
    assert_eq!(w.collect_folder(&other_row).unwrap_err().word, folder_words::NO_FOLDER);
    assert_eq!(on_disk(&w, &l).len(), 2, "no refused call touched the folder");
}

/// The promise of a save: the holder's changes come back as staged digests, the Store's own
/// bytes are a copy the folder never changes, no commit lands, and an end of the lease either
/// salvages the changes or names each one it dropped, and reports only once the bytes are gone.
#[test]
fn g38_a_folder_save_stages_digests_and_moves_no_pointer() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (store, mut w) = JOURNAL.open(dir.path(), &fk);
    let a = source(&mut w, "src-a", "a.txt", b"bytes of a");
    let b = source(&mut w, "src-b", "deep/b.txt", b"bytes of b");
    ops(&mut w, vec![put_op("area")]).unwrap();
    let l = lease("area", "machine-1", "try-1");
    w.materialize_folder(&id("machine-1"), &l, &[a.clone(), b.clone()]).unwrap();
    let root = w.folder_place(&l).unwrap();
    let seq = store.snapshot().seq();

    std::fs::write(root.join("a.txt"), b"bytes of a, changed").unwrap();
    std::fs::write(root.join("deep/c.txt"), b"a new file").unwrap();
    std::fs::remove_file(root.join("deep/b.txt")).unwrap();
    let delta = w.collect_folder(&l).unwrap();
    let changed = BlobHash::of(b"bytes of a, changed");
    let added = BlobHash::of(b"a new file");
    assert_eq!(
        delta.staged,
        vec![
            FolderEntry { relative_path: "a.txt".into(), row: key("src-a"), hash: changed },
            FolderEntry { relative_path: "deep/c.txt".into(), row: key("area"), hash: added },
        ]
    );
    assert_eq!(delta.removed, vec![b.clone()]);
    assert_eq!(store.snapshot().seq(), seq, "a save commits nothing");
    assert_eq!(store.blob(&a.hash).unwrap().unwrap(), b"bytes of a", "the folder held a copy");
    assert!(dir.path().join("blobs").join(changed.to_hex()).exists() && store.blob_uses(&changed) == 0, "the change is staged, used by no row");

    let ended = w.revoke_folder(&l, FolderEnd::Salvage).unwrap();
    assert_eq!(ended.salvaged, delta);
    assert!(!root.exists(), "the report comes once the bytes are gone");
    assert_eq!(w.collect_folder(&l).unwrap_err().word, folder_words::NO_FOLDER);

    let l2 = lease("area", "machine-1", "try-2");
    w.materialize_folder(&id("machine-1"), &l2, std::slice::from_ref(&a)).unwrap();
    let root = w.folder_place(&l2).unwrap();
    std::fs::create_dir(root.join("shut")).unwrap();
    std::fs::write(root.join("shut/note.txt"), b"unsaved").unwrap();
    // The holder takes the rights away from a folder of its own: the end still removes it.
    std::fs::set_permissions(root.join("shut"), std::os::unix::fs::PermissionsExt::from_mode(0o500)).unwrap();
    let ended = w.revoke_folder(&l2, FolderEnd::Drop).unwrap();
    assert_eq!(ended.lost, vec!["shut/note.txt".to_string()], "a dropped change is named");
    assert!(!root.exists());
}

/// The promise of the owed cleanup: a revoke ends the lease at once, and when the removal of its
/// bytes is cut (a crash), the next open finishes it; a lay cut half way leaves nothing either.
#[test]
fn g38_a_crash_mid_cleanup_finishes_at_the_next_open() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let l = lease("area", "machine-1", "try-1");
    let root;
    {
        let (files, _store, mut w) = open_cut(dir.path(), &fk, false);
        let a = source(&mut w, "src-a", "a.txt", b"bytes of a");
        ops(&mut w, vec![put_op("area")]).unwrap();
        w.materialize_folder(&id("machine-1"), &l, &[a]).unwrap();
        root = w.folder_place(&l).unwrap();
        files.cut.store(true, Ordering::SeqCst);
        assert!(w.revoke_folder(&l, FolderEnd::Drop).unwrap().cleanup_owed.is_some(), "the lease ended, its cleanup owed");
        assert_eq!(w.collect_folder(&l).unwrap_err().word, folder_words::NO_FOLDER, "access ended at once");
        assert!(root.join("a.txt").exists(), "the crash left the bytes");
    }
    let (store, w) = JOURNAL.open(dir.path(), &fk);
    assert!(!root.exists());
    assert!(w.folder_leases().is_empty());
    assert_eq!(std::fs::read_dir(dir.path().join("folders")).unwrap().count(), 0, "no manifest, no mark is left");
    drop((store, w));

    // A lay cut half way: the mark of the owed cleanup was written first.
    let laid_at = dir.path().join("folders").join(l.id().to_hex());
    {
        let (files, _store, mut w) = open_cut(dir.path(), &fk, false);
        let b = source(&mut w, "src-b", "first.txt", b"bytes of b");
        let second = FolderEntry { relative_path: "second.txt".into(), ..b.clone() };
        files.cut.store(true, Ordering::SeqCst);
        assert!(w.materialize_folder(&id("machine-1"), &l, &[b, second]).is_err());
        assert!(w.folder_leases().is_empty());
        assert!(laid_at.join("first.txt").exists(), "the crash left the first file");
    }
    let (_store, w) = JOURNAL.open(dir.path(), &fk);
    assert!(w.folder_leases().is_empty());
    assert!(!laid_at.exists());
    assert_eq!(std::fs::read_dir(dir.path().join("folders")).unwrap().count(), 0);
}

/// The promise of the erase: a delete of a source row removes its bytes from every folder they
/// were laid into, with every copy the holder made of them, and a delete of the folder's own row
/// ends the lease with its bytes; a crash that cut the removal is finished at the next open.
#[test]
fn g38_after_an_erase_no_byte_of_the_erased_row_stays_in_any_folder() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let erased: &[u8] = b"erased-bytes-0001";
    let one = lease("area-1", "machine-1", "try-1");
    let two = lease("area-2", "machine-1", "try-1");
    {
        let (files, _store, mut w) = open_cut(dir.path(), &fk, false);
        let a = source(&mut w, "src-a", "a.txt", erased);
        let b = source(&mut w, "src-b", "b.txt", b"bytes of b");
        ops(&mut w, vec![put_op("area-1"), put_op("area-2")]).unwrap();
        w.materialize_folder(&id("machine-1"), &one, &[a.clone(), b.clone()]).unwrap();
        w.materialize_folder(&id("machine-1"), &two, &[FolderEntry { relative_path: "x/a.txt".into(), ..a.clone() }]).unwrap();
        std::fs::copy(w.folder_place(&one).unwrap().join("a.txt"), w.folder_place(&one).unwrap().join("copy.txt")).unwrap();
        assert_eq!(w.folder_copies_of(&key("src-a")).unwrap().len(), 3);

        // The erase of the source: its commit stands; the removal is cut, and what is left is shown.
        files.cut.store(true, Ordering::SeqCst);
        ops(&mut w, vec![Op::Delete { key: key("src-a") }]).unwrap();
        assert!(any_file_holds(&dir.path().join("folders"), erased), "the cut left the bytes");
        assert_eq!(w.folder_copies_of(&key("src-a")).unwrap().len(), 3, "the erase is not done while a copy stands");
    }
    {
        // An open whose removals are still cut opens all the same: a holder never keeps the vault shut.
        let (files, _store, mut w) = open_cut(dir.path(), &fk, true);
        assert_eq!(w.folder_copies_of(&key("src-a")).unwrap().len(), 3);
        files.cut.store(false, Ordering::SeqCst);
        w.finish_owed_folders().unwrap();
        assert!(w.folder_copies_of(&key("src-a")).unwrap().is_empty(), "a tick finishes it");
    }
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    assert!(!any_file_holds(&dir.path().join("folders"), erased), "no byte of the erased row in any folder");
    assert!(w.folder_copies_of(&key("src-a")).unwrap().is_empty());
    assert_eq!(on_disk(&w, &one), vec![("b.txt".into(), b"bytes of b".to_vec())], "the other source stays");
    let mut manifests: Vec<(Vec<u8>, Vec<String>)> =
        w.folder_leases().into_iter().map(|(l, e)| (l.row.key, e.into_iter().map(|e| e.relative_path).collect())).collect();
    manifests.sort();
    assert_eq!(manifests, vec![(b"area-1".to_vec(), vec!["b.txt".to_string()]), (b"area-2".to_vec(), vec![])], "each manifest drops the erased entry, and only it");

    // The erase of the folder's own row ends its lease with its bytes, and names what it dropped.
    let place = w.folder_place(&two).unwrap();
    std::fs::write(place.join("unsaved.txt"), b"unsaved").unwrap();
    assert!(w.take_folders_ended().is_empty());
    ops(&mut w, vec![Op::Delete { key: key("area-2") }]).unwrap();
    assert!(!place.exists());
    let ended = w.take_folders_ended();
    assert_eq!(ended.len(), 1);
    assert_eq!((&ended[0].0, &ended[0].1.lost), (&two, &vec!["unsaved.txt".to_string()]));
    assert_eq!(w.collect_folder(&two).unwrap_err().word, folder_words::NO_FOLDER);
    assert_eq!(w.folder_leases().len(), 1);
}
