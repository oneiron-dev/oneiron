//! Need G38, the materialized folder. Its doors: a path that escapes, a lease of another row,
//! machine or try, a folder whose holder may run (never read), two spellings of one name. Its
//! promises: a save moves no pointer and keeps its hold until its lease ends; a lay that answered
//! is on the disk; an end is one rename; an erase leaves no byte of the row in any folder.

use crate::tests::*;
use crate::*;
use core_base::fingerprint::Id;
use core_secret::FileKey;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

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

/// The store's files as a proof arms them: removals under `folders/` cut (a crash there), flushes
/// of `folders/` or renames in it failing, removals of large bytes failing, names folded to one case (the stand-in of a volume
/// blind to case), and a log of every call that flushes, renames, walks, reads or removes a tree.
#[derive(Default)]
pub(super) struct CutFiles {
    inner: Option<FolderFiles>,
    pub(super) cut: AtomicBool,
    pub(super) flushes_fail: AtomicBool,
    pub(super) renames_fail: AtomicBool,
    pub(super) blob_removals_fail: AtomicBool,
    pub(super) fold_case: AtomicBool,
    /// Every flush answers at once: a crash of the process (not of the power) loses no write, so
    /// a proof of order alone runs without waiting on the disk.
    pub(super) flushes_skipped: AtomicBool,
    /// A stat of large bytes fails (`exists` under `blobs/`).
    pub(super) blob_stats_fail: AtomicBool,
    pub(super) log: Mutex<Vec<String>>,
}

impl CutFiles {
    fn inner(&self) -> &FolderFiles {
        self.inner.as_ref().expect("made on a folder")
    }
    fn refuse(&self, armed: &AtomicBool, name: &str) -> io::Result<()> {
        if armed.load(Ordering::SeqCst) && name.starts_with("folders") { Err(io::Error::other("a crash point")) } else { Ok(()) }
    }
    fn note(&self, what: &str, name: &str) {
        self.log.lock().unwrap().push(format!("{what} {name}"));
    }
    fn fold(&self, name: &str) -> String {
        if self.fold_case.load(Ordering::SeqCst) { name.to_lowercase() } else { name.to_string() }
    }
    pub(super) fn logged(&self, what: &str) -> Vec<String> {
        self.log.lock().unwrap().iter().filter(|line| line.starts_with(what)).cloned().collect()
    }
}

impl StoreFiles for CutFiles {
    fn read(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        self.inner().read(name)
    }
    fn exists(&self, name: &str) -> io::Result<bool> {
        if self.blob_stats_fail.load(Ordering::SeqCst) && name.starts_with("blobs/") {
            return Err(io::Error::other("a stat that fails"));
        }
        self.inner().exists(&self.fold(name))
    }
    fn list(&self, under: &str) -> io::Result<Vec<String>> {
        self.inner().list(under)
    }
    fn make_folder(&self, under: &str) -> io::Result<()> {
        self.inner().make_folder(&self.fold(under))
    }
    fn write_new(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        if name.ends_with("/second.txt") {
            self.refuse(&self.cut, name)?;
        }
        self.inner().write_new(&self.fold(name), bytes)
    }
    fn append(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.inner().append(name, bytes)
    }
    fn flush(&self, name: &str) -> io::Result<()> {
        if self.flushes_skipped.load(Ordering::SeqCst) {
            return Ok(());
        }
        self.inner().flush(name)
    }
    fn cut(&self, name: &str, len: u64) -> io::Result<()> {
        self.inner().cut(name, len)
    }
    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        self.refuse(&self.renames_fail, to)?;
        self.note("rename", to);
        self.inner().rename(from, to)
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        self.refuse(&self.cut, name)?;
        if self.blob_removals_fail.load(Ordering::SeqCst) && name.starts_with("blobs/") {
            return Err(io::Error::other("a removal that fails"));
        }
        self.inner().remove(name)
    }
    fn flush_folder(&self, under: &str) -> io::Result<()> {
        if under == "folders" {
            self.refuse(&self.flushes_fail, under)?;
        }
        self.note("flush", under);
        if self.flushes_skipped.load(Ordering::SeqCst) {
            return Ok(());
        }
        self.inner().flush_folder(&self.fold(under))
    }
    fn list_folders(&self, under: &str) -> io::Result<Vec<String>> {
        self.inner().list_folders(under)
    }
    fn remove_tree(&self, under: &str) -> io::Result<()> {
        self.refuse(&self.cut, under)?;
        self.note("remove_tree", under);
        self.inner().remove_tree(under)
    }
    fn read_beneath(&self, under: &str, name: &Path) -> io::Result<Option<Vec<u8>>> {
        self.note("read", under);
        self.inner().read_beneath(under, name)
    }
    fn size(&self, name: &str) -> io::Result<Option<u64>> {
        self.inner().size(name)
    }
    fn walk_beneath(&self, under: &str) -> io::Result<Vec<PathBuf>> {
        self.note("walk", under);
        self.inner().walk_beneath(under)
    }
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, core_base::register::Refusal> {
        self.inner().lock_writer()
    }
    fn folder(&self) -> Option<&Path> {
        self.inner().folder()
    }
}

