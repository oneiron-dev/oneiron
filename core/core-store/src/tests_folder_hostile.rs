//! Need G38 against a hostile holder: every size, kind and parent folder a holder leaves in its
//! folder is read at the moment of the act, a failed cleanup never loses a staged delta, and an
//! erase reaches copies in every folder and staged bytes.

use crate::tests::*;
use crate::tests_folder::{CutFiles, id, lease, open_cut, put_op, source};
use crate::*;
use core_secret::FileKey;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

/// A holder's move, made once between the Store's list of a folder and its first act on a file.
#[derive(Clone, Copy, Debug)]
enum Move {
    FileToLink,
    FileToFifo,
    FileToHugeSparseFile,
    ParentToLink,
}

/// The store's files, with the holder's move made at the first act on a file of a folder.
struct HostileFiles {
    inner: FolderFiles,
    store: PathBuf,
    outside: PathBuf,
    pending: Mutex<Option<Move>>,
}

impl HostileFiles {
    fn act(&self, under: &str) {
        let Some(m) = self.pending.lock().unwrap().take() else { return };
        let root = self.store.join(under);
        let file = root.join("src/a.txt");
        match m {
            Move::FileToLink => {
                std::fs::remove_file(&file).unwrap();
                std::os::unix::fs::symlink(self.outside.join("src/a.txt"), &file).unwrap();
            }
            #[cfg(not(target_vendor = "apple"))]
            Move::FileToFifo => {
                std::fs::remove_file(&file).unwrap();
                rustix::fs::mknodat(rustix::fs::CWD, &file, rustix::fs::FileType::Fifo, rustix::fs::Mode::from_raw_mode(0o600), 0).unwrap();
            }
            // rustix gives no mknodat on Apple targets: there this move is not made.
            #[cfg(target_vendor = "apple")]
            Move::FileToFifo => {}
            Move::FileToHugeSparseFile => {
                std::fs::remove_file(&file).unwrap();
                std::fs::File::create(&file).unwrap().set_len(FOLDER_FILE_MOST + 1).unwrap();
            }
            Move::ParentToLink => {
                std::fs::rename(root.join("src"), root.join("src.moved")).unwrap();
                std::os::unix::fs::symlink(self.outside.join("src"), root.join("src")).unwrap();
            }
        }
    }
}

impl StoreFiles for HostileFiles {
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
        // An act on a file inside a folder (`folders/<id>/...`), by whichever call it comes.
        if let ["folders", folder, _, ..] = name.split('/').collect::<Vec<_>>()[..] {
            self.act(&format!("folders/{folder}"));
        }
        self.inner.remove(name)
    }
    fn flush_folder(&self, under: &str) -> io::Result<()> {
        self.inner.flush_folder(under)
    }
    fn list_folders(&self, under: &str) -> io::Result<Vec<String>> {
        self.inner.list_folders(under)
    }
    fn remove_tree(&self, under: &str) -> io::Result<()> {
        self.inner.remove_tree(under)
    }
    fn read_beneath(&self, under: &str, name: &Path) -> io::Result<Option<Vec<u8>>> {
        self.act(under);
        self.inner.read_beneath(under, name)
    }
    fn hash_beneath(&self, under: &str, name: &Path) -> io::Result<Option<BlobHash>> {
        self.act(under);
        self.inner.hash_beneath(under, name)
    }
    fn walk_beneath(&self, under: &str) -> io::Result<Vec<PathBuf>> {
        self.inner.walk_beneath(under)
    }
    fn remove_beneath_if(&self, under: &str, name: &Path, erased: &dyn Fn(Option<&BlobHash>) -> bool) -> io::Result<bool> {
        self.act(under);
        self.inner.remove_beneath_if(under, name, erased)
    }
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, core_base::register::Refusal> {
        self.inner.lock_writer()
    }
    fn folder(&self) -> Option<&Path> {
        self.inner.folder()
    }
}

