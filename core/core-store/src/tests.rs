//! Tests of the Store, by invariant (step 3, 1.3). The first four are the tests of the engine in
//! memory that the fixed surface came with; they still pass as they were written. A test of
//! behaviour on disk runs against every engine on disk ([`disks`]): the journal, and LMDB with
//! the feature `lmdb`. The tests of the second pass are in `tests_second_pass.rs`.

use super::*;
use crate::files::{BLOB_FOLDER, FORMAT_FILE, WRITER_LOCK_FILE};
use crate::journal::JOURNAL_FILE;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal, Register, RegisterBuilder, WORD_NO_SUCH_MOVE};
use core_rows::scope::{Axis, Moment, Place};
use core_secret::FileKey;
use std::path::Path;
use std::sync::Arc;

pub(crate) const T: Name = Name::new("test.thing");
pub(crate) const K: Name = Name::new("test.kind");
pub(crate) const UNKNOWN: Name = Name::new("gone.note");
pub(crate) const WORK: Name = Name::new("test.index");
pub(crate) const P: Purpose = Purpose::new("test.store");
pub(crate) const BUILD: &str = "trial-build-1";

pub(crate) fn stamp() -> Stamp {
    let x = Id::of(P, &[b"x"]);
    Stamp { who: x, when: Moment(1), basis: x, machine: x }
}
pub(crate) fn place() -> Place {
    Place::whole_world(Id::of(P, &[b"world"]))
}
pub(crate) fn other_place() -> Place {
    Place::whole_world(Id::of(P, &[b"another world"]))
}
pub(crate) fn key(k: &str) -> RowKey {
    RowKey::new(T, k.as_bytes())
}
pub(crate) fn draft(k: &str, value: &str) -> Draft {
    Draft::of(key(k), K, place(), &value.to_string())
}
pub(crate) fn put(k: &str, value: &str) -> Batch {
    Batch::new().put(draft(k, value))
}
pub(crate) fn value(view: &dyn View, k: &str) -> Option<String> {
    view.get(&key(k))?.read::<String>()
}
pub(crate) fn commit(w: &mut WriteHandle, batch: Batch) -> Committed {
    w.apply(Change::from_batch(batch, &stamp())).unwrap()
}
pub(crate) fn ops(w: &mut WriteHandle, ops: Vec<Op>) -> Result<Committed, Refusal> {
    w.apply(Change { expects: vec![], ops })
}

/// An engine on disk, for the tests of behaviour that every engine must show.
#[derive(Clone, Copy)]
pub(crate) struct Disk {
    pub name: &'static str,
    opener: fn(&Path, Arc<FileKey>, &str) -> Result<(Store, WriteHandle), Refusal>,
    /// The engine's line of the format stamp.
    pub engine_line: &'static str,
    /// The first step of a commit after which the commit is there at the next open: the journal
    /// counts a whole frame not yet flushed (the crash points cut the process, not the disk);
    /// LMDB counts only a committed transaction.
    pub lands_from_commit_step: usize,
}

impl Disk {
    pub fn open(&self, dir: &Path, fk: &Arc<FileKey>) -> (Store, WriteHandle) {
        (self.opener)(dir, fk.clone(), BUILD).unwrap_or_else(|r| panic!("{}: {r:?}", self.name))
    }
    pub fn open_with(&self, dir: &Path, fk: &Arc<FileKey>, stamp: &str) -> Result<(Store, WriteHandle), Refusal> {
        (self.opener)(dir, fk.clone(), stamp)
    }
    pub fn open_refused(&self, dir: &Path, fk: &Arc<FileKey>, stamp: &str) -> Refusal {
        self.open_with(dir, fk, stamp).err().unwrap()
    }
}

fn open_journal(dir: &Path, fk: Arc<FileKey>, stamp: &str) -> Result<(Store, WriteHandle), Refusal> {
    Store::open_on(Arc::new(StepFiles::new(Some(dir))), fk, stamp)
}

/// The store's files as this crate's tests hand them in: the folder, and a stop armed after one
/// named step of the next call that commits or compacts (ST-2's crash points, with no build flag).
/// Armed after "part written", the write of that step lands half its bytes (a torn write).
pub(crate) struct StepFiles {
    folder: Option<FolderFiles>,
    armed: std::sync::Mutex<Option<StoreStep>>,
}

impl StepFiles {
    pub(crate) fn new(dir: Option<&Path>) -> StepFiles {
        StepFiles { folder: dir.map(FolderFiles::new), armed: std::sync::Mutex::new(None) }
    }
    fn armed(&self) -> Option<StoreStep> {
        *self.armed.lock().unwrap()
    }
    fn folder(&self) -> std::io::Result<&FolderFiles> {
        self.folder.as_ref().ok_or_else(|| std::io::Error::other("a store in memory has no files"))
    }
}