pub(super) fn open_cut(dir: &Path, fk: &Arc<FileKey>, cut: bool) -> (Arc<CutFiles>, Store, WriteHandle) {
    let files = Arc::new(CutFiles { inner: Some(FolderFiles::new(dir)), cut: AtomicBool::new(cut), ..CutFiles::default() });
    let (store, w) = Store::open_on(files.clone(), fk.clone(), BUILD).unwrap();
    (files, store, w)
}

/// The store in `dir` over files that skip every flush (see [`CutFiles::flushes_skipped`]).
pub(super) fn open_unflushed(dir: &Path, fk: &Arc<FileKey>) -> (Store, WriteHandle) {
    let files = Arc::new(CutFiles { inner: Some(FolderFiles::new(dir)), flushes_skipped: AtomicBool::new(true), ..CutFiles::default() });
    Store::open_on(files, fk.clone(), BUILD).unwrap()
}

/// The rows `src-a` (with bytes) and `area`, and the folder of `area` laid with `a.txt` from `src-a`.
fn laid(w: &mut WriteHandle) -> (FolderLease, PathBuf, FolderEntry) {
    let a = source(w, "src-a", "a.txt", b"bytes of a");
    ops(w, vec![put_op("area")]).unwrap();
    let l = lease("area", "machine-1", "try-1");
    w.materialize_folder(&id("machine-1"), &l, std::slice::from_ref(&a)).unwrap();
    let place = w.folder_place(&l).unwrap();
    (l, place, a)
}

fn blob_file(dir: &Path, bytes: &[u8]) -> PathBuf {
    dir.join("blobs").join(BlobHash::of(bytes).to_hex())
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
/// refused before a byte is laid; and a link the holder left to a file outside the folder is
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
    w.suspend_folder(&l).unwrap();
    let delta = w.collect_folder(&l).unwrap();
    assert_eq!(delta, FolderDelta::default(), "a link is neither a change nor a file of the folder");
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap(), vec![l.clone()]);
    assert!(!blob_file(dir.path(), b"outside-bytes-0001").exists(), "no outside byte was staged");
    assert!(w.revoke_folder(&l).unwrap().cleanup_owed.is_none());
    assert_eq!(std::fs::read(outside.path().join("secret")).unwrap(), b"outside-bytes-0001", "the end removed the link, not what it names");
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
        assert_eq!(w.suspend_folder(wrong).unwrap_err().word, folder_words::NOT_YOUR_LEASE, "the host's fact is taken for the exact lease only");
        assert_eq!(w.collect_folder(wrong).unwrap_err().word, folder_words::NOT_YOUR_LEASE);
        assert_eq!(w.revoke_folder(wrong).unwrap_err().word, folder_words::NOT_YOUR_LEASE);
        assert_eq!(w.folder_place(wrong).unwrap_err().word, folder_words::NOT_YOUR_LEASE);
    }
    assert_eq!(w.materialize_folder(&id("machine-1"), &other_try, std::slice::from_ref(&a)).unwrap_err().word, folder_words::NOT_YOUR_LEASE);
    assert_eq!(w.collect_folder(&other_row).unwrap_err().word, folder_words::NO_FOLDER);
    assert_eq!(on_disk(&w, &l).len(), 2, "no refused call touched the folder");
}

