//! The large files the list names, through a close and an open and beside a move (the hold of the hand check on
//! `a-program-names-the-tier-of-a-thing`): an entry of the head whose files are gone is no copy, a staged file goes
//! only beside a copy that reads good, and a read that meets a file's first move finds its bytes.

use super::*;
use crate::files::{BLOB_FOLDER, FolderFiles};
use crate::step_files::{StepFiles, StopAfter};
use crate::tests::{BUILD, key, put, stamp};
use crate::{Batch, Change, CopyPacking, CopyPair, CopyPlace, Op, PackCodec, Store, WriteHandle};
use core_rows::scope::Moment;
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// The longest a thread of a test waits for the other.
const WAIT: Duration = Duration::from_secs(120);

fn large() -> Vec<u8> {
    b"LARGE-BYTES-OF-A-FILE".repeat(4096)
}

/// One copy in the folder, packed in pieces: where a move puts a large file.
fn cool() -> CopyPair {
    let packing = CopyPacking::new(PackCodec::Zstd, 9, 1 << 20, false);
    CopyPair {
        packing: packing.expect("a packing the Store keeps a copy as"),
        place: CopyPlace::Folder,
    }
}

/// The row `name` with `bytes` as its large file: staged, then bound by the commit that puts the row.
fn file(w: &mut WriteHandle, name: &str, bytes: &[u8]) -> BlobHash {
    let hash = w.stage_blob(bytes).unwrap();
    let mut filed = Change::from_batch(put(name, "has a file"), &stamp());
    let used = Op::UseBlobFor {
        key: key(name),
        hash,
    };
    filed.ops.push(used);
    w.apply(filed).unwrap();
    hash
}

/// The name on the disk of the first copy the journal's head names for the large file `hash`.
fn listed_copy(dir: &Path, fk: &FileKey, hash: &BlobHash) -> String {
    let journal = std::fs::read(dir.join(JOURNAL_FILE)).unwrap();
    let Frame::Whole { sealed, .. } = frame_at(&journal, 0) else {
        panic!("the head of the journal is whole");
    };
    let head = paged::ListHead::read(&fk.open(0, sealed).unwrap()).unwrap();
    let entry = head.large.iter().find(|large| large.hash == hash.0);
    let copy = entry.and_then(|entry| entry.copies.first());
    let file = copy.and_then(|copy| copy.file);
    file.expect("the head names a copy in the folder").on_disk()
}