impl StoreFiles for StepFiles {
    fn read(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        self.folder()?.read(name)
    }
    fn exists(&self, name: &str) -> std::io::Result<bool> {
        self.folder()?.exists(name)
    }
    fn list(&self, under: &str) -> std::io::Result<Vec<String>> {
        self.folder()?.list(under)
    }
    fn make_folder(&self, under: &str) -> std::io::Result<()> {
        self.folder()?.make_folder(under)
    }
    fn write_new(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        let torn = self.armed() == Some(StoreStep::Compaction(CompactionStep::ImagePartWritten)) && name.starts_with("oneiron.image.");
        self.folder()?.write_new(name, if torn { &bytes[..bytes.len() / 2] } else { bytes })
    }
    fn append(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        let torn = self.armed() == Some(StoreStep::Commit(CommitStep::PartWritten));
        self.folder()?.append(name, if torn { &bytes[..bytes.len() / 2] } else { bytes })
    }
    fn flush(&self, name: &str) -> std::io::Result<()> {
        self.folder()?.flush(name)
    }
    fn cut(&self, name: &str, len: u64) -> std::io::Result<()> {
        self.folder()?.cut(name, len)
    }
    fn rename(&self, from: &str, to: &str) -> std::io::Result<()> {
        self.folder()?.rename(from, to)
    }
    fn remove(&self, name: &str) -> std::io::Result<()> {
        self.folder()?.remove(name)
    }
    fn flush_folder(&self, under: &str) -> std::io::Result<()> {
        self.folder()?.flush_folder(under)
    }
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, Refusal> {
        self.folder().map_err(|e| crate::files::io("take the writer lock", e))?.lock_writer()
    }
    fn folder(&self) -> Option<&Path> {
        self.folder.as_ref().and_then(|f| f.folder())
    }
    fn step_done(&self, step: StoreStep) -> std::io::Result<()> {
        if self.armed() == Some(step) { Err(std::io::Error::other("a crash point")) } else { Ok(()) }
    }
    fn call_ended(&self) {
        *self.armed.lock().unwrap() = None;
    }
}

/// The crash points of a handle whose store was opened on [`StepFiles`].
pub(crate) trait StopAfter {
    /// Stops the store after step `n` of the next commit. False when there is no step `n`.
    fn stop_after_step(&mut self, n: usize) -> bool;
    /// Stops the store after step `n` of the next compaction. False when there is no step `n`.
    fn stop_after_compaction_step(&mut self, n: usize) -> bool;
}

fn arm(w: &WriteHandle, step: Option<StoreStep>) -> bool {
    let Some(step) = step else { return false };
    let files: Arc<dyn std::any::Any + Send + Sync> = w.files().expect("opened on StepFiles").clone();
    *files.downcast::<StepFiles>().expect("opened on StepFiles").armed.lock().unwrap() = Some(step);
    true
}

impl StopAfter for WriteHandle {
    fn stop_after_step(&mut self, n: usize) -> bool {
        arm(self, n.checked_sub(1).and_then(|i| CommitStep::ALL.get(i)).map(|s| StoreStep::Commit(*s)))
    }
    fn stop_after_compaction_step(&mut self, n: usize) -> bool {
        arm(self, n.checked_sub(1).and_then(|i| CompactionStep::ALL.get(i)).map(|s| StoreStep::Compaction(*s)))
    }
}

pub(crate) const JOURNAL: Disk = Disk {
    name: "journal",
    opener: open_journal,
    engine_line: crate::journal::ENGINE_FORMAT,
    lands_from_commit_step: 4,
};

#[cfg(feature = "lmdb")]
fn open_lmdb(dir: &Path, fk: Arc<FileKey>, stamp: &str) -> Result<(Store, WriteHandle), Refusal> {
    Store::open_lmdb_on(Arc::new(StepFiles::new(Some(dir))), fk, stamp)
}

#[cfg(feature = "lmdb")]
pub(crate) const LMDB: Disk = Disk {
    name: "lmdb",
    opener: open_lmdb,
    engine_line: crate::lmdb::ENGINE_FORMAT,
    lands_from_commit_step: 5,
};

/// Every engine on disk this build has.
pub(crate) fn disks() -> Vec<Disk> {
    #[cfg(feature = "lmdb")]
    return vec![JOURNAL, LMDB];
    #[cfg(not(feature = "lmdb"))]
    return vec![JOURNAL];
}

fn open(dir: &Path, fk: &Arc<FileKey>) -> (Store, WriteHandle) {
    JOURNAL.open(dir, fk)
}
fn open_refused(dir: &Path, fk: &Arc<FileKey>, stamp: &str) -> Refusal {
    JOURNAL.open_refused(dir, fk, stamp)
}
pub(crate) fn journal_len(dir: &Path) -> u64 {
    std::fs::metadata(dir.join(JOURNAL_FILE)).unwrap().len()
}
pub(crate) fn table_of(decls: Vec<KindDecl>) -> Register<KindDecl> {
    let owner = Name::new("test");
    let mut b = RegisterBuilder::new("kind");
    for d in decls {
        b.declare(&owner, d.name.clone(), d).unwrap();
    }
    b.close()
}
pub(crate) fn known() -> Register<KindDecl> {
    table_of(vec![KindDecl::new(K, T, Shape::Table)])
}
/// True when some file under `dir` holds `needle`.
pub(crate) fn any_file_holds(dir: &Path, needle: &[u8]) -> bool {
    std::fs::read_dir(dir).unwrap().any(|e| {
        let path = e.unwrap().path();
        if path.is_dir() {
            any_file_holds(&path, needle)
        } else {
            std::fs::read(&path).unwrap().windows(needle.len()).any(|w| w == needle)
        }
    })
}

// ---------------------------------------------------------------------------------------------
// The tests the fixed surface came with
// ---------------------------------------------------------------------------------------------

#[test]
fn a_change_lands_whole_or_not_at_all() {
    let (store, mut w) = Store::open_in_memory();
    w.apply(Change::from_batch(put("a", "1"), &stamp())).unwrap();
    // A stale expectation refuses the whole change: "b" is not written.
    let stale = put("b", "2").expect(RowKey::new(T, &b"a"[..]), Expected::Absent);
    let err = w.apply(Change::from_batch(stale, &stamp())).unwrap_err();
    assert_eq!(err.word, words::STALE);
    let v = store.snapshot();
    assert!(v.get(&RowKey::new(T, &b"b"[..])).is_none());
    assert_eq!(v.seq(), 1);
    assert_eq!(v.get(&RowKey::new(T, &b"a"[..])).unwrap().read::<String>().unwrap(), "1");
}

