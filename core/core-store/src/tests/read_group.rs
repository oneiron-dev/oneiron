//! A group of waiting commits on the disk (row read-receipts-reach-disk-as-one-group): plain reads whose records
//! waited, then a write, in ONE frame of the journal. An open reads that frame whole or not at all, at every byte it
//! may be cut at and at every step of the commit that writes it, and keeps every commit before it.

use super::*;
use std::collections::BTreeMap;
use std::sync::Mutex;

/// The commits that wait, then the write their frame ends with.
const READS: [&str; 3] = ["r1", "r2", "r3"];
const WRITE: &str = "w";
/// The head of a frame of the journal: the length, the check of the length, and the hash of the sealed bytes.
const FRAME_HEAD: usize = 4 + 4 + 32;

/// A commit whose record waits: published at once, and not on the disk.
fn wait(store: &Store, w: &mut WriteHandle, dir: &Path, k: &str) {
    let before = journal_len(dir);
    let landed = w
        .apply_or_wait(Change::from_batch(put(k, "read"), &stamp()))
        .unwrap();
    assert!(matches!(landed, Landed::Waiting(_)), "{k} waits");
    assert_eq!(
        value(&store.snapshot(), k).as_deref(),
        Some("read"),
        "{k} is published at once"
    );
    assert_eq!(journal_len(dir), before, "{k} is not appended");
}

/// The three plain reads, then the write: one frame.
fn group(store: &Store, w: &mut WriteHandle, dir: &Path) {
    for k in READS {
        wait(store, w, dir, k);
    }
    assert_eq!(store.durable_seq(), 1, "the reads wait");
    commit(w, put(WRITE, "write"));
    assert_eq!(store.durable_seq(), 5, "the write took the reads with it");
}

/// One plain commit: one frame of a `Record::Commit`.
fn plain(_: &Store, w: &mut WriteHandle, _: &Path) {
    commit(w, put("p", "plain"));
}

/// A folder holding one commit of "a", then the frame `last` writes: the folder, where that frame begins, and the
/// journal's bytes.
fn written(
    fk: &Arc<FileKey>,
    last: fn(&Store, &mut WriteHandle, &Path),
) -> (tempfile::TempDir, usize, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut w) = open(dir.path(), fk);
    commit(&mut w, put("a", "1"));
    let begins = journal_len(dir.path()) as usize;
    last(&store, &mut w, dir.path());
    drop((store, w));
    let bytes = std::fs::read(dir.path().join(JOURNAL_FILE)).unwrap();
    (dir, begins, bytes)
}

/// A copy of a store's folder, kept in memory: the journal engine reads and writes it as it does the folder, with
/// no flush to wait for (each prefix opens, commits and opens again).
#[derive(Clone, Default)]
struct KeptFolder(Arc<Mutex<BTreeMap<String, Vec<u8>>>>);

impl KeptFolder {
    /// The files of the folder on disk, the journal in it replaced by `journal`.
    fn copy_of(folder: &Path, journal: &[u8]) -> KeptFolder {
        let mut files = BTreeMap::new();
        for entry in std::fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_file() {
                files.insert(
                    entry.file_name().to_string_lossy().into_owned(),
                    std::fs::read(entry.path()).unwrap(),
                );
            }
        }
        files.insert(JOURNAL_FILE.to_string(), journal.to_vec());
        KeptFolder(Arc::new(Mutex::new(files)))
    }
    fn open(&self, fk: &Arc<FileKey>) -> Result<(Store, WriteHandle), Refusal> {
        (JOURNAL.open_on)(Arc::new(self.clone()), fk.clone(), BUILD)
    }
    fn files(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Vec<u8>>> {
        self.0.lock().unwrap()
    }
}

