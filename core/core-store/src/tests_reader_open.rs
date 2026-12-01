//! A reader opened beside the writer (the relaxed second open, `Relaxed::second_reader`): the
//! mode comes with the lock from one call of the files (`StoreFiles::lock_writer_beside_another`),
//! only a strict acquisition writes, and a reader's open repairs nothing.

use crate::journal::{JOURNAL_FILE, image_file};
use crate::tests::*;
use crate::*;
use core_base::register::Refusal;
use core_secret::FileKey;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Files over a folder that take NO lock: the strict lock is refused (another store holds it),
/// the lock beside another answers a reader holding nothing. Every call that would write
/// succeeds without touching the disk and is counted, so a store that wrote through them shows.
/// The first read of the journal may answer bytes kept from before (`stale_journal`).
struct FilesThatTakeNoLock {
    folder: PathBuf,
    writes: AtomicU64,
    stale_journal: Mutex<Option<Vec<u8>>>,
}

impl FilesThatTakeNoLock {
    fn new(folder: &Path) -> Arc<FilesThatTakeNoLock> {
        Arc::new(FilesThatTakeNoLock { folder: folder.to_path_buf(), writes: AtomicU64::new(0), stale_journal: Mutex::new(None) })
    }
    fn wrote(&self) -> std::io::Result<()> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

impl StoreFiles for FilesThatTakeNoLock {
    fn read(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        if name == JOURNAL_FILE
            && let Some(kept) = self.stale_journal.lock().unwrap().take()
        {
            return Ok(Some(kept));
        }
        match std::fs::read(self.folder.join(name)) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn exists(&self, name: &str) -> std::io::Result<bool> {
        std::fs::exists(self.folder.join(name))
    }
    fn list(&self, under: &str) -> std::io::Result<Vec<String>> {
        std::fs::read_dir(self.folder.join(under))?.map(|e| Ok(e?.file_name().to_string_lossy().into_owned())).collect()
    }
    fn make_folder(&self, under: &str) -> std::io::Result<()> {
        // The store's own folder is made before the lock (it holds the lock's file): no write when
        // it is already there. Making it, or any other folder, is a write.
        if under.is_empty() && self.folder.is_dir() { Ok(()) } else { self.wrote() }
    }
    fn write_new(&self, _: &str, _: &[u8]) -> std::io::Result<()> {
        self.wrote()
    }
    fn append(&self, _: &str, _: &[u8]) -> std::io::Result<()> {
        self.wrote()
    }
    fn flush(&self, _: &str) -> std::io::Result<()> {
        self.wrote()
    }
    fn cut(&self, _: &str, _: u64) -> std::io::Result<()> {
        self.wrote()
    }
    fn rename(&self, _: &str, _: &str) -> std::io::Result<()> {
        self.wrote()
    }
    fn remove(&self, _: &str) -> std::io::Result<()> {
        self.wrote()
    }
    fn flush_folder(&self, _: &str) -> std::io::Result<()> {
        self.wrote()
    }
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, Refusal> {
        Err(Refusal::new(words::WRITER_LOCKED, "another open store holds the writer lock"))
    }
    fn lock_writer_beside_another(&self) -> Result<LockTaken, Refusal> {
        Ok(LockTaken::ReaderBesideTheWriter(Box::new(())))
    }
    fn folder(&self) -> Option<&Path> {
        Some(&self.folder)
    }
}

/// ST1, the writer lock, at the boundary of the files: files that take no lock and answer a
/// reader open a store that writes nothing at all. Its open cuts no torn tail and removes no
/// leftover image; set_kinds with the table it holds is no write and answers; every other write
/// (apply, compact, large bytes, a new table) is refused with `store.writer_locked`. The strict
/// open through the same files is refused, and the read-only start gives a reader with no handle.
#[test]
fn st1_files_that_take_no_lock_open_a_reader_that_never_writes() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let last_seq = {
        let (s, mut w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
        w.set_kinds(&known()).unwrap();
        commit(&mut w, put("a", "1"));
        w.compact().unwrap();
        commit(&mut w, put("b", "2"));
        s.snapshot().seq()
    };
    // What a writer's open would repair: a torn tail on the journal, an image no head names.
    let journal = std::fs::read(dir.path().join(JOURNAL_FILE)).unwrap();
    let torn = [journal.as_slice(), &journal[..3]].concat();
    std::fs::write(dir.path().join(JOURNAL_FILE), &torn).unwrap();
    std::fs::write(dir.path().join(image_file(99)), b"left by a compaction").unwrap();

    let files = FilesThatTakeNoLock::new(dir.path());
    let strict = Store::open_on(files.clone(), fk.clone(), BUILD).map(|_| ()).unwrap_err();
    assert_eq!(strict.word, words::WRITER_LOCKED);
    let beside = Relaxed { second_reader: true, ..Relaxed::default() };
    let OpenedAs::Reader(reader) = Store::open_on_as(files.clone(), fk.clone(), BUILD, beside).unwrap() else {
        panic!("files that take no lock are never the writer");
    };
    assert_eq!(value(&reader.snapshot(), "a").as_deref(), Some("1"));
    assert_eq!(value(&reader.snapshot(), "b").as_deref(), Some("2"));

    let (_r, mut w) = Store::open_on_relaxed(files.clone(), fk.clone(), BUILD, beside).unwrap();
    assert_eq!(w.set_kinds(&known()).unwrap().seq, last_seq, "the same table answers the commit the store holds");
    assert_eq!(files.writes.load(Ordering::SeqCst), 0, "the same table is no write");
    for refused in [
        w.apply(Change::from_batch(put("c", "3"), &stamp())).map(|_| ()).unwrap_err(),
        w.compact().map(|_| ()).unwrap_err(),
        w.stage_blob(b"large").map(|_| ()).unwrap_err(),
        w.set_kinds(&table_of(Vec::new())).map(|_| ()).unwrap_err(),
    ] {
        assert_eq!(refused.word, words::WRITER_LOCKED, "{refused}");
    }
    assert_eq!(files.writes.load(Ordering::SeqCst), 0, "a reader beside the writer writes nothing");
    assert_eq!(std::fs::read(dir.path().join(JOURNAL_FILE)).unwrap(), torn);
    assert!(dir.path().join(image_file(99)).exists());
}

/// ST-2's fail-stop holds for the table of kinds: a store stopped after a write that did not
/// finish refuses `set_kinds` with `store.stopped`, also when the table is the one it holds. Only a
/// reader beside the writer is told the table it holds without that check.
#[test]
fn st2_a_stopped_store_refuses_set_kinds_of_the_table_it_holds() {
    for d in disks() {
        let dir = tempfile::tempdir().unwrap();
        let fk = Arc::new(FileKey::generate());
        let (_store, mut w) = d.open(dir.path(), &fk);
        w.set_kinds(&known()).unwrap();
        assert!(w.stop_after_step(2));
        assert_eq!(w.apply(Change::from_batch(put("a", "1"), &stamp())).unwrap_err().word, words::STOPPED, "{}", d.name);
        assert_eq!(w.set_kinds(&known()).map(|_| ()).unwrap_err().word, words::STOPPED, "{}", d.name);
    }
}

/// ST1, a reader beside a live writer: the writer may compact between the reader's read of the
/// journal and its read of the image the journal names, so that image is gone. The reader finds
/// the journal switched and reads both again; it does not call a sound store damaged.
#[test]
fn st1_a_reader_reads_again_when_the_writer_compacted_between_its_reads_of_journal_and_image() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (_s, mut w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
    commit(&mut w, put("a", "1"));
    w.compact().unwrap();
    commit(&mut w, put("b", "2"));
    let before = std::fs::read(dir.path().join(JOURNAL_FILE)).unwrap();
    w.compact().unwrap();
    commit(&mut w, put("c", "3"));

    let files = FilesThatTakeNoLock::new(dir.path());
    *files.stale_journal.lock().unwrap() = Some(before);
    let beside = Relaxed { second_reader: true, ..Relaxed::default() };
    let OpenedAs::Reader(reader) = Store::open_on_as(files.clone(), fk, BUILD, beside).unwrap() else {
        panic!("files that take no lock are never the writer");
    };
    let now = reader.snapshot();
    let seen: Vec<_> = ["a", "b", "c"].iter().map(|k| value(&now, k)).collect();
    assert_eq!(seen, vec![Some("1".into()), Some("2".into()), Some("3".into())]);
    assert_eq!(files.writes.load(Ordering::SeqCst), 0);
}