#[test]
fn a_reader_keeps_one_moment() {
    let (store, mut w) = Store::open_in_memory();
    w.apply(Change::from_batch(put("a", "1"), &stamp())).unwrap();
    let before = store.snapshot();
    w.apply(Change::from_batch(put("a", "2"), &stamp())).unwrap();
    assert_eq!(before.get(&RowKey::new(T, &b"a"[..])).unwrap().read::<String>().unwrap(), "1");
    assert_eq!(store.snapshot().scan(&T, b"").len(), 1);
}

#[test]
fn a_marker_is_cleared_only_by_the_one_who_took_it() {
    let (store, mut w) = Store::open_in_memory();
    w.apply(Change::from_batch(put("a", "1").owe(WORK, &b"a"[..]), &stamp())).unwrap();
    let taken = store.markers(&WORK).pop().unwrap();
    // A newer write rewrites the marker; the old worker's clear is refused.
    w.apply(Change::from_batch(put("a", "2").owe(WORK, &b"a"[..]), &stamp())).unwrap();
    let clear_old = Change { expects: vec![], ops: vec![Op::Clear { work: WORK, key: b"a".to_vec(), token: taken.token }] };
    assert_eq!(w.apply(clear_old).unwrap_err().word, words::MARKER_NOT_YOURS);
    let now = store.markers(&WORK).pop().unwrap();
    let clear_new = Change { expects: vec![], ops: vec![Op::Clear { work: WORK, key: b"a".to_vec(), token: now.token }] };
    w.apply(clear_new).unwrap();
    assert!(store.markers(&WORK).is_empty());
}

#[test]
fn the_feed_is_in_commit_order() {
    let (store, mut w) = Store::open_in_memory();
    w.apply(Change::from_batch(put("a", "1"), &stamp())).unwrap();
    w.apply(Change::from_batch(Batch::new().delete(RowKey::new(T, &b"a"[..])), &stamp())).unwrap();
    let feed = store.feed_since(0);
    assert_eq!(feed.iter().map(|e| (e.seq, e.deleted)).collect::<Vec<_>>(), [(1, false), (2, true)]);
    assert_eq!(store.feed_since(1).len(), 1);
}

// ---------------------------------------------------------------------------------------------
// The tables of step 3 and the words
// ---------------------------------------------------------------------------------------------

#[test]
fn the_four_lives_have_no_faults_and_name_every_invariant() {
    let mut faults = Vec::new();
    faults.extend(STORE_LIFE.faults(INVARIANTS));
    faults.extend(CHANGE_LIFE.faults(INVARIANTS));
    faults.extend(FEED_PLACE_LIFE.faults(INVARIANTS));
    faults.extend(OVERLAY_LIFE.faults(INVARIANTS));
    assert!(faults.is_empty(), "{faults:?}");
    let named: Vec<&str> = STORE_LIFE
        .rows
        .iter()
        .flat_map(|r| r.keeps)
        .chain(CHANGE_LIFE.rows.iter().flat_map(|r| r.keeps))
        .chain(FEED_PLACE_LIFE.rows.iter().flat_map(|r| r.keeps))
        .chain(OVERLAY_LIFE.rows.iter().flat_map(|r| r.keeps))
        .copied()
        .collect();
    // Since store-20 every invariant, ST-7 too, is kept by some row.
    for inv in INVARIANTS {
        assert!(named.contains(&inv.id), "{} is kept by no row", inv.id);
    }
    assert_eq!(INVARIANTS.len(), 8);
    assert!(OVERLAY_LIFE.is_end(OverlayState::Gone));
}

#[test]
fn every_word_is_declared_once_under_the_store() {
    let all = super::words();
    let mut sorted: Vec<_> = all.iter().map(|w| w.as_str()).collect();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), all.len());
    assert!(all.iter().all(|w| w.is_under(&Name::new("store"))));
}

#[test]
fn the_store_keeps_the_storage_id_of_this_copy_on_this_machine() {
    let (store, mut w) = Store::open_in_memory();
    assert_eq!(store.snapshot().seq(), 0, "a new store waits for the first commit");
    let id = Id::of(P, &[b"copy"]);
    commit(&mut w, Batch::new().put(storage_id_draft(id, place())));
    assert_eq!(read_storage_id(&store.snapshot()), Some(id));
    assert!(kinds().iter().all(|k| !k.travels() && k.over_live == OverLive::NotImaged));
}

// ---------------------------------------------------------------------------------------------
// ST-1
// ---------------------------------------------------------------------------------------------

#[test]
fn st_1_one_writer_per_vault_on_one_machine() {
    for d in disks() {
        let dir = tempfile::tempdir().unwrap();
        let fk = Arc::new(FileKey::generate());
        let (store, w) = d.open(dir.path(), &fk);
        assert_eq!(d.open_refused(dir.path(), &fk, BUILD).word, words::WRITER_LOCKED, "{}", d.name);
        let line = std::fs::read_to_string(dir.path().join(WRITER_LOCK_FILE)).unwrap();
        assert_eq!(line.trim(), std::process::id().to_string(), "the lock file names its holder");
        // The lock goes with the open store, not with each handle.
        let reading = store.snapshot();
        drop(store);
        assert_eq!(d.open_refused(dir.path(), &fk, BUILD).word, words::WRITER_LOCKED, "{}", d.name);
        drop(w);
        // A read under way keeps its moment; the writer lock is free again.
        let (_store, _w) = d.open(dir.path(), &fk);
        assert_eq!(reading.seq(), 0);
    }
}

// ---------------------------------------------------------------------------------------------
// ST-2
// ---------------------------------------------------------------------------------------------

