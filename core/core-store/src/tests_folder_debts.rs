//! Need G38, the debts of a materialized folder (the outside reading of run 2): every debt is on
//! disk before the act that makes it, so a crash, a failed removal or a reopen never forgets one;
//! a folder's save holds its staged bytes apart from any act's own hold; a file is hashed and
//! removed through one opened handle; every name the disk gives is reached; laid bytes are the
//! owner's alone.

use crate::tests::*;
use crate::tests_folder::{id, lease, put_op, source};
use crate::*;
use core_secret::FileKey;
use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// The store's files with faults a proof arms: flushes of the folder of folders that fail, removals
/// of large bytes that fail, tree removals that fail, and a holder's swap made at the moment the
/// Store has hashed a file and not yet removed it.
#[derive(Default)]
struct FaultFiles {
    inner: Option<FolderFiles>,
    flushes_of_folders_failing: AtomicU32,
    blob_removals_fail: AtomicBool,
    tree_removals_fail: AtomicBool,
    mark_removals_fail: AtomicBool,
    /// The folder (under the store) whose `a.txt` the holder moves to `moved.txt` and replaces
    /// with its own new bytes, once, right after the Store hashed it.
    swap_after_hash: Mutex<Option<PathBuf>>,
}

impl FaultFiles {
    fn on(dir: &Path) -> Arc<FaultFiles> {
        Arc::new(FaultFiles { inner: Some(FolderFiles::new(dir)), ..FaultFiles::default() })
    }
    fn inner(&self) -> &FolderFiles {
        self.inner.as_ref().expect("made on a folder")
    }
    fn swap(&self) {
        if let Some(root) = self.swap_after_hash.lock().unwrap().take() {
            std::fs::rename(root.join("a.txt"), root.join("moved.txt")).unwrap();
            std::fs::write(root.join("a.txt"), b"the holder's own new bytes").unwrap();
        }
    }
}

impl StoreFiles for FaultFiles {
    fn read(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        self.inner().read(name)
    }
    fn exists(&self, name: &str) -> io::Result<bool> {
        self.inner().exists(name)
    }
    fn list(&self, under: &str) -> io::Result<Vec<String>> {
        self.inner().list(under)
    }
    fn make_folder(&self, under: &str) -> io::Result<()> {
        self.inner().make_folder(under)
    }
    fn write_new(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.inner().write_new(name, bytes)
    }
    fn append(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.inner().append(name, bytes)
    }
    fn flush(&self, name: &str) -> io::Result<()> {
        self.inner().flush(name)
    }
    fn cut(&self, name: &str, len: u64) -> io::Result<()> {
        self.inner().cut(name, len)
    }
    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        self.inner().rename(from, to)
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        if name.ends_with(".owed") && self.mark_removals_fail.load(Ordering::SeqCst) {
            return Err(io::Error::other("a removal that fails"));
        }
        if name.starts_with("blobs/") && self.blob_removals_fail.load(Ordering::SeqCst) {
            return Err(io::Error::other("a removal that fails"));
        }
        self.inner().remove(name)
    }
    fn flush_folder(&self, under: &str) -> io::Result<()> {
        if under == "folders" && self.flushes_of_folders_failing.load(Ordering::SeqCst) > 0 {
            self.flushes_of_folders_failing.fetch_sub(1, Ordering::SeqCst);
            return Err(io::Error::other("a flush that fails"));
        }
        self.inner().flush_folder(under)
    }
    fn list_folders(&self, under: &str) -> io::Result<Vec<String>> {
        self.inner().list_folders(under)
    }
    fn remove_tree(&self, under: &str) -> io::Result<()> {
        if self.tree_removals_fail.load(Ordering::SeqCst) {
            return Err(io::Error::other("a removal that fails"));
        }
        self.inner().remove_tree(under)
    }
    fn read_beneath(&self, under: &str, name: &Path) -> io::Result<Option<Vec<u8>>> {
        self.inner().read_beneath(under, name)
    }
    fn hash_beneath(&self, under: &str, name: &Path) -> io::Result<Option<BlobHash>> {
        self.inner().hash_beneath(under, name)
    }
    fn walk_beneath(&self, under: &str) -> io::Result<Vec<PathBuf>> {
        self.inner().walk_beneath(under)
    }
    fn remove_beneath_if(&self, under: &str, name: &Path, erased: &dyn Fn(Option<&BlobHash>) -> bool) -> io::Result<bool> {
        // The holder's swap lands after the Store's hash and before its removal: inside the one act.
        self.inner().remove_beneath_if(under, name, &|hash| {
            let answer = erased(hash);
            self.swap();
            answer
        })
    }
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, core_base::register::Refusal> {
        self.inner().lock_writer()
    }
    fn folder(&self) -> Option<&Path> {
        self.inner().folder()
    }
}