/// The door of the running holder: the Store reads nothing and removes nothing in a folder until
/// the host said its holder is stopped, not at a save, an end, an erase, a tick or an open; and
/// it stops reading when the host lets the holder run again.
#[test]
fn g38_a_folder_whose_holder_may_run_is_never_read() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let l;
    {
        let (files, _store, mut w) = open_cut(dir.path(), &fk, false);
        let (lease, place, _a) = laid(&mut w);
        l = lease;
        std::fs::write(place.join("new.txt"), b"the holder writes").unwrap();
        w.suspend_folder(&l).unwrap();
        assert_eq!(w.collect_folder(&l).unwrap().staged.len(), 1);
        w.resume_folder(&l).unwrap();
        files.log.lock().unwrap().clear();
        assert_eq!(w.collect_folder(&l).unwrap_err().word, folder_words::HOLDER_NOT_STOPPED, "a resumed holder may write again");
        assert_eq!(w.revoke_folder(&l).unwrap_err().word, folder_words::HOLDER_NOT_STOPPED);
        ops(&mut w, vec![Op::Delete { key: key("src-a") }]).unwrap();
        assert_eq!(w.finish_owed_folders().unwrap_err().word, folder_words::ERASE_OWED, "the erase waits for the host; it does not go in");
        for act in ["walk", "read", "remove_tree"] {
            assert_eq!(files.logged(act), Vec::<String>::new(), "the Store went into a folder whose holder may run");
        }
        assert_eq!(std::fs::read(place.join("a.txt")).unwrap(), b"bytes of a", "nothing was picked out of a live tree");
        // A row of the erased key put back later is another row: the revocation stands until the end.
        ops(&mut w, vec![put_op("src-a")]).unwrap();
        assert_eq!(w.folder_place(&l).unwrap_err().word, folder_words::REVOKED_BY_ERASE);
        w.suspend_folder(&l).unwrap();
        assert_eq!(w.resume_folder(&l).unwrap_err().word, folder_words::REVOKED_BY_ERASE);
        let delta = w.collect_folder(&l).unwrap();
        assert_eq!((delta.staged, delta.lost), (vec![], vec!["new.txt".to_string()]), "a revoked lease saves no new file");
    }
    let (files, _store, mut w) = open_cut(dir.path(), &fk, false);
    assert_eq!(w.folder_leases().len(), 1);
    assert_eq!(w.collect_folder(&l).unwrap_err().word, folder_words::HOLDER_NOT_STOPPED, "an open assumes no holder stopped");
    assert_eq!(files.logged("walk"), Vec::<String>::new());
}

/// The promise of a save: the holder's changes come back as staged digests, the Store's own
/// bytes are a copy the folder never changes, no commit lands; an end after the bind loses
/// nothing, and an end with no save names each change it dropped, once the bytes are gone.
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
    w.suspend_folder(&l).unwrap();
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
    assert!(blob_file(dir.path(), b"bytes of a, changed").exists() && store.blob_uses(&changed) == 0, "the change is staged, used by no row");

    // The Gate binds the save, then ends the lease: nothing is lost, and the tree is gone.
    ops(&mut w, vec![Op::UseBlobFor { key: key("src-a"), hash: changed }, Op::UseBlobFor { key: key("area"), hash: added }]).unwrap();
    let ended = w.revoke_folder(&l).unwrap();
    assert_eq!((ended.lost, ended.not_read, ended.cleanup_owed), (vec![], None, None));
    assert!(!root.exists(), "the report comes once the bytes are gone");
    assert_eq!(w.collect_folder(&l).unwrap_err().word, folder_words::NO_FOLDER);
    assert!(blob_file(dir.path(), b"a new file").exists(), "what was bound stays");

    let l2 = lease("area", "machine-1", "try-2");
    w.materialize_folder(&id("machine-1"), &l2, std::slice::from_ref(&a)).unwrap();
    let root = w.folder_place(&l2).unwrap();
    std::fs::create_dir(root.join("shut")).unwrap();
    std::fs::write(root.join("shut/note.txt"), b"unsaved").unwrap();
    w.suspend_folder(&l2).unwrap();
    assert_eq!(w.collect_folder(&l2).unwrap().staged.len(), 1);
    // The holder took the rights away from a folder of its own: the end still removes it.
    std::fs::set_permissions(root.join("shut"), std::os::unix::fs::PermissionsExt::from_mode(0o500)).unwrap();
    let ended = w.revoke_folder(&l2).unwrap();
    assert_eq!(ended.lost, vec!["shut/note.txt".to_string()], "a save the Gate did not bind is named as lost");
    assert!(!root.exists() && !blob_file(dir.path(), b"unsaved").exists(), "the end gave the save's hold back");
}