#[test]
fn st_2_a_change_lands_whole_or_not_at_all_at_every_crash_point() {
    let fk = Arc::new(FileKey::generate());
    assert_eq!(WriteHandle::COMMIT_STEPS, 7);
    for (d, n) in disks().into_iter().flat_map(|d| (1..=WriteHandle::COMMIT_STEPS).map(move |n| (d, n))) {
        let open = |dir: &Path, fk: &Arc<FileKey>| d.open(dir, fk);
        let step = WriteHandle::commit_step_name(n).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let old_bytes;
        {
            let (_store, mut w) = open(dir.path(), &fk);
            old_bytes = w.stage_blob(b"large old bytes").unwrap();
            let mut base = Change::from_batch(put("a", "1").owe(WORK, &b"a"[..]), &stamp());
            base.ops.push(Op::UseBlob { hash: old_bytes });
            w.apply(base).unwrap();
            assert!(w.stop_after_step(n));
            let batch = put("b", "2").put(draft("c", "3")).delete(key("a")).owe(WORK, &b"b"[..]);
            let mut change = Change::from_batch(batch, &stamp());
            change.ops.push(Op::DropBlob { hash: old_bytes });
            assert_eq!(w.apply(change).unwrap_err().word, words::STOPPED, "step {n} ({step})");
            // The process is "dead": nothing more is taken.
            assert_eq!(w.apply(Change::from_batch(put("d", "4"), &stamp())).unwrap_err().word, words::STOPPED);
        }
        let blob_file = dir.path().join(BLOB_FOLDER).join(old_bytes.to_hex());
        let (store, mut w) = open(dir.path(), &fk);
        let v = store.snapshot();
        let landed = v.get(&key("b")).is_some();
        let whole = landed
            && value(&v, "c").as_deref() == Some("3")
            && v.get(&key("a")).is_none()
            && store.markers(&WORK).len() == 2
            && store.feed_since(1).len() == 3
            && v.seq() == 2
            && store.blob_uses(&old_bytes) == 0
            && !blob_file.exists();
        let nothing = !landed
            && v.get(&key("c")).is_none()
            && value(&v, "a").as_deref() == Some("1")
            && store.markers(&WORK).len() == 1
            && store.feed_since(1).is_empty()
            && v.seq() == 1
            && store.blob_uses(&old_bytes) == 1
            && store.blob(&old_bytes).unwrap().as_deref() == Some(&b"large old bytes"[..]);
        assert!(whole || nothing, "{} step {n} ({step}): the change is there whole or not at all", d.name);
        // Nothing of it is on disk until its whole frame is in the journal (LMDB: until its
        // transaction committed).
        assert_eq!(landed, n >= d.lands_from_commit_step, "{} step {n} ({step})", d.name);
        assert!(value(&v, "d").is_none());
        // The journal goes on cleanly after the cut.
        commit(&mut w, put("e", "5"));
        drop((store, w));
        let (store, _w) = open(dir.path(), &fk);
        assert_eq!(value(&store.snapshot(), "e").as_deref(), Some("5"), "step {n} ({step})");
    }
}

#[test]
fn st_2_a_torn_or_damaged_last_record_is_dropped_and_nothing_before_it_is_lost() {
    let fk = Arc::new(FileKey::generate());
    for cut in ["torn", "flipped", "zeros"] {
        let dir = tempfile::tempdir().unwrap();
        let (after_first, after_second) = {
            let (_store, mut w) = open(dir.path(), &fk);
            commit(&mut w, put("a", "1").owe(WORK, &b"a"[..]));
            let first = journal_len(dir.path());
            commit(&mut w, put("b", "2"));
            (first, journal_len(dir.path()))
        };
        let path = dir.path().join(JOURNAL_FILE);
        let mut bytes = std::fs::read(&path).unwrap();
        match cut {
            "torn" => bytes.truncate((after_first + (after_second - after_first) / 2) as usize),
            "flipped" => {
                let at = after_second as usize - 5;
                bytes[at] ^= 0x40;
            }
            _ => {
                for b in &mut bytes[after_first as usize..] {
                    *b = 0;
                }
            }
        }
        std::fs::write(&path, &bytes).unwrap();
        {
            let (store, mut w) = open(dir.path(), &fk);
            let v = store.snapshot();
            assert_eq!(value(&v, "a").as_deref(), Some("1"), "{cut}");
            assert!(v.get(&key("b")).is_none(), "{cut}: the last record is dropped");
            assert_eq!(store.markers(&WORK).len(), 1, "{cut}");
            assert_eq!(journal_len(dir.path()), after_first, "{cut}: the file is cut back");
            commit(&mut w, put("c", "3"));
        }
        let (store, _w) = open(dir.path(), &fk);
        assert_eq!(value(&store.snapshot(), "c").as_deref(), Some("3"), "{cut}");
        assert_eq!(store.snapshot().seq(), 2, "{cut}");
    }
}

#[test]
fn st_2_a_damaged_record_before_the_last_refuses_the_open() {
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    let after_first = {
        let (_store, mut w) = open(dir.path(), &fk);
        commit(&mut w, put("a", "1"));
        let first = journal_len(dir.path());
        commit(&mut w, put("b", "2"));
        first
    };
    let path = dir.path().join(JOURNAL_FILE);
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[after_first as usize - 5] ^= 0x01;
    std::fs::write(&path, &bytes).unwrap();
    assert_eq!(open_refused(dir.path(), &fk, BUILD).word, words::DAMAGED);
    assert_eq!(std::fs::read(&path).unwrap(), bytes, "nothing is cut from a journal that is refused");
    // A damaged length is not taken for a frame cut short: the records after it are not dropped.
    bytes[after_first as usize - 5] ^= 0x01;
    let header = {
        let other = tempfile::tempdir().unwrap();
        drop(open(other.path(), &fk));
        journal_len(other.path()) as usize
    };
    bytes[header + 3] ^= 0x7f;
    std::fs::write(&path, &bytes).unwrap();
    assert_eq!(open_refused(dir.path(), &fk, BUILD).word, words::DAMAGED);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}