fn open_faulty(dir: &Path, fk: &Arc<FileKey>) -> (Arc<FaultFiles>, Store, WriteHandle) {
    let files = FaultFiles::on(dir);
    let (store, w) = Store::open_on(files.clone(), fk.clone(), BUILD).unwrap();
    (files, store, w)
}

/// A store with the folder of `area` laid from `src-a` (`a.txt`, `bytes of a`).
fn laid(w: &mut WriteHandle) -> (FolderLease, PathBuf, FolderEntry) {
    let a = source(w, "src-a", "a.txt", b"bytes of a");
    ops(w, vec![put_op("area")]).unwrap();
    let l = lease("area", "machine-1", "try-1");
    w.materialize_folder(&id("machine-1"), &l, std::slice::from_ref(&a)).unwrap();
    let place = w.folder_place(&l).unwrap();
    (l, place, a)
}

/// The promise of the erase across a crash: the debt of an erase (the row and its bytes) is on
/// disk before the delete lands, so a crash right after the record is durable, before any folder
/// was reached, leaves it owed; the next open reaches a copy of the erased bytes that no manifest
/// ever named, and the proof of the erase waits for it.
#[test]
fn g38_a_crash_after_the_delete_lands_keeps_the_erase_owed() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let place;
    {
        let (_store, mut w) = Store::open_on(Arc::new(StepFiles::new(Some(dir.path()))), fk.clone(), BUILD).unwrap();
        let _a = source(&mut w, "src-a", "a.txt", b"erased-bytes-0002");
        let b = source(&mut w, "src-b", "b.txt", b"bytes of b");
        ops(&mut w, vec![put_op("area")]).unwrap();
        let l = lease("area", "machine-1", "try-1");
        w.materialize_folder(&id("machine-1"), &l, &[b]).unwrap();
        place = w.folder_place(&l).unwrap();
        // The holder holds the bytes of `src-a` under a name no manifest gives.
        std::fs::write(place.join("held-copy.txt"), b"erased-bytes-0002").unwrap();
        let synced = CommitStep::ALL.iter().position(|s| *s == CommitStep::Synced).unwrap() + 1;
        assert!(w.stop_after_step(synced));
        assert!(ops(&mut w, vec![Op::Delete { key: key("src-a") }]).is_err(), "the crash point after the record is durable");
        assert!(place.join("held-copy.txt").exists(), "the crash came before any folder was reached");
    }
    let (store, w) = JOURNAL.open(dir.path(), &fk);
    assert!(store.snapshot().get(&key("src-a")).is_none(), "the delete landed");
    assert!(!place.join("held-copy.txt").exists(), "the open reached the copy the crash left");
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap(), vec![]);
    assert!(place.join("b.txt").exists());
}

/// The promise of the proof after a failed reach and a reopen: while a copy of the erased bytes
/// stays, the proof of the erase of THAT row names it, across the reopen, and the proof of an
/// unrelated row does not.
#[test]
fn g38_a_failed_reach_stays_owed_across_a_reopen_for_its_own_row_only() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let place;
    {
        let (_files, _store, mut w) = crate::tests_folder::open_cut(dir.path(), &fk, false);
        let _a = source(&mut w, "src-a", "a.txt", b"erased-bytes-0003");
        let b = source(&mut w, "src-b", "b.txt", b"bytes of b");
        ops(&mut w, vec![put_op("area")]).unwrap();
        let l = lease("area", "machine-1", "try-1");
        w.materialize_folder(&id("machine-1"), &l, &[b]).unwrap();
        place = w.folder_place(&l).unwrap();
        std::fs::write(place.join("held-copy.txt"), b"erased-bytes-0003").unwrap();
        _files.cut.store(true, Ordering::SeqCst);
        ops(&mut w, vec![Op::Delete { key: key("src-a") }]).unwrap();
        assert_eq!(w.folder_copies_of(&key("src-a")).unwrap().len(), 1);
    }
    let (files, _store, mut w) = crate::tests_folder::open_cut(dir.path(), &fk, true);
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap().len(), 1, "the reopen still owes the copy");
    assert_eq!(w.folder_copies_of(&key("src-b")).unwrap().len(), 1, "src-b's proof names its own laid file only");
    files.cut.store(false, Ordering::SeqCst);
    w.finish_owed_folders().unwrap();
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap(), vec![]);
    assert!(!place.join("held-copy.txt").exists());
    assert!(!dir.path().join("folders").join("erase-debt").exists(), "a debt paid is gone from the disk");
}