/// The promise of a save's hold (the outside reading of run 3): another act that stages and binds
/// the same bytes, and then drops them, takes nothing from the save; its delta still binds.
#[test]
fn g38_a_saves_hold_outlives_another_acts_bind_of_the_same_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    let (l, place, _a) = laid(&mut w);
    std::fs::write(place.join("new.txt"), b"shared bytes").unwrap();
    w.suspend_folder(&l).unwrap();
    let delta = w.collect_folder(&l).unwrap();
    let shared = delta.staged[0].hash;
    assert_eq!(w.stage_blob(b"shared bytes").unwrap(), shared);
    ops(&mut w, vec![put_op("other"), Op::UseBlobFor { key: key("other"), hash: shared }]).unwrap();
    ops(&mut w, vec![Op::DropBlobFor { key: key("other"), hash: shared }]).unwrap();
    assert!(blob_file(dir.path(), b"shared bytes").exists(), "the other act's bind and drop took the save's bytes");
    ops(&mut w, vec![Op::UseBlobFor { key: key("area"), hash: shared }]).unwrap();
}

/// The door of the two holds at an erase: the erase takes the erased bytes back from a folder's
/// save, never from an act that staged the same bytes itself; the act's hold keeps their file
/// until the act gives it back, and then they go.
#[test]
fn g38_an_erase_takes_back_a_saves_hold_and_never_an_acts() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    let (l, place, a) = laid(&mut w);
    std::fs::copy(place.join("a.txt"), place.join("copy.txt")).unwrap();
    w.suspend_folder(&l).unwrap();
    assert_eq!(w.collect_folder(&l).unwrap().staged[0].hash, a.hash, "the save holds the bytes of src-a");
    assert_eq!(w.stage_blob(b"bytes of a").unwrap(), a.hash);
    ops(&mut w, vec![Op::Delete { key: key("src-a") }]).unwrap();
    assert!(blob_file(dir.path(), b"bytes of a").exists(), "the erase took the act's own hold");
    w.unstage_blob(&a.hash).unwrap();
    assert!(!blob_file(dir.path(), b"bytes of a").exists(), "the save's hold was not taken back: the bytes outlive the act's");
    w.revoke_folder(&l).unwrap();
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap(), vec![]);
}

/// The promise of the debt's last part: when the staged copy of erased bytes cannot be removed,
/// the erase is not done even with every lease ended; the proof refuses, each tick tries again,
/// and the debt goes only with the file.
#[test]
fn g38_staged_bytes_an_erase_cannot_remove_keep_it_owed() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (files, _store, mut w) = open_cut(dir.path(), &fk, false);
    let (l, place, _a) = laid(&mut w);
    std::fs::copy(place.join("a.txt"), place.join("copy.txt")).unwrap();
    w.suspend_folder(&l).unwrap();
    w.collect_folder(&l).unwrap();
    files.blob_removals_fail.store(true, Ordering::SeqCst);
    ops(&mut w, vec![Op::Delete { key: key("src-a") }]).unwrap();
    assert!(w.revoke_folder(&l).unwrap().cleanup_owed.is_none(), "the lease and its tree are gone");
    assert!(blob_file(dir.path(), b"bytes of a").exists(), "the removal failed");
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap_err().word, folder_words::ERASE_OWED, "no lease is left, and the erase is not done");
    assert!(w.finish_owed_folders().is_err());
    assert!(dir.path().join("folders/erase-debt").exists(), "the debt stays on disk for the next open");
    files.blob_removals_fail.store(false, Ordering::SeqCst);
    w.finish_owed_folders().unwrap();
    assert!(!blob_file(dir.path(), b"bytes of a").exists() && !dir.path().join("folders/erase-debt").exists());
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap(), vec![]);
}