/// A store whose folder `area` holds `src/a.txt` laid from the row `src-a`, beside an outside
/// folder that holds a file of the same path and bytes the holder may link to.
fn hostile_store(dir: &Path, outside: &Path) -> (Arc<HostileFiles>, Store, WriteHandle, FolderLease) {
    std::fs::create_dir_all(outside.join("src")).unwrap();
    std::fs::write(outside.join("src/a.txt"), b"outside-bytes-0001").unwrap();
    let files = Arc::new(HostileFiles { inner: FolderFiles::new(dir), store: dir.to_path_buf(), outside: outside.to_path_buf(), pending: Mutex::new(None) });
    let fk = Arc::new(FileKey::generate());
    let (store, mut w) = Store::open_on(files.clone(), fk, BUILD).unwrap();
    let a = source(&mut w, "src-a", "src/a.txt", b"bytes of a");
    ops(&mut w, vec![put_op("area")]).unwrap();
    let l = lease("area", "machine-1", "try-1");
    w.materialize_folder(&id("machine-1"), &l, &[a]).unwrap();
    (files, store, w, l)
}

/// The property over a holder's moves between the Store's list and its act: whatever the holder
/// swaps in (a link to a file outside, a FIFO, a file over the bound of a read, a link in place of
/// a parent folder), a save never blocks, never reads or stages a byte from outside and never
/// reads a file over the bound; an erase never removes a file outside the folder, and once a tick
/// ran no byte of the erased row stays in the folder.
#[test]
fn g38_a_hostile_holders_move_between_list_and_act_is_caught_at_the_act() {
    for m in [Move::FileToLink, Move::FileToFifo, Move::FileToHugeSparseFile, Move::ParentToLink] {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let (files, _store, mut w, l) = hostile_store(dir.path(), outside.path());

        *files.pending.lock().unwrap() = Some(m);
        let saved = w.collect_folder(&l);
        assert!(files.pending.lock().unwrap().is_none(), "{m:?}: the move was made in the save");
        if let Move::FileToHugeSparseFile = m {
            assert_eq!(saved.unwrap_err().word, folder_words::FILE_TOO_LARGE, "a file over the bound is refused at its size, not read");
        } else {
            assert!(saved.unwrap().staged.iter().all(|e| e.hash != BlobHash::of(b"outside-bytes-0001")), "{m:?}: an outside byte was staged");
        }
        assert!(!dir.path().join("blobs").join(BlobHash::of(b"outside-bytes-0001").to_hex()).exists(), "{m:?}");

        // The same move again, now between the erase's list and its act.
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let (files, _store, mut w, l) = hostile_store(dir.path(), outside.path());
        *files.pending.lock().unwrap() = Some(m);
        ops(&mut w, vec![Op::Delete { key: key("src-a") }]).unwrap();
        assert!(files.pending.lock().unwrap().is_none(), "{m:?}: the move was made in the erase");
        assert_eq!(std::fs::read(outside.path().join("src/a.txt")).unwrap(), b"outside-bytes-0001", "{m:?}: a file outside was removed");
        w.finish_owed_folders().unwrap_or_else(|r| panic!("{m:?}: the tick after the move: {r:?}"));
        assert_eq!(w.folder_copies_of(&key("src-a")).unwrap(), vec![], "{m:?}: erased bytes stay in a folder");
        assert!(w.folder_leases().iter().all(|(_, entries)| entries.is_empty()), "{m:?}");
        let place = w.folder_place(&l).unwrap();
        for at in [place.join("src/a.txt"), place.join("src.moved/a.txt")] {
            // Only a plain file is read (a FIFO would block); a name that is gone is NotFound, no other error.
            match std::fs::symlink_metadata(&at) {
                Err(e) => assert_eq!(e.kind(), io::ErrorKind::NotFound, "{m:?}: {}", at.display()),
                Ok(seen) if seen.is_file() => assert_ne!(std::fs::read(&at).unwrap(), b"bytes of a", "{m:?}: {} still holds the erased bytes", at.display()),
                Ok(_) => {}
            }
        }
        assert_eq!(std::fs::read(outside.path().join("src/a.txt")).unwrap(), b"outside-bytes-0001", "{m:?}");
    }
}

