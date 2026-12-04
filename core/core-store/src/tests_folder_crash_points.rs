//! Need G38, the crash points of an erase that reaches materialized folders: the store is stopped
//! after EVERY durable step of the erase (each call of its files that writes), opened again with
//! the removals still failing, and every debt must still be owed: each file of a folder that holds
//! the erased bytes is named by `folder_copies_of`, or the proof refuses; once the removals work,
//! one tick leaves no byte of the erased row in any folder and the proof is empty.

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
    fn hash_beneath(&self, under: &str, name: &Path) -> io::Result<Option<BlobHash>> {
        self.inner.hash_beneath(under, name)
    }
    fn walk_beneath(&self, under: &str) -> io::Result<Vec<PathBuf>> {
        self.inner.walk_beneath(under)
    }
    fn remove_beneath_if(&self, under: &str, name: &Path, erased: &dyn Fn(Option<&BlobHash>) -> bool) -> io::Result<bool> {
        self.write()?;
        self.inner.remove_beneath_if(under, name, erased)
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
/// the holder under a name no manifest gives, and a save of the first folder staged a copy;
/// `src-c` holds bytes laid nowhere that the holder keeps a copy of; then the erase of both runs with the store stopped after `budget` calls that write. Gives the
/// number of calls that write the erase made.
fn erase_with_a_crash_after(dir: &Path, fk: &Arc<FileKey>, budget: i64) -> i64 {
    let files = Arc::new(CrashFiles { inner: FolderFiles::new(dir), budget: AtomicI64::new(i64::MAX) });
    let (_store, mut w) = Store::open_on(files.clone(), fk.clone(), BUILD).unwrap();
    let a = source(&mut w, "src-a", "a.txt", ERASED);
    let b = source(&mut w, "src-b", "b.txt", b"bytes of b");
    let _c = source(&mut w, "src-c", "c.txt", ERASED_UNLAID);
    ops(&mut w, vec![put_op("area-1"), put_op("area-2")]).unwrap();
    let (one, two) = (lease("area-1", "machine-1", "try-1"), lease("area-2", "machine-1", "try-1"));
    w.materialize_folder(&id("machine-1"), &one, &[a.clone(), b]).unwrap();
    w.materialize_folder(&id("machine-1"), &two, &[FolderEntry { relative_path: "x/a.txt".into(), ..a }]).unwrap();
    let p1 = w.folder_place(&one).unwrap();
    std::fs::write(p1.join("saved-copy.txt"), ERASED).unwrap();
    w.collect_folder(&one).unwrap();
    std::fs::write(p1.join("held-copy.txt"), ERASED).unwrap();
    std::fs::write(w.folder_place(&two).unwrap().join("held-c.txt"), ERASED_UNLAID).unwrap();
    files.budget.store(budget, Ordering::SeqCst);
    let _ = ops(&mut w, vec![Op::Delete { key: key("src-a") }, Op::Delete { key: key("src-c") }]);
    budget - files.budget.load(Ordering::SeqCst).max(0)
}

/// Stops the erase after `budget` calls that write, opens the store again with the removals still
/// failing and checks that every copy left is owed; then lets the removals work and checks that
/// one tick leaves none.
fn check_crash_point(fk: &Arc<FileKey>, budget: i64) {
    let dir = tempfile::tempdir().unwrap();
    erase_with_a_crash_after(dir.path(), fk, budget);
    let folders = dir.path().join("folders");
    let (files, store, mut w): (Arc<CutFiles>, _, _) = open_cut(dir.path(), fk, true);
    let rows = [("src-a", ERASED), ("src-c", ERASED_UNLAID)];
    let row_gone = store.snapshot().get(&key("src-a")).is_none();
    assert_eq!(row_gone, store.snapshot().get(&key("src-c")).is_none(), "one change deletes both");
    if row_gone {
        for (row, bytes) in rows {
            // A proof that refuses does not report the erase done; one that answers names every copy left.
            if let Ok(named) = w.folder_copies_of(&key(row)) {
                let named: Vec<PathBuf> = named.iter().map(|(l, path)| w.folder_place(l).map_or_else(|_| PathBuf::new(), |p| p.join(path))).collect();
                for path in files_holding(&folders, bytes) {
                    assert!(named.contains(&path), "crash after {budget} writes: {} holds the bytes of {row} and is not owed", path.display());
                }
            }
        }
    }
    files.cut.store(false, Ordering::SeqCst);
    w.finish_owed_folders().unwrap_or_else(|r| panic!("crash after {budget} writes: the tick: {r:?}"));
    if row_gone {
        for (row, bytes) in rows {
            assert_eq!(files_holding(&folders, bytes), Vec::<PathBuf>::new(), "crash after {budget} writes: bytes of {row} stay after the tick");
            assert_eq!(w.folder_copies_of(&key(row)).unwrap(), vec![], "crash after {budget} writes: {row}");
        }
    }
}

/// The property over every crash point of the erase: each stop after a call that writes, from the
/// first (before the debt is on disk) to the last (the debt removed), each in a store of its own.
#[test]
fn g38_a_crash_after_any_durable_step_of_an_erase_leaves_every_debt_owed() {
    let fk = Arc::new(FileKey::generate());
    let writes = erase_with_a_crash_after(tempfile::tempdir().unwrap().path(), &fk, i64::MAX);
    assert!(writes > 5, "the erase has more durable steps than {writes}");
    let points: Vec<i64> = (0..writes).collect();
    std::thread::scope(|scope| {
        for chunk in points.chunks(points.len().div_ceil(8)) {
            let fk = &fk;
            scope.spawn(move || chunk.iter().for_each(|budget| check_crash_point(fk, *budget)));
        }
    });
}
