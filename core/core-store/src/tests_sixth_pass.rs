//! The third run of brief 06: the second reader's lines on run 2 that hold for this crate. One
//! guard per public call, no retry of large bytes answered from a stopped store, no folder made
//! by a files value after its store closed, and the two checks of a blob's bytes and temporary file.

use crate::tests::*;
use crate::tests_fourth_pass::RefusingFiles;
use crate::*;
use core_base::register::Refusal;
use core_secret::FileKey;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Files that keep nothing and count the calls that ended (the store in memory tells them).
#[derive(Default)]
struct CountedCalls(AtomicU64);

impl StoreFiles for CountedCalls {
    fn read(&self, _: &str) -> std::io::Result<Option<Vec<u8>>> {
        Ok(None)
    }
    fn exists(&self, _: &str) -> std::io::Result<bool> {
        Ok(false)
    }
    fn list(&self, _: &str) -> std::io::Result<Vec<String>> {
        Ok(Vec::new())
    }
    fn make_folder(&self, _: &str) -> std::io::Result<()> {
        Ok(())
    }
    fn write_new(&self, _: &str, _: &[u8]) -> std::io::Result<()> {
        Ok(())
    }
    fn append(&self, _: &str, _: &[u8]) -> std::io::Result<()> {
        Ok(())
    }
    fn flush(&self, _: &str) -> std::io::Result<()> {
        Ok(())
    }
    fn cut(&self, _: &str, _: u64) -> std::io::Result<()> {
        Ok(())
    }
    fn rename(&self, _: &str, _: &str) -> std::io::Result<()> {
        Ok(())
    }
    fn remove(&self, _: &str) -> std::io::Result<()> {
        Ok(())
    }
    fn flush_folder(&self, _: &str) -> std::io::Result<()> {
        Ok(())
    }
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, Refusal> {
        Ok(Box::new(()))
    }
    fn folder(&self) -> Option<&Path> {
        None
    }
    fn call_ended(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// The door of a commit is one call for the store's files, judged or not: each public call that
/// commits tells them once that it ended, whether it lands or its judgement refuses (a stop armed
/// for a step must end with the call that armed it, never one call early).
#[test]
fn each_public_call_that_commits_ends_once_for_the_store_s_files() {
    let files = Arc::new(CountedCalls::default());
    let (_store, mut w) = Store::open_in_memory_on(files.clone());
    let ended = || files.0.load(Ordering::SeqCst);
    let change = |k: &str| Change::from_batch(put(k, "1"), &stamp());
    w.apply(change("a")).unwrap();
    assert_eq!(ended(), 1, "apply");
    w.apply_proved(change("b")).unwrap();
    assert_eq!(ended(), 2, "apply_proved");
    w.apply_judged(|_| Ok(change("c"))).unwrap();
    assert_eq!(ended(), 3, "apply_judged");
    w.apply_judged_proved(|_| Ok(change("d"))).unwrap();
    assert_eq!(ended(), 4, "apply_judged_proved");
    w.apply_judged(|_| Err(Refusal::new(words::STALE, "the judgement refused"))).unwrap_err();
    assert_eq!(ended(), 5, "a judgement that refused");
}

/// After the rename of large bytes landed and the flush of its folder failed, the file that is there but may not be
/// durable is removed: a retry of the SAME bytes writes them again, never answered as kept through that file (ST-2).
#[test]
fn a_retry_of_the_same_large_bytes_after_a_failed_flush_of_their_folder_writes_them_again() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let files = Arc::new(RefusingFiles::new(dir.path()));
    let (store, mut w) = Store::open_on(files.clone(), fk.clone(), BUILD).unwrap();
    commit(&mut w, put("a", "1"));
    files.refuse_in(3); // the temporary file, the rename, then the flush of the folder
    let blobs = || std::fs::read_dir(dir.path().join("blobs")).unwrap().count();
    assert_eq!(w.stage_blob(b"large bytes").unwrap_err().word, crate::files::STAGING_NOT_WRITTEN);
    assert_eq!(blobs(), 0, "the file that may not be durable is removed");
    w.stage_blob(b"large bytes").expect("the retry writes them again");
    assert_eq!(blobs(), 1);
    drop((store, w));
    let (store, _w) = Store::open(dir.path(), fk, BUILD).unwrap();
    assert_eq!(value(&store.snapshot(), "a").as_deref(), Some("1"));
}

/// ST-1 at the files boundary: a files value makes the store's own folder before the lock, and a
/// folder inside it only while its store holds the lock; kept after its store closed, it makes none.
#[test]
fn a_files_value_makes_a_folder_inside_the_store_only_while_its_store_is_open() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("store");
    let fk = Arc::new(FileKey::generate());
    let files = Arc::new(FolderFiles::new(&root));
    assert!(files.make_folder("early").is_err() && !root.join("early").exists());
    files.make_folder("").unwrap();
    let (store, w) = Store::open_on(files.clone(), fk, BUILD).unwrap();
    files.make_folder("open").unwrap();
    drop((store, w));
    assert!(files.make_folder("late").is_err());
    assert!(!root.join("late").exists());
    files.make_folder("open").unwrap(); // there already: nothing is made
}