#[test]
fn st_2_a_record_moved_to_another_place_does_not_open() {
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    let (header, first, second) = {
        let (_store, mut w) = open(dir.path(), &fk);
        let header = journal_len(dir.path());
        commit(&mut w, put("a", "1"));
        let first = journal_len(dir.path());
        commit(&mut w, put("b", "2"));
        (header as usize, first as usize, journal_len(dir.path()) as usize)
    };
    let path = dir.path().join(JOURNAL_FILE);
    let bytes = std::fs::read(&path).unwrap();
    // The two records swapped: each frame is whole, but sealed under the other's number.
    let swapped = [&bytes[..header], &bytes[first..second], &bytes[header..first]].concat();
    std::fs::write(&path, &swapped).unwrap();
    assert_eq!(open_refused(dir.path(), &fk, BUILD).word, words::DAMAGED);
}

// ---------------------------------------------------------------------------------------------
// ST-3
// ---------------------------------------------------------------------------------------------

#[test]
fn st_3_work_owed_survives_a_restart_and_is_cleared_only_by_its_taker() {
    for d in disks() {
        let open = |dir: &Path, fk: &Arc<FileKey>| d.open(dir, fk);
        let fk = Arc::new(FileKey::generate());
        let dir = tempfile::tempdir().unwrap();
        let taken = {
            let (store, mut w) = open(dir.path(), &fk);
            commit(&mut w, put("a", "1").owe(WORK, &b"a"[..]));
            store.markers(&WORK).pop().unwrap()
        };
        // A crash right after the commit needs no repair: the marker is on disk, with its token.
        let (store, mut w) = open(dir.path(), &fk);
        assert_eq!(store.markers(&WORK), vec![taken.clone()]);
        commit(&mut w, put("a", "2").owe(WORK, &b"a"[..]));
        let clear = |token| vec![Op::Clear { work: WORK, key: b"a".to_vec(), token }];
        assert_eq!(ops(&mut w, clear(taken.token)).unwrap_err().word, words::MARKER_NOT_YOURS);
        let now = store.markers(&WORK).pop().unwrap();
        drop((store, w));
        let (store, mut w) = open(dir.path(), &fk);
        ops(&mut w, clear(now.token)).unwrap();
        drop((store, w));
        let (store, _w) = open(dir.path(), &fk);
        assert!(store.markers(&WORK).is_empty());
    }
}

// ---------------------------------------------------------------------------------------------
// ST-4
// ---------------------------------------------------------------------------------------------

#[test]
fn st_4_a_build_opens_only_a_store_with_exactly_its_own_stamp() {
    for d in disks() {
        let fk = Arc::new(FileKey::generate());
        let older = tempfile::tempdir().unwrap();
        drop(d.open_with(older.path(), &fk, "build-1").unwrap());
        assert_eq!(d.open_refused(older.path(), &fk, "build-2").word, words::FORMAT_MISMATCH, "a newer build");
        let newer = tempfile::tempdir().unwrap();
        drop(d.open_with(newer.path(), &fk, "build-2").unwrap());
        assert_eq!(d.open_refused(newer.path(), &fk, "build-1").word, words::FORMAT_MISMATCH, "an older build");
        assert!(d.open_with(newer.path(), &fk, "build-2").is_ok(), "its own build");

        // The engine's own format is part of the stamp.
        let stamp_path = older.path().join(FORMAT_FILE);
        let text = std::fs::read_to_string(&stamp_path).unwrap();
        assert!(text.starts_with(d.engine_line), "{}", d.name);
        std::fs::write(&stamp_path, text.replace(d.engine_line, "core-store other 0")).unwrap();
        assert_eq!(d.open_refused(older.path(), &fk, "build-1").word, words::FORMAT_MISMATCH, "{}", d.name);
        // A store with data and no stamp is refused, never stamped anew.
        std::fs::remove_file(&stamp_path).unwrap();
        assert_eq!(d.open_refused(older.path(), &fk, "build-1").word, words::FORMAT_MISMATCH, "{}", d.name);
        assert!(!stamp_path.exists());
        assert_eq!(d.open_refused(older.path(), &fk, "two\nlines").word, words::FORMAT_MISMATCH);
    }
}

#[test]
fn a_store_opens_only_with_its_own_file_key_and_keeps_its_rows_sealed() {
    for d in disks() {
        let fk = Arc::new(FileKey::generate());
        let dir = tempfile::tempdir().unwrap();
        {
            let (_store, mut w) = d.open(dir.path(), &fk);
            commit(&mut w, put("a", "PLAIN-ROW-TEXT"));
        }
        assert!(!any_file_holds(dir.path(), b"PLAIN-ROW-TEXT"), "{}: rows are sealed on disk", d.name);
        let other = Arc::new(FileKey::generate());
        assert_eq!(d.open_refused(dir.path(), &other, BUILD).word, words::KEY_MISMATCH, "{}", d.name);
        let (store, _w) = d.open(dir.path(), &fk);
        assert_eq!(value(&store.snapshot(), "a").as_deref(), Some("PLAIN-ROW-TEXT"));
    }
}

// ---------------------------------------------------------------------------------------------
// ST-5
// ---------------------------------------------------------------------------------------------