/// The promise of a save not yet bound (the outside reading of run 3): the tree stays until the
/// Gate ends the lease, so a crash between the save and its bind loses no edit; the next open
/// sweeps the staged bytes and the same save stages them again.
#[test]
fn g38_a_save_not_yet_bound_is_still_in_its_tree_after_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (l, delta);
    {
        let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
        let (lease, place, _a) = laid(&mut w);
        l = lease;
        std::fs::write(place.join("a.txt"), b"the last edit").unwrap();
        w.suspend_folder(&l).unwrap();
        delta = w.collect_folder(&l).unwrap();
        assert_eq!(delta.staged.len(), 1);
    }
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    assert!(!blob_file(dir.path(), b"the last edit").exists(), "the open swept what no row uses");
    w.suspend_folder(&l).unwrap();
    assert_eq!(w.collect_folder(&l).unwrap(), delta, "the edit is saved again from the tree");
    ops(&mut w, vec![Op::UseBlobFor { key: key("src-a"), hash: delta.staged[0].hash }]).unwrap();
}

/// The door of a name a later lay cannot take: a file the holder named with a backslash, or with
/// bytes that are not UTF-8, refuses the save, never saved under another name nor left out
/// unsaid; an end says the folder was not read in full and removes it all the same.
#[test]
fn g38_a_name_a_lay_cannot_take_refuses_the_save() {
    use std::os::unix::ffi::OsStrExt;
    for odd in [&b"x\\y.txt"[..], &b"copy-\xff.txt"[..]] {
        let dir = tempfile::tempdir().unwrap();
        let fk = Arc::new(FileKey::generate());
        let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
        let (l, place, _a) = laid(&mut w);
        std::fs::write(place.join(std::ffi::OsStr::from_bytes(odd)), b"the holder's bytes").unwrap();
        w.suspend_folder(&l).unwrap();
        assert_eq!(w.collect_folder(&l).unwrap_err().word, folder_words::PATH_ESCAPES);
        let ended = w.revoke_folder(&l).unwrap();
        assert!(ended.not_read.is_some() && ended.cleanup_owed.is_none());
        assert!(!place.exists());
    }
}

/// The promise of a refused save: what it staged before the refusal is given back, so no hold of
/// it keeps bytes no delta names.
#[test]
fn g38_a_refused_save_gives_back_what_it_staged() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    let (l, place, _a) = laid(&mut w);
    std::fs::write(place.join("0-first.txt"), b"staged then refused").unwrap();
    std::fs::File::create(place.join("z-huge.bin")).unwrap().set_len(FOLDER_FILE_MOST + 1).unwrap();
    w.suspend_folder(&l).unwrap();
    assert_eq!(w.collect_folder(&l).unwrap_err().word, folder_words::FILE_TOO_LARGE);
    assert!(!blob_file(dir.path(), b"staged then refused").exists(), "a refused save left a staging");
}

/// The door of the modes: a laid file and the folder of folders are the owner's alone, whatever
/// the process's umask lets others read.
#[test]
fn g38_a_laid_file_is_the_owners_alone() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    let (_l, place, _a) = laid(&mut w);
    for at in [dir.path().join("folders"), place.clone(), place.join("a.txt")] {
        let mode = std::fs::metadata(&at).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{} is open to others: {mode:o}", at.display());
    }
}

/// The door of the file boundary: a name with a parent part never leaves the folder it is read in.
#[test]
fn g38_a_name_with_a_parent_part_is_refused_at_the_file_boundary() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("under/x")).unwrap();
    std::fs::write(dir.path().join("secret"), b"outside-bytes-0002").unwrap();
    let files = FolderFiles::new(dir.path());
    for name in ["x/../../secret", "../secret", "x/./../../secret"] {
        let read = files.read_beneath("under", Path::new(name));
        assert!(!matches!(read, Ok(Some(_))), "{name:?} read a file outside the folder");
    }
}

/// The door of a source over the bound (the outside reading of run 3): the lay asks the length of
/// the sealed file before it reads it, so a source over the bound is refused with the word of
/// the bound, never read into memory first.
#[test]
fn g38_a_source_over_the_bound_is_refused_before_it_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (files, _store, mut w) = open_cut(dir.path(), &fk, false);
    let a = source(&mut w, "src-a", "a.txt", b"bytes of a");
    ops(&mut w, vec![put_op("area")]).unwrap();
    // The sealed file of the source, grown over the bound on the disk (no test writes 256 MiB).
    std::fs::OpenOptions::new().write(true).open(blob_file(dir.path(), b"bytes of a")).unwrap().set_len(FOLDER_FILE_MOST + 8192).unwrap();
    let l = lease("area", "machine-1", "try-1");
    assert_eq!(w.materialize_folder(&id("machine-1"), &l, &[a]).unwrap_err().word, folder_words::FILE_TOO_LARGE);
    assert_eq!(files.logged("rename").iter().filter(|line| line.ends_with(".lease")).count(), 0, "no lease was made live");
    assert_eq!(std::fs::read_dir(dir.path().join("folders")).unwrap().count(), 0, "the refused lay left nothing");
}