/// The promise of an ended lease whose bytes could not go: the tree still on disk is a carrier,
/// so the proof of an erase of its source waits for its removal.
#[test]
fn g38_a_tree_whose_removal_failed_still_counts_as_a_carrier() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (files, _store, mut w) = open_faulty(dir.path(), &fk);
    let (l, place, _a) = laid(&mut w);
    files.tree_removals_fail.store(true, Ordering::SeqCst);
    assert!(w.revoke_folder(&l, FolderEnd::Drop).unwrap().cleanup_owed.is_some());
    assert!(place.join("a.txt").exists());
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap(), vec![(l.clone(), "a.txt".to_string())], "the owed tree is a carrier");
    files.tree_removals_fail.store(false, Ordering::SeqCst);
    w.finish_owed_folders().unwrap();
    assert!(!place.exists());
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap(), vec![]);
}

/// The door of an end whose mark was not made durable: the revoke refuses, the lease stands, and
/// no later tick destroys the folder of a lease that still stands, even when the mark could not
/// be taken back at once.
#[test]
fn g38_an_end_whose_mark_was_not_flushed_keeps_the_lease() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (files, _store, mut w) = open_faulty(dir.path(), &fk);
    let (l, place, _a) = laid(&mut w);
    std::fs::write(place.join("unsaved.txt"), b"unsaved").unwrap();
    files.flushes_of_folders_failing.store(1, Ordering::SeqCst);
    files.mark_removals_fail.store(true, Ordering::SeqCst);
    assert!(w.revoke_folder(&l, FolderEnd::Salvage).is_err(), "the end's mark was not durable");
    assert!(dir.path().join("folders").join(format!("{}.owed", l.id().to_hex())).exists(), "the mark could not be taken back");
    files.mark_removals_fail.store(false, Ordering::SeqCst);
    w.finish_owed_folders().unwrap();
    assert!(place.join("unsaved.txt").exists(), "a tick destroyed a folder whose lease stands");
    assert_eq!(w.collect_folder(&l).unwrap().staged.len(), 1);
    assert!(w.revoke_folder(&l, FolderEnd::Salvage).unwrap().cleanup_owed.is_none());
}

/// The door between holders: an act's own hold on bytes a folder's save also staged is not taken
/// back by an erase of those bytes; the act binds them after the erase.
#[test]
fn g38_an_erase_takes_back_only_the_folder_saves_hold() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    let (l, place, _a) = laid(&mut w);
    let _n = source(&mut w, "src-n", "n.txt", b"bytes both hold");
    std::fs::write(place.join("new.txt"), b"bytes both hold").unwrap();
    let act_hold = w.stage_blob_until_taken_back(b"bytes both hold").unwrap();
    assert_eq!(w.collect_folder(&l).unwrap().staged.len(), 1);
    ops(&mut w, vec![Op::Delete { key: key("src-n") }]).unwrap();
    assert!(!place.join("new.txt").exists(), "the erase reached the folder");
    ops(&mut w, vec![put_op("act-row"), Op::UseBlobFor { key: key("act-row"), hash: act_hold }])
        .expect("the act's own hold stands after the erase took the save's hold");
}

/// The door of a removal of erased staged bytes that fails: the save's staging is refused to a
/// commit at once, whatever is left on disk, and the removal stays owed until it is done.
#[test]
fn g38_a_failed_removal_of_an_erased_staging_stays_owed() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (files, _store, mut w) = open_faulty(dir.path(), &fk);
    let (l, place, _a) = laid(&mut w);
    let n = source(&mut w, "src-n", "n.txt", b"erased-bytes-0004");
    std::fs::write(place.join("saved.txt"), b"erased-bytes-0004").unwrap();
    assert_eq!(w.collect_folder(&l).unwrap().staged.len(), 1);
    files.blob_removals_fail.store(true, Ordering::SeqCst);
    ops(&mut w, vec![Op::Delete { key: key("src-n") }]).unwrap();
    assert!(!place.join("saved.txt").exists(), "the folders were reached all the same");
    let late = ops(&mut w, vec![Op::UseBlobFor { key: key("area"), hash: n.hash }]);
    assert!(late.is_err(), "a save's staging of erased bytes binds after a failed removal: {late:?}");
    let blob = dir.path().join("blobs").join(n.hash.to_hex());
    assert!(blob.exists());
    files.blob_removals_fail.store(false, Ordering::SeqCst);
    w.finish_owed_folders().unwrap();
    assert!(!blob.exists(), "the owed removal was done at the tick");
}