#[test]
fn st_5_a_snapshot_is_one_moment() {
    for d in disks() {
        let fk = Arc::new(FileKey::generate());
        let dir = tempfile::tempdir().unwrap();
        let (store, mut w) = d.open(dir.path(), &fk);
        commit(&mut w, put("a", "1").owe(WORK, &b"a"[..]));
        let before = store.snapshot();
        let token = before.markers(&WORK)[0].token;
        commit(&mut w, put("a", "2").put(draft("b", "2")));
        ops(&mut w, vec![Op::Clear { work: WORK, key: b"a".to_vec(), token }]).unwrap();
        w.set_kinds(&known()).unwrap();
        // Rows, markers and the table of kinds all stay as they were at that moment.
        assert_eq!(before.seq(), 1);
        assert_eq!(value(&before, "a").as_deref(), Some("1"));
        assert!(before.get(&key("b")).is_none());
        assert_eq!(before.scan(&T, b"").len(), 1);
        assert_eq!(before.markers(&WORK).len(), 1);
        assert!(!before.is_known(&K));
        // The table of kinds takes no commit of its own (card T8): the moment after it is commit 3.
        let after = store.snapshot();
        assert_eq!((after.seq(), after.markers(&WORK).len(), after.is_known(&K)), (3, 0, true));
    }
}

// ---------------------------------------------------------------------------------------------
// ST-6
// ---------------------------------------------------------------------------------------------

fn turn(text: &str) -> Row {
    Row { kind: K, place: place(), stamp: stamp(), body: postcard::to_allocvec(&text.to_string()).unwrap() }
}

#[test]
fn st_6_off_record_entries_reach_no_journal_no_feed_and_no_marker() {
    for d in disks() {
        let fk = Arc::new(FileKey::generate());
        let dir = tempfile::tempdir().unwrap();
        let (store, mut w) = d.open(dir.path(), &fk);
        commit(&mut w, put("a", "1"));
        let length = w.log_bytes();
        let mut overlay = Overlay::go_off_the_record(store.snapshot()).unwrap();
        assert_eq!(overlay.state(), OverlayState::Live);
        overlay.write(key("t1"), turn("SECRET-TALK-ONE")).unwrap();
        overlay.write(key("t2"), turn("SECRET-TALK-TWO")).unwrap();
        // The overlay reads over its moment of the store.
        assert_eq!(value(&overlay, "a").as_deref(), Some("1"));
        assert_eq!(value(&overlay, "t1").as_deref(), Some("SECRET-TALK-ONE"));
        assert_eq!(overlay.scan(&T, b"").len(), 3);
        // Nothing reached the store: no journal record, no feed entry, no marker, no row.
        assert_eq!(w.log_bytes(), length);
        assert!(store.feed_since(1).is_empty());
        assert!(store.markers(&WORK).is_empty());
        assert!(store.snapshot().get(&key("t1")).is_none());
        // Closed: what was not saved is gone, and no disk ever held it.
        overlay.close().unwrap();
        assert_eq!(w.log_bytes(), length);
        assert!(!any_file_holds(dir.path(), b"SECRET-TALK"), "{}", d.name);
        // A move the table does not have is refused.
        let err = OVERLAY_LIFE.go(OverlayState::Gone, OverlayMove::WriteOffTheRecord, OverlayState::Live).unwrap_err();
        assert_eq!(err.word, WORD_NO_SUCH_MOVE);
    }
}

#[test]
fn st_6_a_saved_stretch_leaves_the_overlay_only_after_its_commit() {
    let (store, mut w) = Store::open_in_memory();
    commit(&mut w, put("a", "1"));
    let mut overlay = Overlay::go_off_the_record(store.snapshot()).unwrap();
    overlay.write(key("t1"), turn("kept")).unwrap();
    overlay.write(key("t2"), turn("not kept")).unwrap();
    assert_eq!(overlay.save_stretch(&[key("nothing")]).unwrap_err().word, words::NOT_IN_OVERLAY);
    let saved = overlay.save_stretch(&[key("t1")]).unwrap();
    // A commit that does not land drops nothing from the overlay.
    let stale = saved.batch.clone().expect(key("a"), Expected::Absent);
    assert_eq!(w.apply(Change::from_batch(stale, &stamp())).unwrap_err().word, words::STALE);
    assert_eq!(overlay.confirm_saved(&saved, &store.snapshot()).unwrap(), 0);
    assert!(overlay.entries().any(|(k, _)| k == &key("t1")));
    // The commit, then the confirm.
    w.apply(Change::from_batch(saved.batch.clone(), &stamp())).unwrap();
    assert_eq!(overlay.confirm_saved(&saved, &store.snapshot()).unwrap(), 1);
    assert_eq!(overlay.entries().map(|(k, _)| k.clone()).collect::<Vec<_>>(), vec![key("t2")]);
    assert_eq!(store.feed_since(1).iter().map(|e| e.key.clone()).collect::<Vec<_>>(), vec![key("t1")]);
    overlay.rebase(store.snapshot());
    assert_eq!(value(&overlay, "t1").as_deref(), Some("kept"));
    // A turn written again after it was saved stays in the overlay.
    let again = overlay.save_stretch(&[key("t2")]).unwrap();
    overlay.write(key("t2"), turn("changed")).unwrap();
    w.apply(Change::from_batch(again.batch.clone(), &stamp())).unwrap();
    assert_eq!(overlay.confirm_saved(&again, &store.snapshot()).unwrap(), 0);
    assert_eq!(value(&overlay, "t2").as_deref(), Some("changed"));
}

// ---------------------------------------------------------------------------------------------
// ST-7
// ---------------------------------------------------------------------------------------------