/// Finding 1 of the hold. A removal of a listed large file is in no head until the next one is written, so an open
/// may read a head that names an entry whose files are gone. Filed again meanwhile, the bytes lie as they were
/// staged, and that file is their one copy: the open's sweep must not take the entry for a copy of them.
#[test]
fn a_large_file_deleted_and_filed_again_before_a_new_head_keeps_its_bytes_across_an_open() {
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    let bytes = large();
    let (store, mut w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
    // Filed and moved: the head on the disk names the file of pieces.
    let hash = file(&mut w, "film", &bytes);
    w.move_large(&hash, &[cool()], Moment(2)).unwrap();
    assert!(store.large_kept(&hash).unwrap().listed);
    // Its row is deleted by an ordinary commit: the file of pieces goes, and the head on the disk names it still.
    let delete = Batch::new().delete(key("film"));
    w.apply(Change::from_batch(delete, &stamp())).unwrap();
    assert_eq!(store.blob_uses(&hash), 0);
    // The same bytes are filed again, staged anew, and the store closes before any head is written.
    assert_eq!(file(&mut w, "film", &bytes), hash);
    let staged = dir.path().join(BLOB_FOLDER).join(hash.to_hex());
    assert!(staged.exists());
    drop((store, w));

    // The open: the entry whose files are gone leaves the list, the staged file stays, the bytes read whole.
    let (store, mut w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
    assert!(staged.exists(), "the sweep took the one copy of the bytes");
    assert_eq!(store.blob(&hash).unwrap().as_deref(), Some(&bytes[..]));
    assert!(!store.large_kept(&hash).unwrap().listed);
    // Filed once more, and through one more open: still whole.
    assert_eq!(file(&mut w, "the film again", &bytes), hash);
    assert_eq!(store.blob(&hash).unwrap().as_deref(), Some(&bytes[..]));
    drop((store, w));
    let (store, _w) = Store::open(dir.path(), fk, BUILD).unwrap();
    assert_eq!(store.blob(&hash).unwrap().as_deref(), Some(&bytes[..]));
}

/// The sweep's rule for a file that lies as it was staged beside an entry of the list, while a row uses it: it is
/// spare only where a listed copy is there and reads good. Where that cannot be read, nothing of the file goes.
#[test]
fn a_staged_file_beside_a_listed_copy_goes_only_where_that_copy_reads_good() {
    for damaged in [false, true] {
        let fk = Arc::new(FileKey::generate());
        let dir = tempfile::tempdir().unwrap();
        let bytes = large();
        // A first move cut after its switch: the head names the copy, and the staged file lies beside it.
        let files = Arc::new(StepFiles::new(dir.path()));
        let (store, mut w) = Store::open_on(files, fk.clone(), BUILD).unwrap();
        let hash = file(&mut w, "film", &bytes);
        w.compact().unwrap();
        assert!(w.stop_after_compaction_step(6));
        let stopped = w.move_large(&hash, &[cool()], Moment(2));
        assert!(stopped.is_err(), "damaged: {damaged}: {stopped:?}");
        drop((store, w));
        let staged = dir.path().join(BLOB_FOLDER).join(hash.to_hex());
        let copy = dir.path().join(listed_copy(dir.path(), &fk, &hash));
        assert!(staged.exists() && copy.exists(), "damaged: {damaged}");
        if damaged {
            let whole = std::fs::read(&copy).unwrap();
            std::fs::write(&copy, &whole[..whole.len() - 1]).unwrap();
        }

        let (store, _w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
        assert_eq!(staged.exists(), damaged, "damaged: {damaged}");
        assert!(copy.exists(), "damaged: {damaged}");
        let read = store.blob(&hash).unwrap();
        assert!(read.as_deref() == Some(&bytes[..]), "damaged: {damaged}");
    }
}

/// The folder's files with one stop for a test: once armed, the next read of the file `at` tells the test that it
/// is about to be made, and waits until the test lets it go on.
struct HeldRead {
    folder: FolderFiles,
    at: String,
    stop: Mutex<Option<(Sender<()>, Receiver<()>)>>,
}

impl StoreFiles for HeldRead {
    fn read(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        let stop = if name == self.at {
            hold(&self.stop).take()
        } else {
            None
        };
        if let Some((met, go_on)) = stop {
            met.send(()).expect("the test waits for the read");
            go_on
                .recv_timeout(WAIT)
                .expect("the test lets the read go on");
        }
        self.folder.read(name)
    }
    fn read_at(&self, name: &str, from: u64, len: usize) -> std::io::Result<Option<Vec<u8>>> {
        self.folder.read_at(name, from, len)
    }
    fn len_of(&self, name: &str) -> std::io::Result<Option<u64>> {
        self.folder.len_of(name)
    }
    fn exists(&self, name: &str) -> std::io::Result<bool> {
        self.folder.exists(name)
    }
    fn list(&self, under: &str) -> std::io::Result<Vec<String>> {
        self.folder.list(under)
    }
    fn make_folder(&self, under: &str) -> std::io::Result<()> {
        self.folder.make_folder(under)
    }
    fn write_new(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        self.folder.write_new(name, bytes)
    }
    fn append(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        self.folder.append(name, bytes)
    }
    fn flush(&self, name: &str) -> std::io::Result<()> {
        self.folder.flush(name)
    }
    fn cut(&self, name: &str, len: u64) -> std::io::Result<()> {
        self.folder.cut(name, len)
    }
    fn rename(&self, from: &str, to: &str) -> std::io::Result<()> {
        self.folder.rename(from, to)
    }
    fn remove(&self, name: &str) -> std::io::Result<()> {
        self.folder.remove(name)
    }
    fn flush_folder(&self, under: &str) -> std::io::Result<()> {
        self.folder.flush_folder(under)
    }
    fn list_folders(&self, under: &str) -> std::io::Result<Vec<String>> {
        self.folder.list_folders(under)
    }
    fn remove_tree(&self, under: &str) -> std::io::Result<()> {
        self.folder.remove_tree(under)
    }
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, Refusal> {
        self.folder.lock_writer()
    }
    fn lock_writer_beside_another(&self) -> Result<LockTaken, Refusal> {
        self.folder.lock_writer_beside_another()
    }
    fn folder(&self) -> Option<&Path> {
        self.folder.folder()
    }
}

/// Finding 3 of the hold. HOW the move's switch is put between the look and the read: the store stands on files
/// that hold the read of the staged file ([`HeldRead`]). A read on a second thread has looked at the list (the file
/// is not listed) and is held there; this thread makes the file's first move, its switch and the removal of the
/// staged file, and then lets the read go on. It meets "not there", and must look at the list once more.
#[test]
fn a_read_that_meets_a_files_first_move_finds_its_bytes() {
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    let bytes = large();
    let hash = BlobHash::of(&bytes);
    let files = Arc::new(HeldRead {
        folder: FolderFiles::new(dir.path()),
        at: format!("{BLOB_FOLDER}/{}", hash.to_hex()),
        stop: Mutex::new(None),
    });
    let (store, mut w) = Store::open_on(files.clone(), fk, BUILD).unwrap();
    assert_eq!(file(&mut w, "film", &bytes), hash);
    w.compact().unwrap();
    assert!(!store.large_kept(&hash).unwrap().listed);

    let (met, at_the_read) = channel();
    let (go_on, moved) = channel();
    *hold(&files.stop) = Some((met, moved));
    let read = std::thread::scope(|scope| {
        let reader = scope.spawn(|| store.blob(&hash));
        let met = at_the_read.recv_timeout(WAIT);
        met.expect("the read looked at the list and reached the staged file");
        let moved = w.move_large(&hash, &[cool()], Moment(2));
        go_on.send(()).expect("the read waits");
        moved.expect("the file's first move");
        reader.join().expect("the read ended")
    });
    assert!(store.large_kept(&hash).unwrap().listed);
    assert!(!dir.path().join(BLOB_FOLDER).join(hash.to_hex()).exists());
    assert_eq!(read.unwrap().as_deref(), Some(&bytes[..]));
}