/// The promise of a lay that answered (the outside reading of run 3): every folder it made is
/// flushed, a child before its parent, with the store's folder when `folders/` is new, BEFORE
/// the rename that makes the lease live; a power cut after the answer finds every laid path.
#[test]
fn g38_a_lay_flushes_every_folder_it_made_before_the_lease_is_live() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (files, _store, mut w) = open_cut(dir.path(), &fk, false);
    let a = source(&mut w, "src-a", "a.txt", b"bytes of a");
    ops(&mut w, vec![put_op("area")]).unwrap();
    let l = lease("area", "machine-1", "try-1");
    files.log.lock().unwrap().clear();
    w.materialize_folder(&id("machine-1"), &l, &[a.clone(), FolderEntry { relative_path: "deep/er/b.txt".into(), ..a }]).unwrap();
    let tree = format!("folders/{}", l.id().to_hex());
    let log = files.log.lock().unwrap().clone();
    let at = |line: String| log.iter().position(|l| *l == line).unwrap_or_else(|| panic!("{line:?} is not in {log:?}"));
    let live = at(format!("rename {tree}.lease"));
    let flushed = [at(format!("flush {tree}/deep/er")), at(format!("flush {tree}/deep")), at(format!("flush {tree}"))];
    assert!(flushed.is_sorted() && flushed[2] < live, "a folder was flushed after its parent, or after the lease was live: {log:?}");
    assert!(at("flush ".to_string()) < flushed[0], "the store's folder holds the new folder of folders durably first");
    assert!(log[live + 1..].contains(&"flush folders".to_string()), "the rename itself is flushed");
}

/// The door of two spellings (the outside reading of run 3): on a volume blind to case, two
/// entries whose FOLDERS differ only in case would land in one folder under one spelling; the
/// lay refuses them, as it refuses two such file names, and leaves nothing.
#[test]
fn g38_two_spellings_of_one_folder_are_refused_at_the_lay() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (files, _store, mut w) = open_cut(dir.path(), &fk, false);
    let a = source(&mut w, "src-a", "Dir/a.txt", b"bytes of a");
    ops(&mut w, vec![put_op("area")]).unwrap();
    let l = lease("area", "machine-1", "try-1");
    files.fold_case.store(true, Ordering::SeqCst);
    for other in ["dir/b.txt", "Dir/A.TXT"] {
        let entries = [a.clone(), FolderEntry { relative_path: other.into(), ..a.clone() }];
        assert_eq!(w.materialize_folder(&id("machine-1"), &l, &entries).unwrap_err().word, folder_words::PATHS_CLASH, "{other:?}");
        assert_eq!(std::fs::read_dir(dir.path().join("folders")).unwrap().count(), 0, "a refused lay left bytes");
    }
    w.materialize_folder(&id("machine-1"), &l, &[a.clone(), FolderEntry { relative_path: "Dir/b.txt".into(), ..a }]).unwrap();
}

/// The promise of the end (the outside reading of run 3): one rename of the manifest ends a
/// lease. Refused, the lease stands, here and after a reopen; done, the lease is ended whatever
/// fails after it, and is never reported kept while the disk could say ended.
#[test]
fn g38_an_end_is_one_rename_and_is_never_reported_kept_after_it() {
    let fk = Arc::new(FileKey::generate());
    let kept = tempfile::tempdir().unwrap();
    {
        let (files, _store, mut w) = open_cut(kept.path(), &fk, false);
        let (l, place, _a) = laid(&mut w);
        w.suspend_folder(&l).unwrap();
        files.renames_fail.store(true, Ordering::SeqCst);
        assert!(w.revoke_folder(&l).is_err(), "the rename was refused: the lease stands");
        assert_eq!(w.collect_folder(&l).unwrap(), FolderDelta::default());
        assert!(place.join("a.txt").exists());
    }
    let (_store, w) = JOURNAL.open(kept.path(), &fk);
    assert_eq!(w.folder_leases().len(), 1, "a lease reported kept is live after a reopen, with its bytes");
    assert!(w.folder_place(&w.folder_leases()[0].0).unwrap().join("a.txt").exists());

    let ended = tempfile::tempdir().unwrap();
    let (l, place);
    {
        let (files, _store, mut w) = open_cut(ended.path(), &fk, false);
        let (lease, at, _a) = laid(&mut w);
        (l, place) = (lease, at);
        w.suspend_folder(&l).unwrap();
        files.flushes_fail.store(true, Ordering::SeqCst);
        assert!(w.revoke_folder(&l).unwrap().cleanup_owed.is_some(), "the rename landed: the lease ended, its removal owed");
        assert_eq!(w.collect_folder(&l).unwrap_err().word, folder_words::NO_FOLDER);
        assert_eq!(w.folder_copies_of(&key("src-a")).unwrap(), vec![l.clone()], "the tree still on disk is a carrier");
    }
    let (_store, w) = JOURNAL.open(ended.path(), &fk);
    assert!(w.folder_leases().is_empty() && !place.exists(), "the open finished the end");
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap(), vec![]);
}