#[test]
fn st_7_a_row_of_an_unknown_kind_is_kept_untouched_and_shown_to_nobody() {
    for d in disks() {
        let open = |dir: &Path, fk: &Arc<FileKey>| d.open(dir, fk);
        let fk = Arc::new(FileKey::generate());
        let dir = tempfile::tempdir().unwrap();
        let odd = vec![0xff, 0x00, 0x13, 0x37];
        {
            let (store, mut w) = open(dir.path(), &fk);
            w.set_kinds(&known()).unwrap();
            ops(&mut w, vec![Op::Resync { reader: b"hook".to_vec(), through: 0, at: Moment(1) }]).unwrap();
            let foreign = Draft { key: key("u"), kind: UNKNOWN, place: place(), body: odd.clone() };
            commit(&mut w, put("a", "known").put(foreign));
            let shown = store.shown();
            assert_eq!(shown.mode(), SnapshotMode::Shown);
            assert!(shown.get(&key("a")).is_some());
            assert!(shown.get(&key("u")).is_none(), "shown to nobody");
            assert_eq!(shown.scan(&T, b"").len(), 1);
            let raw = store.snapshot();
            assert_eq!(raw.get(&key("u")).unwrap().body, odd, "Replica and export still carry the bytes");
            assert_eq!(raw.unknown_rows().count(), 1);
            assert_eq!(raw.raw_rows().count(), 2);
            // The feed tells the row of the unknown kind too (card T8); its kind has no declaration here.
            let page = store.read_feed(b"hook", 10).unwrap();
            assert_eq!(page.items.iter().map(|i| i.entry.key.clone()).collect::<Vec<_>>(), vec![key("a"), key("u")]);
            assert!(store.kind(&page.items[1].entry.kind).is_none());
            ops(&mut w, vec![Op::Acknowledge { reader: b"hook".to_vec(), through: page.through, at: Moment(1) }]).unwrap();
        }
        // Kept untouched across a restart; the table of kinds is kept too.
        let (store, mut w) = open(dir.path(), &fk);
        assert_eq!(store.snapshot().get(&key("u")).unwrap().body, odd);
        assert!(store.shown().get(&key("u")).is_none());
        // Its declaration arrives: the row is shown. The reader was told of it already, so it
        // stays at its place and nothing is told again (card T8: a pack's install moves no reader).
        let note = KindDecl::new(UNKNOWN, T, Shape::Record).stays_on_one_machine("a test of a kind that stays");
        let before = store.snapshot();
        let c = w.set_kinds(&table_of(vec![KindDecl::new(K, T, Shape::Table), note])).unwrap();
        assert_eq!(c.seq, before.seq());
        assert_eq!(store.shown().get(&key("u")).unwrap().body, odd);
        assert!(store.read_feed(b"hook", 10).unwrap().items.is_empty());
        // The travel class is data the Store keeps for others to read.
        assert!(!store.kind(&UNKNOWN).unwrap().travels());
        assert!(store.kind(&K).unwrap().travels());
    }
}

// ---------------------------------------------------------------------------------------------
// ST-8
// ---------------------------------------------------------------------------------------------

fn resync(reader: &[u8], through: u64, at: u64) -> Op {
    Op::Resync { reader: reader.to_vec(), through, at: Moment(at) }
}
fn ack(reader: &[u8], through: u64, at: u64) -> Op {
    Op::Acknowledge { reader: reader.to_vec(), through, at: Moment(at) }
}

#[test]
fn st_8_a_cursor_never_moves_back() {
    let (store, mut w) = Store::open_in_memory();
    assert_eq!(store.read_feed(b"r", 10).unwrap_err().word, words::NO_CURSOR);
    assert_eq!(ops(&mut w, vec![ack(b"r", 0, 0)]).unwrap_err().word, words::NO_CURSOR);
    ops(&mut w, vec![resync(b"r", 0, 0)]).unwrap();
    for v in ["1", "2", "3"] {
        commit(&mut w, put(v, v));
    }
    ops(&mut w, vec![ack(b"r", 3, 5)]).unwrap();
    assert_eq!(ops(&mut w, vec![ack(b"r", 2, 6)]).unwrap_err().word, words::CURSOR_BACK);
    assert_eq!(ops(&mut w, vec![ack(b"r", 99, 6)]).unwrap_err().word, words::CURSOR_AHEAD);
    // The same place again only says when the reader was last seen.
    ops(&mut w, vec![ack(b"r", 3, 7)]).unwrap();
    assert_eq!(store.cursor(b"r"), Some(Cursor { through: 3, at: Moment(7) }));
    // A reader at a place does not resync: the table has no such move.
    assert_eq!(ops(&mut w, vec![resync(b"r", 5, 8)]).unwrap_err().word, WORD_NO_SUCH_MOVE);
}