impl StoreFiles for KeptFolder {
    fn read(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        Ok(self.files().get(name).cloned())
    }
    fn exists(&self, name: &str) -> std::io::Result<bool> {
        Ok(self.files().contains_key(name))
    }
    fn list(&self, under: &str) -> std::io::Result<Vec<String>> {
        let prefix = if under.is_empty() {
            String::new()
        } else {
            format!("{under}/")
        };
        let names = self
            .files()
            .keys()
            .filter_map(|name| {
                name.strip_prefix(&prefix)
                    .filter(|n| !n.contains('/'))
                    .map(str::to_string)
            })
            .collect();
        Ok(names)
    }
    fn make_folder(&self, _: &str) -> std::io::Result<()> {
        Ok(())
    }
    fn write_new(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        self.files().insert(name.to_string(), bytes.to_vec());
        Ok(())
    }
    fn append(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        self.files()
            .entry(name.to_string())
            .or_default()
            .extend_from_slice(bytes);
        Ok(())
    }
    fn flush(&self, _: &str) -> std::io::Result<()> {
        Ok(())
    }
    fn cut(&self, name: &str, len: u64) -> std::io::Result<()> {
        self.files()
            .entry(name.to_string())
            .or_default()
            .truncate(len as usize);
        Ok(())
    }
    fn rename(&self, from: &str, to: &str) -> std::io::Result<()> {
        let mut files = self.files();
        let bytes = files.remove(from).ok_or(std::io::ErrorKind::NotFound)?;
        files.insert(to.to_string(), bytes);
        Ok(())
    }
    fn remove(&self, name: &str) -> std::io::Result<()> {
        self.files().remove(name);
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
}

/// What an open of a copy of the folder made of a journal cut so.
#[derive(Debug, PartialEq)]
enum Reopened {
    Refused(Name),
    /// It opened; true when the last frame's commits are there.
    Opened(bool),
}

/// Opens a copy of `folder` whose journal is `journal`: the commit of "a" is there, the commits of `keys` are there
/// all or none, and the writer goes on (a commit after the open is there at the next open).
fn reopen(folder: &Path, fk: &Arc<FileKey>, journal: &[u8], keys: &[&str]) -> Reopened {
    let copy = KeptFolder::copy_of(folder, journal);
    let (store, mut w) = match copy.open(fk) {
        Ok(opened) => opened,
        Err(refusal) => return Reopened::Refused(refusal.word),
    };
    let v = store.snapshot();
    assert_eq!(
        value(&v, "a").as_deref(),
        Some("1"),
        "the commit before the frame"
    );
    let there: Vec<bool> = keys.iter().map(|k| v.get(&key(k)).is_some()).collect();
    let landed = there.iter().all(|t| *t);
    assert!(
        landed || there.iter().all(|t| !t),
        "the frame's commits whole or none: {there:?}"
    );
    assert_eq!(v.seq(), if landed { 1 + keys.len() as u64 } else { 1 });
    commit(&mut w, put("next", "2"));
    drop((store, w));
    let (store, _w) = copy.open(fk).unwrap();
    assert_eq!(
        value(&store.snapshot(), "next").as_deref(),
        Some("2"),
        "the writer goes on"
    );
    Reopened::Opened(landed)
}

/// The journal of `bytes`, its last frame (from `begins`) cut after `k` of its bytes and the rest of it zeros.
fn zeroed(bytes: &[u8], begins: usize, k: usize) -> Vec<u8> {
    let mut cut = bytes[..begins + k].to_vec();
    cut.resize(bytes.len(), 0);
    cut
}

/// The byte of a frame of `to` bytes cut as a frame of `from` bytes is cut after `k`: the same byte of the head, or
/// the same share of the sealed bytes (a cut before the end stays before it).
fn same_cut(k: usize, from: usize, to: usize) -> usize {
    match k {
        k if k <= FRAME_HEAD => k,
        k if k == from => to,
        k => (FRAME_HEAD + (k - FRAME_HEAD) * (to - FRAME_HEAD) / (from - FRAME_HEAD)).min(to - 1),
    }
}

#[test]
fn a_read_group_reopens_whole_or_not_at_every_frame_prefix() {
    let fk = Arc::new(FileKey::generate());
    let (dir, begins, bytes) = written(&fk, group);
    let frame = bytes.len() - begins;
    let keys: Vec<&str> = READS.into_iter().chain([WRITE]).collect();
    // (i) Every prefix: a frame cut short is a torn tail, cut away; the whole frame is every commit of the group.
    for k in 0..=frame {
        assert_eq!(
            reopen(dir.path(), &fk, &bytes[..begins + k], &keys),
            Reopened::Opened(k == frame),
            "the group cut after {k} of {frame} bytes"
        );
    }
    // (ii) Every prefix with zeros up to the full length, as a frame of one plain commit cut the same way reads.
    let (plain_dir, plain_begins, plain_bytes) = written(&fk, plain);
    let plain_frame = plain_bytes.len() - plain_begins;
    for k in 0..=frame {
        let as_group = reopen(dir.path(), &fk, &zeroed(&bytes, begins, k), &keys);
        let p = same_cut(k, frame, plain_frame);
        let as_plain = reopen(
            plain_dir.path(),
            &fk,
            &zeroed(&plain_bytes, plain_begins, p),
            &["p"],
        );
        assert_eq!(
            as_group, as_plain,
            "the group cut after {k} of {frame} bytes, the plain commit after {p} of {plain_frame}"
        );
        // q213, 14 Dec 19:46: "Yeah, obviously we have to be able to auto-restore the world. Your suggestion is fine."
        // A zero-filled cut must open just like the true prefix, whole only at the end.
        assert_eq!(
            (as_group, as_plain),
            (
                Reopened::Opened(k == frame),
                Reopened::Opened(p == plain_frame)
            ),
            "zero-filled group after {k} of {frame} bytes, plain commit after {p} of {plain_frame}"
        );
    }
}

#[test]
fn a_read_group_lands_whole_or_not_at_each_commit_step() {
    let fk = Arc::new(FileKey::generate());
    assert_eq!(WriteHandle::COMMIT_STEPS, 7);
    for n in 1..=WriteHandle::COMMIT_STEPS {
        let step = WriteHandle::commit_step_name(n).unwrap();
        let dir = tempfile::tempdir().unwrap();
        {
            let (store, mut w) = open(dir.path(), &fk);
            commit(&mut w, put("a", "1"));
            for k in READS {
                wait(&store, &mut w, dir.path(), k);
            }
            // Checked is the write's; sealed, part written, written and synced the group's frame; published and blobs
            // freed the write's again.
            assert!(w.stop_after_step(n));
            assert_eq!(
                w.apply(Change::from_batch(put(WRITE, "write"), &stamp()))
                    .unwrap_err()
                    .word,
                words::STOPPED,
                "step {n} ({step})"
            );
            let cut = journal_len(dir.path());
            drop(w);
            assert_eq!(
                journal_len(dir.path()),
                cut,
                "step {n} ({step}): the drop of a store cut there writes nothing"
            );
            drop(store);
        }
        let (store, mut w) = open(dir.path(), &fk);
        let v = store.snapshot();
        assert_eq!(
            value(&v, "a").as_deref(),
            Some("1"),
            "step {n} ({step}): the commit before the group"
        );
        let reads: Vec<bool> = READS.iter().map(|k| v.get(&key(k)).is_some()).collect();
        let landed = reads.iter().all(|r| *r);
        assert!(
            landed || reads.iter().all(|r| !r),
            "step {n} ({step}): the reads whole or none: {reads:?}"
        );
        assert_eq!(
            v.get(&key(WRITE)).is_some(),
            landed,
            "step {n} ({step}): the write with its group"
        );
        assert_eq!(
            landed,
            n >= JOURNAL.lands_from_commit_step,
            "step {n} ({step})"
        );
        assert_eq!(v.seq(), if landed { 5 } else { 1 }, "step {n} ({step})");
        commit(&mut w, put("e", "5"));
        drop((store, w));
        let (store, _w) = open(dir.path(), &fk);
        assert_eq!(
            value(&store.snapshot(), "e").as_deref(),
            Some("5"),
            "step {n} ({step}): the writer goes on"
        );
    }
}
