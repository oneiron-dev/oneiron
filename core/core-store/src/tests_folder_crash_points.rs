//! Need G38, the crash points of an erase that revokes materialized folders: the erase as the Gate
//! drives it (the delete, then each revoked lease stopped and ended, then a tick) is stopped after
//! EVERY call of the store's files that writes, the store opened again with the removals still
//! failing, and every debt must still be owed: each file of a folder that still holds the erased
//! bytes lies in the tree of a lease that `folder_copies_of` names (or the proof refuses), no
//! commit binds the erased bytes, and a save of a revoked lease leaves the holder's copy of them
//! out; once the removals work, ending the named leases and one tick leave no byte of the erased
//! row in any folder, and the proof is empty.

use crate::tests::*;
use crate::tests_folder::{CutFiles, id, lease, open_cut, put_op, source};
use crate::*;
use core_secret::FileKey;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

/// The store's files, stopped for good after `budget` more calls that write (a crash there):
/// every later call that writes fails, as nothing lands after a process dies.
struct CrashFiles {
    inner: FolderFiles,
    budget: AtomicI64,
}

impl CrashFiles {
    fn write(&self) -> io::Result<()> {
        match self.budget.fetch_sub(1, Ordering::SeqCst) {
            n if n > 0 => Ok(()),
            _ => Err(io::Error::other("a crash point")),
        }
    }
}

impl StoreFiles for CrashFiles {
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
        self.write()?;
        self.inner.make_folder(under)
    }
    fn write_new(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.write()?;
        self.inner.write_new(name, bytes)
    }
    fn append(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.write()?;
        self.inner.append(name, bytes)
    }
    fn flush(&self, name: &str) -> io::Result<()> {
        self.write()?;
        self.inner.flush(name)
    }
    fn cut(&self, name: &str, len: u64) -> io::Result<()> {
        self.write()?;
        self.inner.cut(name, len)
    }
    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        self.write()?;
        self.inner.rename(from, to)
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        self.write()?;
        self.inner.remove(name)
    }
    fn flush_folder(&self, under: &str) -> io::Result<()> {
        self.write()?;
        self.inner.flush_folder(under)
    }
    fn list_folders(&self, under: &str) -> io::Result<Vec<String>> {
        self.inner.list_folders(under)
    }
    fn remove_tree(&self, under: &str) -> io::Result<()> {
        self.write()?;
        self.inner.remove_tree(under)
    }
    fn read_beneath(&self, under: &str, name: &Path) -> io::Result<Option<Vec<u8>>> {
        self.inner.read_beneath(under, name)
    }
    fn walk_beneath(&self, under: &str) -> io::Result<Vec<PathBuf>> {
        self.inner.walk_beneath(under)
    }
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, core_base::register::Refusal> {
        self.inner.lock_writer()
    }
    fn folder(&self) -> Option<&Path> {
        self.inner.folder()
    }
}

const ERASED: &[u8] = b"erased-bytes-0009";
/// The bytes of `src-c`, laid in no folder: only the erase's debt names them after a crash.
const ERASED_UNLAID: &[u8] = b"erased-bytes-0010";

/// Every file under `dir` (links not followed) whose bytes are exactly `bytes`.
fn files_holding(dir: &Path, bytes: &[u8]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(at) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&at) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            match std::fs::symlink_metadata(&path) {
                Ok(seen) if seen.is_dir() => todo.push(path),
                Ok(seen) if seen.is_file() && std::fs::read(&path).is_ok_and(|b| b == bytes) => out.push(path),
                _ => {}
            }
        }
    }
    out.sort();
    out
}

/// Lays the scene in `dir`: `src-a` holds the erased bytes, laid into two folders and copied by
/// one holder under a name no manifest gives, and a save of the first folder staged that copy;
/// `src-c` holds bytes laid nowhere. Then the whole erase of both runs, with the store's files
/// stopped after `budget` calls that write. Gives the calls that write the erase made, and
/// whether the stop fired (a call that writes came after it).
fn erase_with_a_crash_after(dir: &Path, fk: &Arc<FileKey>, budget: i64) -> (i64, bool) {
    let files = Arc::new(CrashFiles { inner: FolderFiles::new(dir), budget: AtomicI64::new(i64::MAX) });
    let (_store, mut w) = Store::open_on(files.clone(), fk.clone(), BUILD).unwrap();
    let a = source(&mut w, "src-a", "a.txt", ERASED);
    let b = source(&mut w, "src-b", "b.txt", b"bytes of b");
    let _c = source(&mut w, "src-c", "c.txt", ERASED_UNLAID);
    ops(&mut w, vec![put_op("area-1"), put_op("area-2")]).unwrap();
    let (one, two) = (lease("area-1", "machine-1", "try-1"), lease("area-2", "machine-1", "try-1"));
    w.materialize_folder(&id("machine-1"), &one, &[a.clone(), b]).unwrap();
    w.materialize_folder(&id("machine-1"), &two, &[FolderEntry { relative_path: "x/a.txt".into(), ..a }]).unwrap();
    std::fs::write(w.folder_place(&one).unwrap().join("held-copy.txt"), ERASED).unwrap();
    w.suspend_folder(&one).unwrap();
    w.collect_folder(&one).unwrap();
    w.resume_folder(&one).unwrap();
    files.budget.store(budget, Ordering::SeqCst);
    let _ = ops(&mut w, vec![Op::Delete { key: key("src-a") }, Op::Delete { key: key("src-c") }]);
    for revoked in [&one, &two] {
        let _ = w.suspend_folder(revoked).and_then(|()| w.revoke_folder(revoked));
    }
    let _ = w.finish_owed_folders();
    let left = files.budget.load(Ordering::SeqCst);
    (budget - left.max(0), left < 0)
}

