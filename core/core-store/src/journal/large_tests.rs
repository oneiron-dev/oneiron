//! The large files the list names, through a close and an open and beside a move (the hold of the hand check on
//! `a-program-names-the-tier-of-a-thing`): an entry of the head whose files are gone is no copy, a staged file goes
//! only beside a copy that reads good, and a read that meets a file's first move finds its bytes.

use super::*;
use crate::files::{BLOB_FOLDER, FolderFiles};
use crate::step_files::{StepFiles, StopAfter};
use crate::tests::{BUILD, key, put, stamp};
use crate::{
    Batch, Change, CopyPacking, CopyPair, CopyPlace, Op, PackCodec, Store, View, WriteHandle,
};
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

/// Folder files wrapped with an invariant observer: every removal of a final file of pages
/// (`oneiron.pages.<hex>`, which holds every copy of a listed large file) MUST find that the head
/// currently on disk no longer names that file AND that the folder flush making that head durable
/// has already run.
struct CheckedOrderFiles {
    folder: FolderFiles,
    key: Arc<FileKey>,
    head_flushed: AtomicBool,
    checked_removals: AtomicU64,
}

impl CheckedOrderFiles {
    fn new(dir: &Path, key: Arc<FileKey>) -> CheckedOrderFiles {
        CheckedOrderFiles {
            folder: FolderFiles::new(dir),
            key,
            head_flushed: AtomicBool::new(true),
            checked_removals: AtomicU64::new(0),
        }
    }

    fn checked_removals(&self) -> u64 {
        self.checked_removals.load(Ordering::SeqCst)
    }

    fn disk_head(&self) -> Head {
        let bytes = self
            .folder
            .read(JOURNAL_FILE)
            .expect("read journal")
            .expect("journal exists");
        let Frame::Whole { sealed, .. } = frame_at(&bytes, 0) else {
            panic!("the head of the journal is not whole");
        };
        let plain = self.key.open(0, sealed).expect("the head opens");
        Head::read(&plain).expect("the head parses")
    }
}