/// The promise over names the disk gives that are not UTF-8: a copy of erased bytes under such a
/// name is a carrier, the erase removes it, and a save that cannot name it refuses, never saves
/// without it.
#[test]
fn g38_a_name_that_is_not_utf8_is_reached_and_never_saved_unsaid() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    let (l, place, _a) = laid(&mut w);
    let odd = place.join(OsStr::from_bytes(b"copy-\xff.txt"));
    std::fs::write(&odd, b"bytes of a").unwrap();
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap().len(), 2, "the copy under a name that is not UTF-8 is a carrier");
    assert_eq!(w.collect_folder(&l).unwrap_err().word, folder_words::PATH_ESCAPES, "a save that cannot name a file refuses");
    ops(&mut w, vec![Op::Delete { key: key("src-a") }]).unwrap();
    assert!(!odd.exists(), "the erase reached the name that is not UTF-8");
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap(), vec![]);
}

/// The door of one handle: the file the erase hashed is the file it removes; a holder that swaps
/// its own new bytes in at the name between the hash and the removal keeps them, and the moved
/// erased bytes are found by the next tick.
#[test]
fn g38_the_erase_removes_the_very_file_it_hashed() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (files, _store, mut w) = open_faulty(dir.path(), &fk);
    let (l, place, _a) = laid(&mut w);
    std::fs::copy(place.join("a.txt"), place.join("b-copy.txt")).unwrap();
    let _ = l;
    *files.swap_after_hash.lock().unwrap() = Some(place.clone());
    let _ = ops(&mut w, vec![Op::Delete { key: key("src-a") }]);
    assert_eq!(std::fs::read(place.join("a.txt")).unwrap(), b"the holder's own new bytes", "the holder's new file was removed");
    let _ = w.finish_owed_folders();
    assert!(!any_file_holds(&place, b"bytes of a"), "the moved erased bytes stay");
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap(), vec![]);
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
        assert!(!matches!(files.hash_beneath("under", Path::new(name)), Ok(Some(_))), "{name:?}");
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
    assert_eq!(w.collect_folder(&l).unwrap_err().word, folder_words::FILE_TOO_LARGE);
    assert!(!dir.path().join("blobs").join(BlobHash::of(b"staged then refused").to_hex()).exists(), "a refused save left a staging");
}

/// The door of the walk's bound: a tree deeper than a walk goes is not taken as reached; the proof
/// of an erase refuses rather than answer "no copy".
#[test]
fn g38_a_tree_over_the_walks_bound_proves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    let (_l, place, _a) = laid(&mut w);
    let mut deep = place.clone();
    for _ in 0..(crate::files::FOLDER_WALK_DEPTH + 2) {
        deep.push("d");
    }
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(deep.join("copy.txt"), b"bytes of a").unwrap();
    assert!(w.folder_copies_of(&key("src-a")).is_err(), "a walk cut at its bound proved no copy");
}

/// The door of a save made while an erase is still owed: it may stage the copy the failed reach
/// left, but no commit binds those erased bytes from it, before or after the debt is paid.
#[test]
fn g38_a_save_made_while_an_erase_is_owed_binds_nothing_erased() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (files, _store, mut w) = crate::tests_folder::open_cut(dir.path(), &fk, false);
    let (l, place, a) = laid(&mut w);
    std::fs::copy(place.join("a.txt"), place.join("copy.txt")).unwrap();
    files.cut.store(true, Ordering::SeqCst);
    ops(&mut w, vec![Op::Delete { key: key("src-a") }]).unwrap();
    assert!(place.join("copy.txt").exists(), "the reach was cut");
    let saved = w.collect_folder(&l).unwrap();
    assert!(saved.staged.iter().any(|e| e.hash == a.hash), "the save staged the copy the cut left");
    let late = ops(&mut w, vec![Op::UseBlobFor { key: key("area"), hash: a.hash }]);
    assert!(late.is_err(), "erased bytes bound from a save made while the erase is owed: {late:?}");
    files.cut.store(false, Ordering::SeqCst);
    w.finish_owed_folders().unwrap();
    let later = ops(&mut w, vec![Op::UseBlobFor { key: key("area"), hash: a.hash }]);
    assert!(later.is_err(), "erased bytes bound once the debt was paid: {later:?}");
}