/// A write of large bytes whose rename the files refuse leaves no temporary file in the folder of large bytes: it is
/// removed at once, on every engine on disk, and the store goes on.
#[test]
fn a_temporary_file_of_large_bytes_of_a_refused_rename_is_removed_at_once() {
    for disk in disks() {
        let (name, open) = (disk.name, disk.open_on);
        let dir = tempfile::tempdir().unwrap();
        let fk = Arc::new(FileKey::generate());
        let files = Arc::new(RefusingFiles::new(dir.path()));
        let (store, mut w) = open(files.clone(), fk.clone(), BUILD).unwrap();
        commit(&mut w, put("a", "1"));
        files.refuse_in(2); // the temporary file is written, its rename refused
        assert_eq!(w.stage_blob(b"large bytes").unwrap_err().word, crate::files::STAGING_NOT_WRITTEN, "{name}");
        let blobs = dir.path().join("blobs");
        assert_eq!(std::fs::read_dir(&blobs).unwrap().count(), 0, "{name}: no temporary file, no file");
        commit(&mut w, put("b", "1"));
        drop((store, w));
        let (store, _w) = open(Arc::new(FolderFiles::new(dir.path())), fk, BUILD).unwrap();
        assert_eq!(value(&store.snapshot(), "b").as_deref(), Some("1"), "{name}");
    }
}

/// Old-fix property ST15, its last check: bytes sealed whole under this blob's own piece number,
/// whose plain text is not the bytes of its hash, read as `store.damaged` and give nothing.
#[test]
fn st15_bytes_sealed_under_a_blob_s_own_number_that_are_not_its_bytes_read_as_damaged() {
    for d in disks() {
        let dir = tempfile::tempdir().unwrap();
        let fk = Arc::new(FileKey::generate());
        let (store, mut w) = d.open(dir.path(), &fk);
        let one = w.stage_blob(b"the bytes of one blob").unwrap();
        ops(&mut w, vec![Op::UseBlob { hash: one }]).unwrap();
        let sealed = fk.seal(crate::files::blob_piece(&one), b"other bytes, sealed rightly");
        std::fs::write(dir.path().join("blobs").join(one.to_hex()), sealed).unwrap();
        assert_eq!(store.blob(&one).unwrap_err().word, words::DAMAGED, "{}", d.name);
    }
}

/// The take-back of staged bytes after a commit that failed removes nothing from a stopped store. A commit whose
/// record reached the journal and whose flush failed is read back at the next open, and its row then uses the
/// bytes: bytes taken back in between would be gone under a durable row. Whatever write of the commit the files
/// refuse, a row that stands after the reopen has its bytes.
#[test]
fn bytes_staged_for_a_commit_whose_write_failed_are_not_taken_back_from_a_stopped_store() {
    let mut replayed = 0;
    for n in 1..=3 {
        let dir = tempfile::tempdir().unwrap();
        let fk = Arc::new(FileKey::generate());
        let files = Arc::new(RefusingFiles::new(dir.path()));
        let (store, mut w) = Store::open_on(files.clone(), fk.clone(), BUILD).unwrap();
        commit(&mut w, put("a", "1"));
        let hash = w.stage_blob(b"large bytes of the row").unwrap();
        let d = draft("r", "one");
        let put_row = Op::Put { key: d.key.clone(), row: Row::new(d.kind, d.place, stamp(), d.body) };
        files.refuse_in(n);
        if ops(&mut w, vec![put_row, Op::UseBlobFor { key: key("r"), hash }]).is_ok() {
            continue;
        }
        assert_eq!(w.unstage_blob(&hash).unwrap_err().word, words::STOPPED, "write {n}: a stopped store takes nothing back");
        drop((store, w));
        let (store, _w) = Store::open(dir.path(), fk, BUILD).unwrap();
        if value(&store.snapshot(), "r").is_some() {
            replayed += 1;
            assert_eq!(store.blob(&hash).unwrap().as_deref(), Some(&b"large bytes of the row"[..]), "write {n}: the row stands and so do its bytes");
        }
    }
    assert!(replayed > 0, "one refused write must leave a record that the next open reads back");
}