impl StoreFiles for CheckedOrderFiles {
    fn read(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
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
        let res = self.folder.rename(from, to);
        if res.is_ok() && to == JOURNAL_FILE {
            self.head_flushed.store(false, Ordering::SeqCst);
        }
        res
    }
    fn remove(&self, name: &str) -> std::io::Result<()> {
        if FileName::of_file(name).is_some() {
            let head = self.disk_head();
            assert!(
                !head.names_pages(name),
                "a copy the head on disk still names ({name}) was removed before the head dropped it"
            );
            assert!(
                self.head_flushed.load(Ordering::SeqCst),
                "a copy ({name}) was removed before the head switch was flushed durably to the folder"
            );
            self.checked_removals.fetch_add(1, Ordering::SeqCst);
        }
        self.folder.remove(name)
    }
    fn flush_folder(&self, under: &str) -> std::io::Result<()> {
        let res = self.folder.flush_folder(under);
        if res.is_ok() && under.is_empty() {
            self.head_flushed.store(true, Ordering::SeqCst);
        }
        res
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

/// Requirement (b): a copy the head on the disk names is never removed — first a head that no
/// longer names it is durable, then its copies go. Verified on every `remove` syscall across a
/// move, an ordinary delete, an open's sweep, an erase and a scrub.
#[test]
fn a_copy_the_head_on_the_disk_names_is_never_removed() {
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    let files = Arc::new(CheckedOrderFiles::new(dir.path(), fk.clone()));
    let (store, mut w) = Store::open_on(files.clone(), fk.clone(), BUILD).unwrap();

    let b1 = b"LARGE-COPY-ORDER-ONE".repeat(512);
    let b2 = b"LARGE-COPY-ORDER-TWO".repeat(512);
    let b3 = b"LARGE-COPY-ORDER-THREE".repeat(512);
    let b4 = b"LARGE-COPY-ORDER-FOUR".repeat(512);
    let h1 = file(&mut w, "f1", &b1);
    let h2 = file(&mut w, "f2", &b2);
    let h3 = file(&mut w, "f3", &b3);
    let h4 = file(&mut w, "f4", &b4);

    let in_mem = CopyPair {
        packing: CopyPair::AS_STAGED.packing,
        place: CopyPlace::Memory,
    };

    // 1. Move replaces a listed copy with two copies (head switches durably before old copy goes).
    w.move_large(&h1, &[cool()], Moment(1)).unwrap();
    w.move_large(&h1, &[in_mem, cool(), CopyPair::AS_STAGED], Moment(2))
        .unwrap();
    assert_eq!(
        store.large_list_in_memory(),
        store.large_list_on_disk().unwrap()
    );

    // 2. Ordinary delete frees a listed large file (head drops it durably, then copies go).
    w.move_large(&h2, &[cool()], Moment(3)).unwrap();
    w.apply(Change::from_batch(Batch::new().delete(key("f2")), &stamp()))
        .unwrap();
    assert_eq!(
        store.large_list_in_memory(),
        store.large_list_on_disk().unwrap()
    );
    assert!(
        !store
            .large_list_on_disk()
            .unwrap()
            .unwrap()
            .iter()
            .any(|e| e.hash == h2)
    );

    // 3. Erase of a listed large file (delete + compact_erasing).
    w.move_large(&h3, &[cool()], Moment(4)).unwrap();
    let since = store.snapshot().seq();
    w.apply(Change::from_batch(Batch::new().delete(key("f3")), &stamp()))
        .unwrap();
    w.compact_erasing(since).unwrap();
    assert_eq!(
        store.large_list_in_memory(),
        store.large_list_on_disk().unwrap()
    );

    // 4. Scrub removing an unused listed large file held by an open staging at delete time.
    w.move_large(&h4, &[cool()], Moment(5)).unwrap();
    assert_eq!(w.stage_blob(&b4).unwrap(), h4);
    w.apply(Change::from_batch(Batch::new().delete(key("f4")), &stamp()))
        .unwrap();
    assert!(
        store
            .large_list_on_disk()
            .unwrap()
            .unwrap()
            .iter()
            .any(|e| e.hash == h4),
        "held staging keeps the listed entry until scrub"
    );
    w.scrub().unwrap();
    assert_eq!(
        store.large_list_in_memory(),
        store.large_list_on_disk().unwrap()
    );
    assert!(
        !store
            .large_list_on_disk()
            .unwrap()
            .unwrap()
            .iter()
            .any(|e| e.hash == h4)
    );
    let removals_before_sweep = files.checked_removals();
    assert!(
        removals_before_sweep >= 4,
        "expected >= 4 checked removals, got {removals_before_sweep}"
    );
    drop((store, w));

    // 5. Open's sweep: a delete stopped at step 5 (Synced, before BlobsFreed) leaves the copy and
    // head intact at the stop, then the next open's sweep switches the head durably before removing.
    let step_files = Arc::new(StepFiles::new(dir.path()));
    let (store, mut w) = Store::open_on(step_files, fk.clone(), BUILD).unwrap();
    assert!(w.stop_after_step(5));
    let stopped = w.apply(Change::from_batch(Batch::new().delete(key("f1")), &stamp()));
    assert!(stopped.is_err());
    // At the stop: memory list == disk head list, and every copy the head names is still on disk.
    let at_stop = store.large_list_on_disk().unwrap().unwrap();
    assert_eq!(store.large_list_in_memory().as_ref(), Some(&at_stop));
    let h1_entry = at_stop
        .iter()
        .find(|e| e.hash == h1)
        .expect("head still names h1 at stop");
    for copy in &h1_entry.copies {
        if let Some(name) = &copy.file {
            assert!(
                dir.path().join(name).exists(),
                "copy {name} missing at stop"
            );
        }
    }
    drop((store, w));

    let sweep_files = Arc::new(CheckedOrderFiles::new(dir.path(), fk.clone()));
    let (store, _w) = Store::open_on(sweep_files.clone(), fk, BUILD).unwrap();
    assert!(
        sweep_files.checked_removals() >= 2,
        "sweep should have removed both folder copies of h1 after switching the head"
    );
    assert_eq!(store.large_list_in_memory(), Some(Vec::new()));
    assert_eq!(store.large_list_on_disk().unwrap(), Some(Vec::new()));
}

/// Requirement (b) and S3: a copy that is missing or does not open is damage or a place that is
/// away — a refusal at the read, never `Ok(None)`, and never a reason to remove or drop anything,
/// across an open too.
#[test]
fn a_missing_copy_is_a_refusal_at_the_read_and_removes_nothing() {
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    let bytes_missing = b"MISSING-COPY-BYTES".repeat(512);
    let bytes_damaged = b"DAMAGED-COPY-BYTES".repeat(512);

    let (store, mut w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
    let h_missing = file(&mut w, "missing", &bytes_missing);
    let h_damaged = file(&mut w, "damaged", &bytes_damaged);
    w.move_large(&h_missing, &[cool()], Moment(1)).unwrap();
    w.move_large(&h_damaged, &[cool()], Moment(2)).unwrap();

    let copy_missing = dir.path().join(listed_copy(dir.path(), &fk, &h_missing));
    let copy_damaged = dir.path().join(listed_copy(dir.path(), &fk, &h_damaged));
    std::fs::remove_file(&copy_missing).unwrap();
    let whole = std::fs::read(&copy_damaged).unwrap();
    std::fs::write(&copy_damaged, &whole[..whole.len() - 1]).unwrap();

    // Reads refuse (never Ok(None)), and nothing is dropped or removed.
    assert!(store.blob(&h_missing).is_err());
    assert!(store.blob(&h_damaged).is_err());
    let before = store.large_list_on_disk().unwrap().unwrap();
    assert_eq!(store.large_list_in_memory().as_ref(), Some(&before));
    assert_eq!(before.len(), 2);
    assert!(store.large_kept(&h_missing).unwrap().listed);
    assert!(store.large_kept(&h_damaged).unwrap().listed);
    drop((store, w));

    // Across an open: sweep_large must neither drop the entries nor remove the damaged copy.
    let (store, _w) = Store::open(dir.path(), fk, BUILD).unwrap();
    assert_eq!(store.large_list_on_disk().unwrap().as_ref(), Some(&before));
    assert_eq!(store.large_list_in_memory().as_ref(), Some(&before));
    assert!(copy_damaged.exists(), "damaged copy must not be removed");
    assert!(store.large_kept(&h_missing).unwrap().listed);
    assert!(store.large_kept(&h_damaged).unwrap().listed);
    assert!(store.blob(&h_missing).is_err());
    assert!(store.blob(&h_damaged).is_err());
}

/// Folder files that count every read of a file of pages (`oneiron.pages.<hex>`): proves that
/// checking whether a listed copy lies in the folder does a stat and no read.
struct CountingCopyReads {
    folder: FolderFiles,
    copy_reads: AtomicU64,
}

impl CountingCopyReads {
    fn new(dir: &Path) -> CountingCopyReads {
        CountingCopyReads {
            folder: FolderFiles::new(dir),
            copy_reads: AtomicU64::new(0),
        }
    }
    fn note(&self, name: &str) {
        if FileName::of_file(name).is_some() {
            self.copy_reads.fetch_add(1, Ordering::SeqCst);
        }
    }
    fn reset(&self) {
        self.copy_reads.store(0, Ordering::SeqCst);
    }
    fn reads(&self) -> u64 {
        self.copy_reads.load(Ordering::SeqCst)
    }
}

impl StoreFiles for CountingCopyReads {
    fn read(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        self.note(name);
        self.folder.read(name)
    }
    fn read_at(&self, name: &str, from: u64, len: usize) -> std::io::Result<Option<Vec<u8>>> {
        self.note(name);
        self.folder.read_at(name, from, len)
    }
    fn read_each_at(
        &self,
        name: &str,
        stretches: &[(u64, usize)],
    ) -> std::io::Result<Option<Vec<Vec<u8>>>> {
        self.note(name);
        self.folder.read_each_at(name, stretches)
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

/// Requirement (f): filing bytes again over a listed entry with no copy in the folder stages them
/// (a stat, no read), while filing over one whose copy is in the folder does not stage and does no
/// read. Survives close and open.
#[test]
fn filing_bytes_again_over_an_entry_with_no_copy_stages_them() {
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    let files = Arc::new(CountingCopyReads::new(dir.path()));
    let (store, mut w) = Store::open_on(files.clone(), fk.clone(), BUILD).unwrap();

    let b1 = b"REFILE-FOLDER-ONLY".repeat(512);
    let b2 = b"REFILE-MEM-AND-FOLDER".repeat(512);
    let h1 = file(&mut w, "f1", &b1);
    let h2 = file(&mut w, "f2", &b2);
    let in_mem = CopyPair {
        packing: CopyPair::AS_STAGED.packing,
        place: CopyPlace::Memory,
    };
    w.move_large(&h1, &[cool()], Moment(1)).unwrap();
    w.move_large(&h2, &[in_mem, cool()], Moment(2)).unwrap();
    let staged1 = dir.path().join(BLOB_FOLDER).join(h1.to_hex());
    let staged2 = dir.path().join(BLOB_FOLDER).join(h2.to_hex());
    assert!(!staged1.exists() && !staged2.exists());

    // Copy IS in the folder: stage_blob does a stat (no read) and does not stage again.
    files.reset();
    assert_eq!(w.stage_blob(&b1).unwrap(), h1);
    assert_eq!(files.reads(), 0, "must be a stat, no read");
    assert!(!staged1.exists());
    w.unstage_blob(&h1).unwrap();

    // Remove the folder copies directly (simulating damage or a place that is away).
    let copy1 = dir.path().join(listed_copy(dir.path(), &fk, &h1));
    let copy2 = dir.path().join(
        store
            .large_list_on_disk()
            .unwrap()
            .unwrap()
            .into_iter()
            .find(|e| e.hash == h2)
            .unwrap()
            .copies
            .into_iter()
            .find_map(|c| c.file)
            .unwrap(),
    );
    std::fs::remove_file(&copy1).unwrap();
    std::fs::remove_file(&copy2).unwrap();

    // Filing again over entries with no copy in the folder stages them (a stat, no read).
    files.reset();
    assert_eq!(w.stage_blob(&b1).unwrap(), h1);
    assert_eq!(w.stage_blob(&b2).unwrap(), h2);
    assert_eq!(files.reads(), 0, "must be a stat, no read");
    assert!(
        staged1.exists(),
        "must stage bytes when folder copy is missing"
    );
    assert!(
        staged2.exists(),
        "must stage bytes when folder copy is missing (even with a memory pair)"
    );
    let mut bind = Change::from_batch(put("f1-again", "refiled"), &stamp());
    bind.ops.push(Op::UseBlobFor {
        key: key("f1-again"),
        hash: h1,
    });
    bind.ops.push(Op::UseBlobFor {
        key: key("f1-again"),
        hash: h2,
    });
    w.apply(bind).unwrap();
    assert_eq!(store.blob(&h1).unwrap().as_deref(), Some(&b1[..]));
    assert_eq!(store.blob(&h2).unwrap().as_deref(), Some(&b2[..]));
    drop((store, w));

    // Across close and reopen: staged twins stay because no listed copy reads good, entries stay,
    // and both blobs read whole.
    let (store, _w) = Store::open(dir.path(), fk, BUILD).unwrap();
    assert!(staged1.exists() && staged2.exists());
    assert_eq!(
        store.large_list_in_memory(),
        store.large_list_on_disk().unwrap()
    );
    assert_eq!(store.blob(&h1).unwrap().as_deref(), Some(&b1[..]));
    assert_eq!(store.blob(&h2).unwrap().as_deref(), Some(&b2[..]));
}

/// Requirement (e): freeing a listed large file removes its unused copy at once, so no record is
/// refused for lack of room while copies no row uses lie in the folder.
#[test]
fn a_freed_listed_large_file_leaves_no_unused_copy_under_a_tight_room() {
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    let (store, mut w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
    w.keep_within_room(Some(512 * 1024));
    let bytes = large();
    let hash = file(&mut w, "film", &bytes);
    w.move_large(&hash, &[cool()], Moment(1)).unwrap();
    let copy = dir.path().join(listed_copy(dir.path(), &fk, &hash));
    assert!(copy.exists());

    w.apply(Change::from_batch(
        Batch::new().delete(key("film")),
        &stamp(),
    ))
    .unwrap();
    assert!(
        !copy.exists(),
        "unused listed copy must not linger in the folder"
    );
    assert_eq!(store.large_list_in_memory(), Some(Vec::new()));
    assert_eq!(store.large_list_on_disk().unwrap(), Some(Vec::new()));
    w.apply(Change::from_batch(put("after", "record lands"), &stamp()))
        .unwrap();
}

/// Finding of row 2's pilot (found by adding `Erase` to the pilot): when `compact_erasing` drops
/// the older page file so only one file remains in the list, `head.superseded` must become false;
/// otherwise a subsequent `scrub` leaves `Carrier::Pages { files: 1 }` forever.
#[test]
fn an_erase_that_reduces_the_list_to_one_file_clears_superseded() {
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    let (store, mut w) = Store::open(dir.path(), fk, BUILD).unwrap();
    let hash = w.stage_blob(b"pilot large bytes, the second").unwrap();
    w.apply(Change {
        expects: Vec::new(),
        ops: vec![Op::UseBlob { hash }],
    })
    .unwrap();
    w.apply(Change {
        expects: Vec::new(),
        ops: vec![Op::Delete { key: key("k0") }],
    })
    .unwrap();
    w.compact_erasing(0).unwrap();
    w.apply(Change {
        expects: Vec::new(),
        ops: vec![Op::UseBlob { hash }],
    })
    .unwrap();
    w.apply(Change {
        expects: Vec::new(),
        ops: vec![Op::Delete { key: key("k0") }],
    })
    .unwrap();
    w.compact_erasing(0).unwrap();

    let scrubbed = w.scrub().unwrap();
    assert!(
        !scrubbed
            .left
            .iter()
            .any(|c| matches!(c, crate::Carrier::Pages { .. })),
        "scrub left superseded pages carrier: {:?}",
        scrubbed.left
    );
    assert_eq!(store.blob_uses(&hash), 2);
}