#[test]
fn st_8_a_reader_past_the_kept_feed_is_told_of_the_gap_and_resyncs_without_a_hole() {
    for d in disks() {
        let open = |dir: &Path, fk: &Arc<FileKey>| d.open(dir, fk);
        let fk = Arc::new(FileKey::generate());
        let dir = tempfile::tempdir().unwrap();
        {
            let (store, mut w) = open(dir.path(), &fk);
            w.set_kinds(&known()).unwrap();
            ops(&mut w, vec![resync(b"slow", 0, 0), resync(b"live", 0, 0)]).unwrap(); // commit 1
            commit(&mut w, put("a", "1")); // 2
            commit(&mut w, put("b", "2")); // 3
            ops(&mut w, vec![ack(b"live", 3, 1_000)]).unwrap(); // 4
            // Retention 1,000 ms at 1,500: "slow" lay idle 1,500 ms and holds nothing back; "live"
            // holds the feed at its place.
            assert_eq!(w.prune_feed(Moment(1_500), 1_000).unwrap(), 3);
            assert_eq!(store.feed_pruned_through(), 3);
            assert!(store.feed_since(0).is_empty());
            assert_eq!(store.read_feed(b"slow", 10).unwrap_err().word, words::FEED_GAP);
            assert_eq!(ops(&mut w, vec![ack(b"slow", 4, 1_600)]).unwrap_err().word, words::FEED_GAP);
            let page = store.read_feed(b"live", 10).unwrap();
            assert_eq!((page.items.len(), page.through), (0, 4));
            // A prune never moves back, whatever retention is handed in later.
            assert_eq!(w.prune_feed(Moment(1_600), u64::MAX).unwrap(), 3);
        }
        // The gap is kept on disk: a longer retention cannot hide what was lost.
        let (store, mut w) = open(dir.path(), &fk);
        assert_eq!(store.read_feed(b"slow", 10).unwrap_err().word, words::FEED_GAP);
        // A state older than the kept feed does not mend the gap.
        assert_eq!(ops(&mut w, vec![resync(b"slow", 2, 2_000)]).unwrap_err().word, words::FEED_GAP);
        // A fresh state, and a cursor at its moment.
        let fresh = store.snapshot();
        commit(&mut w, put("c", "3")); // 5: after the state was taken, before the resync
        ops(&mut w, vec![resync(b"slow", fresh.seq(), 2_000)]).unwrap(); // 6
        commit(&mut w, put("d", "4")); // 7
        assert_eq!(value(&fresh, "a").as_deref(), Some("1"));
        assert_eq!(value(&fresh, "b").as_deref(), Some("2"));
        let page = store.read_feed(b"slow", 10).unwrap();
        let seen: Vec<_> = page.items.iter().map(|i| i.entry.key.clone()).collect();
        assert_eq!(seen, vec![key("c"), key("d")], "no change falls between the state and the feed");
        assert_eq!(page.through, 7);
    }
}

#[test]
fn st_8_a_page_ends_on_a_commit_and_carries_what_the_gate_narrows_by() {
    let (store, mut w) = Store::open_in_memory();
    w.set_kinds(&known()).unwrap();
    ops(&mut w, vec![resync(b"r", 0, 0)]).unwrap(); // 1
    let room = Place { project: Axis::One(Id::of(P, &[b"room"])), ..place() };
    let in_room = Draft { place: room, ..draft("x", "x") };
    commit(&mut w, put("a", "1").put(draft("b", "2")).put(in_room)); // 2
    commit(&mut w, Batch::new().delete(key("x"))); // 3
    let first = store.read_feed(b"r", 1).unwrap();
    assert_eq!((first.items.len(), first.through), (3, 2), "a whole commit, never part of one");
    ops(&mut w, vec![ack(b"r", first.through, 1)]).unwrap();
    let second = store.read_feed(b"r", 1).unwrap();
    assert_eq!(second.items.len(), 1);
    let gone = &second.items[0];
    assert!(gone.entry.deleted);
    assert_eq!(gone.place, room, "a delete carries the place of the row that went");
    assert_eq!(gone.written, stamp().when);
}

// ---------------------------------------------------------------------------------------------
// Large bytes beside the rows
// ---------------------------------------------------------------------------------------------

#[test]
fn large_bytes_stay_while_a_row_uses_them_and_go_with_the_last() {
    for d in disks() {
        let open = |dir: &Path, fk: &Arc<FileKey>| d.open(dir, fk);
        let fk = Arc::new(FileKey::generate());
        let dir = tempfile::tempdir().unwrap();
        let bytes = b"LARGE-BYTES-OF-A-FILE".repeat(64);
        let (store, mut w) = open(dir.path(), &fk);
        let h = w.stage_blob(&bytes).unwrap();
        assert_eq!(h, BlobHash::of(&bytes));
        let file = dir.path().join(BLOB_FOLDER).join(h.to_hex());
        assert!(file.exists());
        assert!(!any_file_holds(dir.path(), b"LARGE-BYTES"), "sealed with the file key");
        let with = |k: &str| {
            let mut c = Change::from_batch(put(k, "has a file"), &stamp());
            c.ops.push(Op::UseBlob { hash: h });
            c
        };
        let without = |k: &str| {
            let mut c = Change::from_batch(Batch::new().delete(key(k)), &stamp());
            c.ops.push(Op::DropBlob { hash: h });
            c
        };
        w.apply(with("r1")).unwrap();
        w.apply(with("r2")).unwrap();
        assert_eq!(store.blob_uses(&h), 2);
        assert_eq!(store.blob(&h).unwrap().as_deref(), Some(&bytes[..]));
        w.apply(without("r1")).unwrap();
        assert!(file.exists(), "another row still uses the bytes");
        assert_eq!(store.blob_uses(&h), 1);
        w.apply(without("r2")).unwrap();
        assert!(!file.exists(), "the last use took the bytes with it");
        assert_eq!(store.blob(&h).unwrap(), None);
        assert_eq!(w.apply(without("r2")).unwrap_err().word, words::BLOB_NOT_IN_USE);
        assert_eq!(w.apply(with("r3")).unwrap_err().word, words::BLOB_MISSING);
        // Bytes staged for a commit that never landed are gone at the next open.
        let orphan = w.stage_blob(b"never used").unwrap();
        assert!(dir.path().join(BLOB_FOLDER).join(orphan.to_hex()).exists());
        drop((store, w));
        let (_store, _w) = open(dir.path(), &fk);
        assert!(!dir.path().join(BLOB_FOLDER).join(orphan.to_hex()).exists());
    }
}