/// The promise of Salvage: once its changes are staged and the lease ended, a cleanup that fails
/// (the host still holds the folder) answers the salvaged delta with the cleanup owed, never an
/// error that loses it; the next tick removes the bytes.
#[test]
fn g38_a_salvage_whose_cleanup_fails_keeps_its_staged_delta() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (files, _store, mut w): (Arc<CutFiles>, _, _) = open_cut(dir.path(), &fk, false);
    let a = source(&mut w, "src-a", "a.txt", b"bytes of a");
    ops(&mut w, vec![put_op("area")]).unwrap();
    let l = lease("area", "machine-1", "try-1");
    w.materialize_folder(&id("machine-1"), &l, &[a]).unwrap();
    let place = w.folder_place(&l).unwrap();
    std::fs::write(place.join("a.txt"), b"the holder's change").unwrap();

    files.cut.store(true, Ordering::SeqCst);
    let ended = w.revoke_folder(&l, FolderEnd::Salvage).unwrap();
    let changed = BlobHash::of(b"the holder's change");
    assert_eq!(ended.salvaged.staged.iter().map(|e| e.hash).collect::<Vec<_>>(), vec![changed]);
    assert!(ended.cleanup_owed.is_some());
    assert!(dir.path().join("blobs").join(changed.to_hex()).exists(), "the salvaged change is staged");
    assert_eq!(w.collect_folder(&l).unwrap_err().word, folder_words::NO_FOLDER, "the lease ended");

    files.cut.store(false, Ordering::SeqCst);
    w.finish_owed_folders().unwrap();
    assert!(!place.exists());
    ops(&mut w, vec![Op::UseBlobFor { key: key("area"), hash: changed }]).unwrap();
}

/// The promise of an erase: a whole copy of the erased bytes is removed from EVERY folder, also
/// one that never laid the row (a holder of two folders, or the host, put it there), and a staged
/// copy of them is taken back so no later commit binds them again.
#[test]
fn g38_an_erase_reaches_copies_in_every_folder_and_staged_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    let a = source(&mut w, "src-a", "a.txt", b"bytes of a");
    let b = source(&mut w, "src-b", "b.txt", b"bytes of b");
    let _c = source(&mut w, "src-c", "c.txt", b"bytes of c, laid nowhere");
    ops(&mut w, vec![put_op("area-1"), put_op("area-2")]).unwrap();
    let (l1, l2) = (lease("area-1", "machine-1", "try-1"), lease("area-2", "machine-1", "try-1"));
    w.materialize_folder(&id("machine-1"), &l1, &[a]).unwrap();
    w.materialize_folder(&id("machine-1"), &l2, &[b]).unwrap();
    let (p1, p2) = (w.folder_place(&l1).unwrap(), w.folder_place(&l2).unwrap());
    std::fs::write(p2.join("copy-of-a.txt"), b"bytes of a").unwrap();
    std::fs::write(p2.join("copy-of-c.txt"), b"bytes of c, laid nowhere").unwrap();
    std::fs::write(p1.join("saved-copy.txt"), b"bytes of a").unwrap();
    let saved = w.collect_folder(&l1).unwrap();
    assert_eq!(saved.staged.len(), 1);

    // A second name of the laid file (a hard link the holder made): the reach hashes it and removes it.
    std::fs::hard_link(p1.join("a.txt"), p1.join("0-second-name.txt")).unwrap();
    ops(&mut w, vec![Op::Delete { key: key("src-a") }, Op::Delete { key: key("src-c") }]).unwrap();
    assert!(!p1.join("0-second-name.txt").exists(), "a second name of erased bytes");
    assert!(!p2.join("copy-of-a.txt").exists() && !p2.join("copy-of-c.txt").exists(), "a copy in a folder that never laid the row");
    assert!(!p1.join("a.txt").exists() && !p1.join("saved-copy.txt").exists());
    assert_eq!(std::fs::read(p2.join("b.txt")).unwrap(), b"bytes of b");
    assert_eq!(w.folder_copies_of(&key("src-a")).unwrap(), vec![]);
    let late = ops(&mut w, vec![Op::UseBlobFor { key: key("area-1"), hash: saved.staged[0].hash }]);
    assert!(late.is_err(), "a save staged before the erase binds the erased bytes: {late:?}");
    assert!(!dir.path().join("blobs").join(saved.staged[0].hash.to_hex()).exists());
}

/// The door of the reach: a change that deletes a folder's row and puts it back leaves the row
/// standing, so its folder and the holder's unsaved changes stay.
#[test]
fn g38_a_row_deleted_and_put_back_in_one_change_keeps_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
    let a = source(&mut w, "src-a", "a.txt", b"bytes of a");
    ops(&mut w, vec![put_op("area")]).unwrap();
    let l = lease("area", "machine-1", "try-1");
    w.materialize_folder(&id("machine-1"), &l, &[a]).unwrap();
    std::fs::write(w.folder_place(&l).unwrap().join("new.txt"), b"unsaved").unwrap();
    ops(&mut w, vec![Op::Delete { key: key("area") }, put_op("area")]).unwrap();
    assert!(w.take_folders_ended().is_empty());
    assert_eq!(w.collect_folder(&l).unwrap().staged.len(), 1);
}