/// Stops the erase after `budget` calls that write (it makes `writes` when nothing stops it),
/// opens the store again with the removals still failing and checks that every copy left is
/// owed; then lets the removals work, ends the leases the proof names and checks that one tick
/// leaves nothing.
fn check_crash_point(fk: &Arc<FileKey>, budget: i64, writes: i64) {
    let dir = tempfile::tempdir().unwrap();
    let (_, fired) = erase_with_a_crash_after(dir.path(), fk, budget);
    assert_eq!(fired, budget < writes, "crash after {budget} of {writes} writes: the stop fired exactly when a write was left");
    let folders = dir.path().join("folders");
    let blob = dir.path().join("blobs").join(BlobHash::of(ERASED).to_hex());
    let (files, store, mut w): (Arc<CutFiles>, _, _) = open_cut(dir.path(), fk, true);
    let row_gone = store.snapshot().get(&key("src-a")).is_none();
    assert_eq!(row_gone, store.snapshot().get(&key("src-c")).is_none(), "one change deletes both");
    assert!(row_gone || budget < writes, "an erase that nothing stopped deleted the rows");
    if !row_gone {
        assert_eq!(w.folder_leases().len(), 2, "crash after {budget} writes: the delete did not land, and no lease is revoked");
        return;
    }
    // A proof that refuses does not report the erase done; one that answers names the tree of every copy left.
    if let Ok(named) = w.folder_copies_of(&key("src-a")) {
        let trees: Vec<PathBuf> = named.iter().map(|l| folders.join(l.id().to_hex())).collect();
        for path in files_holding(&folders, ERASED) {
            assert!(trees.iter().any(|tree| path.starts_with(tree)), "crash after {budget} writes: {} holds the erased bytes and its lease is not owed", path.display());
        }
    }
    let bind = ops(&mut w, vec![Op::UseBlobFor { key: key("area-1"), hash: BlobHash::of(ERASED) }]);
    assert!(bind.is_err(), "crash after {budget} writes: a commit bound the erased bytes");
    files.cut.store(false, Ordering::SeqCst);
    let _ = w.finish_owed_folders();
    for revoked in w.folder_copies_of(&key("src-a")).unwrap_or_else(|r| panic!("crash after {budget} writes: the proof after a tick: {r:?}")) {
        w.suspend_folder(&revoked).unwrap();
        // The debt on disk, not the handle that died, tells the save which bytes are erased.
        let saved = w.collect_folder(&revoked).unwrap();
        assert!(saved.staged.iter().all(|e| e.hash != BlobHash::of(ERASED)), "crash after {budget} writes: a save after the reopen brought the erased bytes back");
        assert!(w.revoke_folder(&revoked).unwrap().cleanup_owed.is_none());
    }
    w.finish_owed_folders().unwrap_or_else(|r| panic!("crash after {budget} writes: the tick: {r:?}"));
    assert_eq!(files_holding(&folders, ERASED), Vec::<PathBuf>::new(), "crash after {budget} writes: erased bytes stay after the tick");
    for row in ["src-a", "src-c"] {
        assert_eq!(w.folder_copies_of(&key(row)).unwrap(), vec![], "crash after {budget} writes: {row}");
    }
    assert!(!blob.exists() && !folders.join("erase-debt").exists(), "crash after {budget} writes: a staged copy or the debt stays");
}

/// The property over every crash point of the erase: each stop after a call that writes, from the
/// first (before the debt is on disk) to none at all (the erase done), each in a store of its own.
#[test]
fn g38_a_crash_after_any_durable_step_of_an_erase_leaves_every_debt_owed() {
    let fk = Arc::new(FileKey::generate());
    let (writes, fired) = erase_with_a_crash_after(tempfile::tempdir().unwrap().path(), &fk, i64::MAX);
    assert!(writes > 12 && !fired, "the erase has more durable steps than {writes}");
    (0..=writes).for_each(|budget| check_crash_point(&fk, budget, writes));
}