/// The promise of the owed cleanup: an end ends the lease at once, and when the removal of its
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
        w.suspend_folder(&l).unwrap();
        files.cut.store(true, Ordering::SeqCst);
        assert!(w.revoke_folder(&l).unwrap().cleanup_owed.is_some(), "the lease ended, its cleanup owed");
        assert_eq!(w.collect_folder(&l).unwrap_err().word, folder_words::NO_FOLDER, "access ended at once");
        assert!(root.join("a.txt").exists(), "the crash left the bytes");
    }
    let (store, w) = JOURNAL.open(dir.path(), &fk);
    assert!(!root.exists());
    assert!(w.folder_leases().is_empty());
    assert_eq!(std::fs::read_dir(dir.path().join("folders")).unwrap().count(), 0, "no manifest is left");
    drop((store, w));

    // A lay cut half way: its manifest was written as an owed removal first.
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

/// The promise of the erase: a delete of a source row revokes every lease laid from it, whole.
/// The proof names those leases until each is ended; a revoked lease is neither mounted nor
/// resumed; its save leaves out the erased row's copies (the laid file and each exact copy) and
/// keeps the holder's other work; its end removes the whole tree; a lease that never held the
/// row is not touched; and a delete of a folder's own row revokes that folder the same way.
#[test]
fn g38_after_an_erase_no_byte_of_the_erased_row_stays_in_any_folder() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let erased: &[u8] = b"erased-bytes-0001";
    let folders = dir.path().join("folders");
    let one = lease("area-1", "machine-1", "try-1");
    let two = lease("area-2", "machine-1", "try-1");
    let three = lease("area-3", "machine-1", "try-1");
    {
        let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
        let a = source(&mut w, "src-a", "a.txt", erased);
        let b = source(&mut w, "src-b", "b.txt", b"bytes of b");
        ops(&mut w, vec![put_op("area-1"), put_op("area-2"), put_op("area-3")]).unwrap();
        w.materialize_folder(&id("machine-1"), &one, &[a.clone(), b.clone()]).unwrap();
        w.materialize_folder(&id("machine-1"), &two, &[FolderEntry { relative_path: "x/a.txt".into(), ..a.clone() }]).unwrap();
        w.materialize_folder(&id("machine-1"), &three, std::slice::from_ref(&b)).unwrap();
        let place = w.folder_place(&one).unwrap();
        std::fs::copy(place.join("a.txt"), place.join("copy.txt")).unwrap();
        std::fs::write(place.join("b.txt"), b"bytes of b, changed").unwrap();
        std::fs::write(place.join("note.txt"), b"the holder's own note").unwrap();
        // A save before the erase staged the copy under the save's hold; the holder then runs on.
        w.suspend_folder(&one).unwrap();
        assert_eq!(w.collect_folder(&one).unwrap().staged.len(), 3);
        w.resume_folder(&one).unwrap();

        ops(&mut w, vec![Op::Delete { key: key("src-a") }]).unwrap();
        assert_eq!(w.folder_copies_of(&key("src-a")).unwrap().len(), 3, "the erase is not done while a lease live at it stands");
        assert!(!blob_file(dir.path(), erased).exists(), "the erase took the erased bytes back from the save");
        assert_eq!(ops(&mut w, vec![Op::UseBlobFor { key: key("area-1"), hash: a.hash }]).unwrap_err().word, words::BLOB_MISSING, "no commit binds them");
        for revoked in [&one, &two] {
            assert_eq!(w.folder_place(revoked).unwrap_err().word, folder_words::REVOKED_BY_ERASE, "a revoked lease is not mounted");
            w.suspend_folder(revoked).unwrap();
            assert_eq!(w.resume_folder(revoked).unwrap_err().word, folder_words::REVOKED_BY_ERASE, "nor resumed");
        }
        assert!(w.folder_place(&three).is_ok(), "a lease not laid from the row is not revoked");
        assert_eq!(w.finish_owed_folders().unwrap_err().word, folder_words::ERASE_OWED);
    }
    // A reopen forgets no part of the erase, and takes no holder for stopped.
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    let mut named = w.folder_copies_of(&key("src-a")).unwrap();
    named.sort_by_key(|l| l.row.key.clone());
    assert_eq!(named, vec![one.clone(), two.clone(), three.clone()]);
    assert_eq!(w.folder_place(&one).unwrap_err().word, folder_words::REVOKED_BY_ERASE, "the revocation is kept on disk");
    assert!(any_file_holds(&folders, erased));
    assert_eq!(w.revoke_folder(&one).unwrap_err().word, folder_words::HOLDER_NOT_STOPPED);

    w.suspend_folder(&one).unwrap();
    let delta = w.collect_folder(&one).unwrap();
    let kept: Vec<(&str, RowKey)> = delta.staged.iter().map(|e| (e.relative_path.as_str(), e.row.clone())).collect();
    assert_eq!(kept, vec![("b.txt", key("src-b"))], "the save leaves out the erased row's file and its copy");
    assert_eq!(delta.lost, vec!["note.txt".to_string()], "a file at no laid path of a standing row is named, not saved");
    assert_eq!(delta.removed, vec![], "the erased row's entry is not a removal to bind");
    ops(&mut w, delta.staged.iter().map(|e| Op::UseBlobFor { key: e.row.clone(), hash: e.hash }).collect()).unwrap();
    assert_eq!(w.revoke_folder(&one).unwrap().lost, vec!["note.txt".to_string()]);
    let mut named = w.folder_copies_of(&key("src-a")).unwrap();
    named.sort_by_key(|l| l.row.key.clone());
    assert_eq!(named, vec![two.clone(), three.clone()]);
    w.suspend_folder(&two).unwrap();
    assert!(w.revoke_folder(&two).unwrap().cleanup_owed.is_none());
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap(), vec![three.clone()], "the lease live at the erase may hold a copy");
    assert_eq!(on_disk(&w, &three), vec![("b.txt".into(), b"bytes of b".to_vec())], "a lease that never held the row is not touched");

    // The erase of the folder's own row: the proof names it until it is ended.
    std::fs::write(w.folder_place(&three).unwrap().join("unsaved.txt"), b"unsaved").unwrap();
    ops(&mut w, vec![Op::Delete { key: key("area-3") }]).unwrap();
    assert_eq!(w.folder_copies_of(&key("area-3")).unwrap(), vec![three.clone()]);
    w.suspend_folder(&three).unwrap();
    assert_eq!(w.collect_folder(&three).unwrap(), FolderDelta::default(), "what the holder added goes with the erased row");
    w.revoke_folder(&three).unwrap();
    assert_eq!(w.folder_copies_of(&key("area-3")).unwrap(), vec![]);
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap(), vec![]);
    w.finish_owed_folders().unwrap();
    assert!(!any_file_holds(&folders, erased), "no byte of the erased row in any folder");
    assert_eq!(std::fs::read_dir(&folders).unwrap().count(), 0, "no tree, no manifest, no debt is left");
}

/// The promise of a row put back: a change that deletes a row and puts it again erases nothing,
/// so the folders laid from it stand and no debt stays.
#[test]
fn g38_a_row_deleted_and_put_back_in_one_change_keeps_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    let (l, place, a) = laid(&mut w);
    ops(&mut w, vec![Op::Delete { key: key("src-a") }, put_op("src-a"), Op::UseBlobFor { key: key("src-a"), hash: a.hash }]).unwrap();
    assert_eq!(w.folder_place(&l).unwrap(), place);
    w.finish_owed_folders().unwrap();
    assert!(!dir.path().join("folders/erase-debt").exists());
}
