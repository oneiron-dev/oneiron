//! Security fix-hold proofs for `a-vault-is-larger-than-its-memory` (findings 1, 2, 4, 5, 6).

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_rows::store::{ByteRange, Draft, Op, Row, RowIndex};
use core_rows::words::{Counted, TABLE_LIST};
use core_secret::FileKey;
use core_store::{
    Carrier, Change, FolderFiles, LockTaken, RowKey, Stamp, Store, StoreFiles, StoreStep, View,
    WriteHandle, unpack, words,
};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, ErrorKind, Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use tempfile::tempdir;

const TEST: Purpose = Purpose::new("test.a_vault_larger_than_its_memory_holds");
const BUILD: &str = "test-build";
const NOTE: Name = Name::new("notes.note");
const TABLE_A: Name = Name::new("holds.a");
const TABLE_B: Name = Name::new("holds.b");
const TABLE_C: Name = Name::new("holds.c");
const BY_TAG: Name = Name::new("notes.by_tag");
const READER: &[u8] = b"a feed reader";

/// Deterministic PRNG (splitmix64).
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        let words = std::iter::repeat_with(|| self.next().to_le_bytes());
        words.take(len.div_ceil(8)).flatten().take(len).collect()
    }
}

fn id(label: &[u8]) -> Id {
    Id::of(TEST, &[label])
}

fn place() -> Place {
    Place::whole_world(id(b"vault"))
}

fn stamp(when: u64) -> Stamp {
    Stamp {
        who: id(b"who"),
        when: Moment(when),
        basis: id(b"basis"),
        machine: id(b"machine"),
    }
}

fn row_key(table: &Name, n: u64) -> RowKey {
    RowKey::new(table.clone(), n.to_be_bytes().to_vec())
}

fn row(table: &Name, random: &mut Random, len: usize, when: u64) -> Row {
    Row::new(table.clone(), place(), stamp(when), random.bytes(len))
}

fn put(table: &Name, n: u64, row: Row) -> Op {
    Op::Put {
        key: row_key(table, n),
        row,
    }
}

fn apply(w: &mut WriteHandle, ops: Vec<Op>) -> u64 {
    w.apply(Change {
        expects: Vec::new(),
        ops,
    })
    .expect("the change lands")
    .seq
}

fn open(dir: &Path, key: &Arc<FileKey>) -> (Store, WriteHandle) {
    Store::open(dir, key.clone(), BUILD).expect("the store opens")
}

fn by_tag() -> RowIndex {
    fn keys(row: &Row) -> BTreeSet<Vec<u8>> {
        row.body
            .first()
            .map(|tag| vec![tag & 15])
            .into_iter()
            .collect()
    }
    RowIndex {
        name: BY_TAG,
        table: NOTE,
        keys,
    }
}

fn page_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.starts_with("oneiron.pages."))
        .collect();
    names.sort();
    names
}

/// Byte span of the page payload (between front+head and index) of a small page file with no dictionary.
fn page_span(bytes: &[u8]) -> (usize, usize) {
    // Front layout (`pages/file.rs`): 8 magic + 16 name + 4 head_len + 8 index_at + 4 index_len + 4 check = 44.
    let head_len = u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as usize;
    let index_at = u64::from_le_bytes(bytes[28..36].try_into().unwrap()) as usize;
    (44 + head_len, index_at)
}

/// Flips one byte inside the page payload of `path` (leaving front, head and index intact) and returns its offset.
fn corrupt_page_byte(path: &Path) -> usize {
    let mut bytes = std::fs::read(path).unwrap();
    let (start, end) = page_span(&bytes);
    assert!(end > start, "page file holds at least one page byte");
    let at = (start + end) / 2;
    bytes[at] ^= 0x10;
    std::fs::write(path, &bytes).unwrap();
    at
}

fn flip_byte(path: &Path, at: usize) {
    let mut bytes = std::fs::read(path).unwrap();
    bytes[at] ^= 0x10;
    std::fs::write(path, &bytes).unwrap();
}

/// A word-index list row (`memory.index.row`) indexing `target` under `term`, packed into the words file.
fn word_list_row(target: &RowKey, term: Id) -> (RowKey, Row) {
    type ListHeader = (RowKey, Place, Moment, u8, Vec<()>);
    type ListBody = (
        ListHeader,
        Vec<Id>,
        Option<u32>,
        Vec<(Id, Id)>,
        bool,
        Option<Counted>,
    );
    let mut encoded_key = target.table.as_str().as_bytes().to_vec();
    encoded_key.push(0);
    encoded_key.extend_from_slice(&target.key);
    let header: ListHeader = (target.clone(), place(), Moment(1), 0, Vec::new());
    let counted = Counted {
        length: [1, 0, 0, 0],
        frequency: vec![[1, 0, 0, 0]],
    };
    let body: ListBody = (header, vec![term], Some(1), Vec::new(), true, Some(counted));
    Draft::of(
        RowKey::new(TABLE_LIST, encoded_key),
        TABLE_LIST,
        place(),
        &body,
    )
    .stamped(&stamp(1))
}

/// `StoreFiles` wrapper over `FolderFiles` that fails the next `fail_reads` page reads (`read_each_at`).
struct FailFiles {
    inner: FolderFiles,
    fail_reads: Arc<AtomicUsize>,
    read_only_journal: bool,
}

impl FailFiles {
    fn new(dir: &Path, fail_reads: Arc<AtomicUsize>) -> Arc<Self> {
        Arc::new(Self {
            inner: FolderFiles::new(dir),
            fail_reads,
            read_only_journal: false,
        })
    }
}

impl StoreFiles for FailFiles {
    fn read(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        self.inner.read(name)
    }
    fn read_in_blocks(&self, name: &str) -> io::Result<Option<Box<dyn Read + Send>>> {
        self.inner.read_in_blocks(name)
    }
    fn read_at(&self, name: &str, from: u64, len: usize) -> io::Result<Option<Vec<u8>>> {
        self.inner.read_at(name, from, len)
    }
    fn read_each_at(
        &self,
        name: &str,
        stretches: &[(u64, usize)],
    ) -> io::Result<Option<Vec<Vec<u8>>>> {
        if name.starts_with("oneiron.pages.")
            && self
                .fail_reads
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                .is_ok()
        {
            return Err(io::Error::new(ErrorKind::Other, "injected page read fault"));
        }
        self.inner.read_each_at(name, stretches)
    }
    fn len_of(&self, name: &str) -> io::Result<Option<u64>> {
        self.inner.len_of(name)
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
    fn write_new_beside(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.inner.write_new_beside(name, bytes)
    }
    fn stream_new_beside(
        &self,
        name: &str,
        prefix: &mut [u8],
        body: &mut dyn FnMut(&mut dyn Write, &mut [u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        self.inner.stream_new_beside(name, prefix, body)
    }
    fn follow(&self, name: &str) -> io::Result<Option<Box<dyn Read + Send>>> {
        self.inner.follow(name)
    }
    fn append(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        if self.read_only_journal && name == "oneiron.journal" {
            return Err(ErrorKind::ReadOnlyFilesystem.into());
        }
        self.inner.append(name, bytes)
    }
    fn flush(&self, name: &str) -> io::Result<()> {
        self.inner.flush(name)
    }
    fn cut(&self, name: &str, len: u64) -> io::Result<()> {
        if self.read_only_journal && name == "oneiron.journal" {
            return Err(ErrorKind::ReadOnlyFilesystem.into());
        }
        self.inner.cut(name, len)
    }
    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        self.inner.rename(from, to)
    }
    fn remove(&self, name: &str) -> io::Result<()> {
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
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, Refusal> {
        self.inner.lock_writer()
    }
    fn lock_writer_beside_another(&self) -> Result<LockTaken, Refusal> {
        self.inner.lock_writer_beside_another()
    }
    fn folder(&self) -> Option<&Path> {
        self.inner.folder()
    }
    fn step_done(&self, step: StoreStep) -> io::Result<()> {
        self.inner.step_done(step)
    }
    fn call_ended(&self) {
        self.inner.call_ended()
    }
}

// ---------------------------------------------------------------------------------------------
// Finding 1: an unreadable page at open or scrub deletes no large bytes
// ---------------------------------------------------------------------------------------------

#[test]
fn an_unreadable_page_at_open_deletes_no_large_bytes_and_the_open_says_so() {
    let key = Arc::new(FileKey::generate());
    let dir = tempdir().unwrap();
    let blob_a = b"large bytes alpha still in use".to_vec();
    let blob_b = b"large bytes beta still in use".to_vec();
    let blob_unused = b"staged large bytes not bound".to_vec();
    let (h_a, h_b, h_unused) = {
        let (_store, mut w) = open(dir.path(), &key);
        let h_a = w.stage_blob(&blob_a).unwrap();
        let h_b = w.stage_blob(&blob_b).unwrap();
        let mut r = Random(11);
        apply(
            &mut w,
            vec![
                put(&NOTE, 1, row(&NOTE, &mut r, 64, 1)),
                Op::UseBlobFor {
                    key: row_key(&NOTE, 1),
                    hash: h_a,
                },
                put(&NOTE, 2, row(&NOTE, &mut r, 64, 2)),
                Op::UseBlobFor {
                    key: row_key(&NOTE, 2),
                    hash: h_b,
                },
            ],
        );
        w.compact().unwrap();
        let h_unused = w.stage_blob(&blob_unused).unwrap();
        (h_a, h_b, h_unused)
    };

    let blob_path = |h: core_store::BlobHash| dir.path().join("blobs").join(h.to_hex());
    assert!(blob_path(h_a).exists() && blob_path(h_b).exists() && blob_path(h_unused).exists());

    // Corrupt the single page holding `PART_BLOB_USES` (front, head and index stay whole).
    let files = page_files(dir.path());
    assert_eq!(files.len(), 1);
    let page_file = dir.path().join(&files[0]);
    let at = corrupt_page_byte(&page_file);

    // Open must refuse with `store.damaged` and delete NOT ONE blob file.
    let refusal = Store::open(dir.path(), key.clone(), BUILD)
        .err()
        .expect("an unreadable blob-uses page refuses the open");
    assert_eq!(refusal.word, words::DAMAGED, "{refusal}");
    assert!(
        blob_path(h_a).exists(),
        "blob A must stay on disk when open cannot prove it unused"
    );
    assert!(
        blob_path(h_b).exists(),
        "blob B must stay on disk when open cannot prove it unused"
    );
    assert!(
        blob_path(h_unused).exists(),
        "no blob file is deleted before every count is read whole"
    );

    // Restoring the byte lets the open succeed, sweep the genuinely unused blob, and read both in-use blobs.
    flip_byte(&page_file, at);
    let (store, mut w) = open(dir.path(), &key);
    assert_eq!(store.blob(&h_a).unwrap(), Some(blob_a));
    assert_eq!(store.blob(&h_b).unwrap(), Some(blob_b));
    assert!(!blob_path(h_unused).exists());

    // The same in `scrub`: an unreadable blob-uses page refuses the scrub and deletes no blob.
    w.hold_pages_under(Some(1));
    flip_byte(&page_file, at);
    let refusal = w
        .scrub()
        .expect_err("scrub refuses when a blob-uses page cannot be read");
    assert_eq!(refusal.word, words::DAMAGED, "{refusal}");
    assert!(blob_path(h_a).exists() && blob_path(h_b).exists());
}

// ---------------------------------------------------------------------------------------------
// Finding 2: an erase with a reader holding an older (doomed) file leaves no file with the turn
// ---------------------------------------------------------------------------------------------

#[test]
fn an_erase_with_a_reader_holding_an_older_file_leaves_no_file_with_the_erased_turn() {
    const ERASED_BODY: &[u8] = b"ERASED-TURN-DOOMED-CARRIER-9b31";
    let erased_term = id(b"unique-erased-term-9b31");
    let term_bytes = erased_term.to_stored();

    // Case A: no merge needed — only the old file of the words is replaced and doomed while a reader holds it.
    {
        let key = Arc::new(FileKey::generate());
        let dir = tempdir().unwrap();
        let (store, mut w) = open(dir.path(), &key);
        let turn_key = row_key(&NOTE, 1);
        let turn_row = Row::new(NOTE, place(), stamp(1), ERASED_BODY.to_vec());
        let (wl_key, wl_row) = word_list_row(&turn_key, erased_term);
        apply(
            &mut w,
            vec![
                Op::Put {
                    key: turn_key.clone(),
                    row: turn_row.clone(),
                },
                Op::Put {
                    key: wl_key.clone(),
                    row: wl_row,
                },
            ],
        );
        w.compact().unwrap();

        // Take the reader BEFORE the next compaction.
        let reader = store.snapshot();
        assert_eq!(reader.get(&turn_key), Some(turn_row));

        // Compact once more: replaces the words file (dooming the old one while `reader` holds it).
        let mut r = Random(21);
        let (key_2, row_2) = word_list_row(&row_key(&NOTE, 2), id(b"another term"));
        let words_2 = Op::Put {
            key: key_2,
            row: row_2,
        };
        apply(
            &mut w,
            vec![put(&NOTE, 2, row(&NOTE, &mut r, 64, 2)), words_2],
        );
        w.compact().unwrap();

        let before = unpack(&FolderFiles::new(dir.path()), &key).unwrap();
        assert!(
            !before.unlisted.is_empty(),
            "the doomed words file stays on disk while reader holds it"
        );
        assert!(
            store
                .old_carriers()
                .unwrap()
                .iter()
                .any(|c| matches!(c, Carrier::Pages { .. })),
            "old_carriers names the doomed file"
        );

        let since = store.snapshot().seq();
        apply(
            &mut w,
            vec![
                Op::Delete {
                    key: turn_key.clone(),
                },
                Op::Delete { key: wl_key },
            ],
        );
        w.compact_erasing(since).expect("the erase completes");

        let after = unpack(&FolderFiles::new(dir.path()), &key).unwrap();
        assert_eq!(after.unopened, 0);
        assert!(
            after.unlisted.is_empty(),
            "no doomed file remains in the folder: {:?}",
            after.unlisted
        );
        assert!(!after.holds(ERASED_BODY), "no file holds the erased body");
        assert!(!after.holds(&term_bytes), "no file holds the erased words");

        assert_eq!(reader.get(&turn_key), None);
        assert_eq!(
            reader.fault().expect("reader let go").word,
            words::MOMENT_GONE
        );
    }

    // Case B: a merge replaces and dooms the old rows file AND words file while a reader holds them.
    {
        let key = Arc::new(FileKey::generate());
        let dir = tempdir().unwrap();
        let (store, mut w) = open(dir.path(), &key);
        let mut r = Random(22);
        let turn_key = row_key(&NOTE, 5);
        let turn_row = Row::new(NOTE, place(), stamp(1), ERASED_BODY.to_vec());
        let (wl_key, wl_row) = word_list_row(&turn_key, erased_term);
        apply(
            &mut w,
            vec![
                Op::Put {
                    key: turn_key.clone(),
                    row: turn_row.clone(),
                },
                Op::Put {
                    key: wl_key.clone(),
                    row: wl_row,
                },
            ],
        );
        w.compact().unwrap();

        // Take the reader BEFORE the later compactions and merge.
        let reader = store.snapshot();
        assert_eq!(reader.get(&turn_key), Some(turn_row));

        for round in 1..=5u64 {
            let mut ops = Vec::new();
            for i in 0..20u64 {
                ops.push(put(&NOTE, round * 100 + i, row(&NOTE, &mut r, 120, round)));
            }
            apply(&mut w, ops);
            w.compact().unwrap();
        }

        let before = unpack(&FolderFiles::new(dir.path()), &key).unwrap();
        assert!(
            !before.unlisted.is_empty(),
            "merged rows file and old words file are doomed while reader lives"
        );
        assert!(
            store
                .old_carriers()
                .unwrap()
                .iter()
                .any(|c| matches!(c, Carrier::Pages { .. })),
            "old_carriers names the doomed files even when the list merged to one file"
        );

        let since = store.snapshot().seq();
        apply(
            &mut w,
            vec![
                Op::Delete {
                    key: turn_key.clone(),
                },
                Op::Delete { key: wl_key },
            ],
        );
        w.compact_erasing(since).expect("the erase completes");

        let after = unpack(&FolderFiles::new(dir.path()), &key).unwrap();
        assert_eq!(after.unopened, 0);
        assert!(
            after.unlisted.is_empty(),
            "every doomed file was removed at once: {:?}",
            after.unlisted
        );
        assert!(!after.holds(ERASED_BODY));
        assert!(!after.holds(&term_bytes));

        assert_eq!(reader.get(&turn_key), None);
        assert_eq!(
            reader.fault().expect("reader let go").word,
            words::MOMENT_GONE
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Finding 4: after a merge the tick compacts by the threshold and open replays a bounded log
// ---------------------------------------------------------------------------------------------

#[test]
fn after_a_merge_the_tick_compacts_by_the_threshold_and_the_open_replays_a_bounded_log() {
    let key = Arc::new(FileKey::generate());
    let dir = tempdir().unwrap();
    let mut model: BTreeMap<RowKey, Row> = BTreeMap::new();
    let mut r = Random(44);
    let threshold: u64 = 16 * 1024;

    {
        let (_store, mut w) = open(dir.path(), &key);
        // Build 4 files of 300 rows each, then a 5th compaction that merges all of them into one large file.
        for batch in 0..5u64 {
            for chunk in 0..30u64 {
                let mut ops = Vec::new();
                for j in 0..10u64 {
                    let n = batch * 300 + chunk * 10 + j;
                    let value = row(&NOTE, &mut r, 120, n);
                    model.insert(row_key(&NOTE, n), value.clone());
                    ops.push(put(&NOTE, n, value));
                }
                apply(&mut w, ops);
            }
            w.compact().unwrap();
        }
        let merged_bytes = w.image_bytes();
        assert!(
            merged_bytes > threshold * 6,
            "merged file ({merged_bytes}) is far larger than threshold ({threshold})"
        );

        // Write just past `threshold` (still far below `merged_bytes`).
        let mut next_n = 2_000u64;
        while w.log_bytes() <= threshold {
            let value = row(&NOTE, &mut r, 1_500, next_n);
            model.insert(row_key(&NOTE, next_n), value.clone());
            apply(&mut w, vec![put(&NOTE, next_n, value)]);
            next_n += 1;
        }
        let log_before = w.log_bytes();
        assert!(
            log_before > threshold && log_before * 4 < merged_bytes,
            "log ({log_before}) is above threshold ({threshold}) and far below merged ({merged_bytes})"
        );

        // The tick's compaction (`compact_past_image_beside`) must begin and compact by `threshold`, not `merged_bytes`.
        assert!(
            w.compact_past_image_beside(threshold).unwrap().is_none(),
            "starts beside the writer"
        );
        let done = loop {
            if let Some(done) = w.compact_past_image_beside(threshold).unwrap() {
                break done;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        };
        assert_eq!(done.log_bytes_before, log_before);
        assert_eq!(w.log_bytes(), 0);

        // The same after a `scrub` (which rewrites the whole vault and sets `image_bytes` to the whole vault).
        w.scrub().unwrap();
        assert!(w.image_bytes() > threshold * 6);
        while w.log_bytes() <= threshold {
            let value = row(&NOTE, &mut r, 1_500, next_n);
            model.insert(row_key(&NOTE, next_n), value.clone());
            apply(&mut w, vec![put(&NOTE, next_n, value)]);
            next_n += 1;
        }
        assert!(w.log_bytes() * 4 < w.image_bytes());
        let done = w
            .compact_past_image(threshold)
            .unwrap()
            .expect("compacts by threshold after scrub too");
        assert!(done.log_bytes_before > threshold);
        assert_eq!(w.log_bytes(), 0);

        // Write a bounded tail (under `threshold`) and close: the next open replays only that bounded log.
        let value = row(&NOTE, &mut r, 1_000, next_n);
        model.insert(row_key(&NOTE, next_n), value.clone());
        apply(&mut w, vec![put(&NOTE, next_n, value)]);
        assert!(w.log_bytes() <= threshold);
    }

    let (store, w) = open(dir.path(), &key);
    assert!(
        w.log_bytes() <= threshold,
        "replayed log ({}) stayed bounded by threshold ({threshold})",
        w.log_bytes()
    );
    let snap = store.snapshot();
    let got: BTreeMap<RowKey, Row> = snap.raw_rows().collect();
    assert!(snap.fault().is_none());
    assert_eq!(got, model);
}

// ---------------------------------------------------------------------------------------------
// Finding 5: an erase stopped midway by an unreadable page leaves a vault that opens whole
// ---------------------------------------------------------------------------------------------

#[test]
fn an_erase_stopped_by_an_unreadable_page_leaves_a_vault_that_opens_whole() {
    let key = Arc::new(FileKey::generate());
    let dir = tempdir().unwrap();
    let mut r = Random(55);
    let mut expected_a: BTreeMap<RowKey, Row> = BTreeMap::new();
    let erased_key = row_key(&TABLE_A, 0);

    let (f0_name, f1_name) = {
        let (_store, mut w) = open(dir.path(), &key);
        // F0 (older): holds the row to erase plus healthy rows in TABLE_A.
        let mut ops = Vec::new();
        for n in 0..50u64 {
            let val = row(&TABLE_A, &mut r, 120, n);
            if n != 0 {
                expected_a.insert(row_key(&TABLE_A, n), val.clone());
            }
            ops.push(put(&TABLE_A, n, val));
        }
        apply(&mut w, ops);
        w.compact().unwrap();
        let after_f0 = page_files(dir.path());
        assert_eq!(after_f0.len(), 1);
        let f0 = after_f0[0].clone();

        // F1 (newer): holds many pages in disjoint TABLE_B so rewriting F0 does not touch F1's damaged page,
        // while `holds_old` scanning F1 after F0 is rewritten hits the damaged page.
        for chunk in 0..60u64 {
            let mut ops = Vec::new();
            for j in 0..10u64 {
                let n = chunk * 10 + j;
                ops.push(put(&TABLE_B, n, row(&TABLE_B, &mut r, 120, 100 + n)));
            }
            apply(&mut w, ops);
        }
        w.compact().unwrap();
        let after_f1 = page_files(dir.path());
        assert_eq!(after_f1.len(), 2);
        let f1 = after_f1.into_iter().find(|name| name != &f0).unwrap();
        (f0, f1)
    };

    // Corrupt a middle page of F1 (head and index stay intact so the store opens).
    corrupt_page_byte(&dir.path().join(&f1_name));

    let extra_c = row(&TABLE_C, &mut r, 80, 999);
    {
        let (store, mut w) = open(dir.path(), &key);
        apply(
            &mut w,
            vec![Op::Delete {
                key: erased_key.clone(),
            }],
        );
        // As the Gate's sweep does (`compact_leaving_no_older` = `compact_erasing(0)`):
        // F0 is rewritten and removed first, then `holds_old` on F1 hits its unreadable page.
        let err = w
            .compact_erasing(0)
            .expect_err("erase stops when F1 hits its unreadable page");
        assert_eq!(err.word, words::DAMAGED, "{err}");
        assert!(
            !dir.path().join(&f0_name).exists(),
            "F0 was already rewritten and removed before F1 stopped the erase"
        );

        // The switched F0' is already published: new snapshots read TABLE_A without `moment_gone`.
        let snap = store.snapshot();
        assert_eq!(snap.get(&erased_key), None);
        for (k, v) in &expected_a {
            assert_eq!(snap.get(k).as_ref(), Some(v));
        }
        assert!(
            snap.fault().is_none(),
            "new snapshots stand on F0' and see no fault: {:?}",
            snap.fault()
        );

        // The next compaction (as the Gate's next tick does) must build on the published list,
        // NEVER naming the already-removed F0.
        apply(&mut w, vec![put(&TABLE_C, 1, extra_c.clone())]);
        w.compact().expect("next compaction succeeds cleanly");
    }

    // Reopening the vault must succeed whole (no `store.damaged` from a missing F0).
    let (store, _w) = open(dir.path(), &key);
    let snap = store.snapshot();
    assert_eq!(snap.get(&erased_key), None);
    for (k, v) in &expected_a {
        assert_eq!(snap.get(k).as_ref(), Some(v));
    }
    assert_eq!(snap.get(&row_key(&TABLE_C, 1)), Some(extra_c));
    assert!(snap.fault().is_none());
}

// ---------------------------------------------------------------------------------------------
// Finding 6: every read on the store's own moment tells its fault, and the cell is per moment
// ---------------------------------------------------------------------------------------------

#[test]
fn a_read_on_the_stores_own_moment_tells_its_fault() {
    let key = Arc::new(FileKey::generate());

    // (a) `keep_index` on a damaged page: keeps no partial index, tells `unread_since`, and next compaction does not name it whole.
    {
        let dir = tempdir().unwrap();
        let mut r = Random(61);
        let mut expected_tag0 = 0usize;
        {
            let (_store, mut w) = open(dir.path(), &key);
            for chunk in 0..60u64 {
                let mut ops = Vec::new();
                for j in 0..10u64 {
                    let n = chunk * 10 + j;
                    let val = row(&NOTE, &mut r, 120, n);
                    if val.body[0] & 15 == 0 {
                        expected_tag0 += 1;
                    }
                    ops.push(put(&NOTE, n, val));
                }
                apply(&mut w, ops);
            }
            w.compact().unwrap();
        }
        let page_file = dir.path().join(&page_files(dir.path())[0]);
        let at = corrupt_page_byte(&page_file);

        {
            let (store, mut w) = open(dir.path(), &key);
            let mark = store.unread_so_far();
            w.keep_index(by_tag());
            assert_eq!(
                store.unread_since(mark).map(|refusal| refusal.word),
                Some(words::DAMAGED),
                "keep_index tells its fault"
            );
            assert!(
                store.snapshot().indexed(&by_tag(), &[0]).is_none(),
                "no partial index is kept"
            );
            // Compact: head must not name `by_tag` as whole.
            apply(
                &mut w,
                vec![put(&TABLE_C, 1, row(&TABLE_C, &mut r, 32, 700))],
            );
            w.compact().unwrap();
        }

        // Restore the byte and reopen: keeping the index now builds the complete index (not a partial one from the head).
        flip_byte(&page_file, at);
        let (store, mut w) = open(dir.path(), &key);
        w.keep_index(by_tag());
        let indexed = store
            .snapshot()
            .indexed(&by_tag(), &[0])
            .expect("index built whole");
        assert_eq!(indexed.len(), expected_tag0);
    }

    // (b) `keep_index` on a pending index (already in files) with an unreadable old row leaves no stale entries trusted.
    {
        let dir = tempdir().unwrap();
        let mut r = Random(62);
        let fail = Arc::new(AtomicUsize::new(0));
        let k0 = row_key(&NOTE, 0);
        let mut body_old = r.bytes(64);
        body_old[0] = 0x01;
        let mut body_new = r.bytes(64);
        body_new[0] = 0x02;
        {
            let (_store, mut w) =
                Store::open_on(FailFiles::new(dir.path(), fail.clone()), key.clone(), BUILD)
                    .unwrap();
            w.keep_index(by_tag());
            apply(
                &mut w,
                vec![Op::Put {
                    key: k0.clone(),
                    row: Row::new(NOTE, place(), stamp(1), body_old),
                }],
            );
            w.compact().unwrap();
            // Update k0 in the journal so reopen marks k0 in `unfiled` with `by_tag` in `pending`.
            apply(
                &mut w,
                vec![Op::Put {
                    key: k0.clone(),
                    row: Row::new(NOTE, place(), stamp(2), body_new),
                }],
            );
        }
        let (store, mut w) =
            Store::open_on(FailFiles::new(dir.path(), fail.clone()), key.clone(), BUILD).unwrap();
        w.hold_pages_under(Some(1));
        fail.store(1, Ordering::SeqCst);
        let mark = store.unread_so_far();
        w.keep_index(by_tag());
        assert_eq!(
            store.unread_since(mark).map(|refusal| refusal.word),
            Some(words::DAMAGED)
        );
        assert!(
            store.snapshot().indexed(&by_tag(), &[1]).is_none(),
            "stale entries from files are not trusted after an unreadable old row"
        );
        // Once readable again, keeping the index succeeds cleanly with the new tag only.
        w.keep_index(by_tag());
        let snap = store.snapshot();
        assert!(snap.indexed(&by_tag(), &[1]).unwrap().is_empty());
        assert_eq!(snap.indexed(&by_tag(), &[2]).unwrap().len(), 1);
    }

    // (c) `blob`, `blob_len`, `blob_range`, `blob_uses`, `blob_at`, `feed_since`, `feed_items_since`,
    //     `feed_names_more`, `read_feed`, and per-moment fault cell recovery after a passing read error.
    {
        let dir = tempdir().unwrap();
        let fail = Arc::new(AtomicUsize::new(0));
        let blob_bytes = b"blob payload for fault check".to_vec();
        let (store, mut w) =
            Store::open_on(FailFiles::new(dir.path(), fail.clone()), key.clone(), BUILD).unwrap();
        let h = w.stage_blob(&blob_bytes).unwrap();
        let mut r = Random(63);
        apply(
            &mut w,
            vec![
                Op::Resync {
                    reader: READER.to_vec(),
                    through: 0,
                    at: Moment(1),
                },
                put(&NOTE, 1, row(&NOTE, &mut r, 64, 1)),
                Op::UseBlobFor {
                    key: row_key(&NOTE, 1),
                    hash: h,
                },
                put(&NOTE, 2, row(&NOTE, &mut r, 64, 2)),
            ],
        );
        w.compact().unwrap();
        w.hold_pages_under(Some(1));

        // `blob` refuses (not `Ok(None)`) and tells `unread_since`.
        fail.store(1, Ordering::SeqCst);
        let mark = store.unread_so_far();
        assert_eq!(store.blob(&h).unwrap_err().word, words::DAMAGED);
        assert_eq!(
            store.unread_since(mark).map(|refusal| refusal.word),
            Some(words::DAMAGED)
        );

        fail.store(1, Ordering::SeqCst);
        assert_eq!(store.blob_len(&h).unwrap_err().word, words::DAMAGED);

        fail.store(1, Ordering::SeqCst);
        assert_eq!(
            store
                .blob_range(&h, ByteRange { from: 0, len: 4 })
                .unwrap_err()
                .word,
            words::DAMAGED
        );

        fail.store(1, Ordering::SeqCst);
        let snap = store.snapshot();
        assert_eq!(store.blob_at(&snap, &h).unwrap_err().word, words::DAMAGED);
        assert_eq!(snap.fault().unwrap().word, words::DAMAGED);

        fail.store(1, Ordering::SeqCst);
        let mark = store.unread_so_far();
        let _ = store.blob_uses(&h);
        assert_eq!(
            store.unread_since(mark).map(|refusal| refusal.word),
            Some(words::DAMAGED)
        );

        // Feed doors tell their fault (`feed_since`, `feed_items_since`, `feed_names_more`) and `read_feed` refuses.
        fail.store(1, Ordering::SeqCst);
        let mark = store.unread_so_far();
        let _ = store.feed_items_since(0);
        assert_eq!(
            store.unread_since(mark).map(|refusal| refusal.word),
            Some(words::DAMAGED)
        );

        fail.store(1, Ordering::SeqCst);
        let mark = store.unread_so_far();
        let _ = store.feed_since(0);
        assert_eq!(
            store.unread_since(mark).map(|refusal| refusal.word),
            Some(words::DAMAGED)
        );

        fail.store(1, Ordering::SeqCst);
        let mark = store.unread_so_far();
        let _ = store.feed_names_more(0, 1);
        assert_eq!(
            store.unread_since(mark).map(|refusal| refusal.word),
            Some(words::DAMAGED)
        );

        fail.store(1, Ordering::SeqCst);
        let mark = store.unread_so_far();
        assert_eq!(
            store.read_feed(READER, 10).unwrap_err().word,
            words::DAMAGED
        );
        assert_eq!(
            store.unread_since(mark).map(|refusal| refusal.word),
            Some(words::DAMAGED)
        );

        // Passing read errors above must NOT poison later moments: subsequent reads succeed cleanly.
        let page = store
            .read_feed(READER, 10)
            .expect("per-moment fault cell: read_feed recovers after a passing read error");
        assert_eq!(page.items.len(), 2);
        assert_eq!(store.feed_items_since(0).len(), 2);
        assert_eq!(store.blob(&h).unwrap(), Some(blob_bytes));
    }
}

/// Measures disk use (journal, temporary journal, and all page files including `.tmp`) on every
/// write, append, cut, rename, remove and flush through `StoreFiles`, recording the peak bytes
/// reached at any moment during an operation.
struct MeteredFiles {
    dir: std::path::PathBuf,
    inner: FolderFiles,
    peak: Arc<AtomicU64>,
}

impl MeteredFiles {
    fn new(dir: &Path) -> (Arc<Self>, Arc<AtomicU64>) {
        let peak = Arc::new(AtomicU64::new(0));
        let files = Arc::new(Self {
            dir: dir.to_path_buf(),
            inner: FolderFiles::new(dir),
            peak: peak.clone(),
        });
        (files, peak)
    }

    fn current_bytes(dir: &Path) -> u64 {
        let counted =
            |name: &str| name.starts_with("oneiron.journal") || name.starts_with("oneiron.pages.");
        std::fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_str().is_some_and(counted))
            .filter_map(|entry| entry.metadata().ok().map(|m| m.len()))
            .sum()
    }

    fn record_peak(&self) {
        let used = Self::current_bytes(&self.dir);
        self.peak.fetch_max(used, Ordering::SeqCst);
    }

    fn reset_peak(&self) {
        let used = Self::current_bytes(&self.dir);
        self.peak.store(used, Ordering::SeqCst);
    }
}

impl StoreFiles for MeteredFiles {
    fn read(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        self.inner.read(name)
    }
    fn read_in_blocks(&self, name: &str) -> io::Result<Option<Box<dyn Read + Send>>> {
        self.inner.read_in_blocks(name)
    }
    fn read_at(&self, name: &str, from: u64, len: usize) -> io::Result<Option<Vec<u8>>> {
        self.inner.read_at(name, from, len)
    }
    fn read_each_at(
        &self,
        name: &str,
        stretches: &[(u64, usize)],
    ) -> io::Result<Option<Vec<Vec<u8>>>> {
        self.inner.read_each_at(name, stretches)
    }
    fn len_of(&self, name: &str) -> io::Result<Option<u64>> {
        self.inner.len_of(name)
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
        let res = self.inner.write_new(name, bytes);
        self.record_peak();
        res
    }
    fn write_new_beside(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let res = self.inner.write_new_beside(name, bytes);
        self.record_peak();
        res
    }
    fn stream_new_beside(
        &self,
        name: &str,
        prefix: &mut [u8],
        body: &mut dyn FnMut(&mut dyn Write, &mut [u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        let res = self.inner.stream_new_beside(name, prefix, body);
        self.record_peak();
        res
    }
    fn follow(&self, name: &str) -> io::Result<Option<Box<dyn Read + Send>>> {
        self.inner.follow(name)
    }
    fn append(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let res = self.inner.append(name, bytes);
        self.record_peak();
        res
    }
    fn flush(&self, name: &str) -> io::Result<()> {
        let res = self.inner.flush(name);
        self.record_peak();
        res
    }
    fn cut(&self, name: &str, len: u64) -> io::Result<()> {
        let res = self.inner.cut(name, len);
        self.record_peak();
        res
    }
    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        let res = self.inner.rename(from, to);
        self.record_peak();
        res
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        self.record_peak();
        let res = self.inner.remove(name);
        self.record_peak();
        res
    }
    fn flush_folder(&self, under: &str) -> io::Result<()> {
        let res = self.inner.flush_folder(under);
        self.record_peak();
        res
    }
    fn list_folders(&self, under: &str) -> io::Result<Vec<String>> {
        self.inner.list_folders(under)
    }
    fn remove_tree(&self, under: &str) -> io::Result<()> {
        self.inner.remove_tree(under)
    }
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, Refusal> {
        self.inner.lock_writer()
    }
    fn lock_writer_beside_another(&self) -> Result<LockTaken, Refusal> {
        self.inner.lock_writer_beside_another()
    }
    fn folder(&self) -> Option<&Path> {
        self.inner.folder()
    }
    fn step_done(&self, step: StoreStep) -> io::Result<()> {
        self.record_peak();
        self.inner.step_done(step)
    }
    fn call_ended(&self) {
        self.record_peak();
        self.inner.call_ended();
    }
}

// ---------------------------------------------------------------------------------------------
// Fix-hold 2, Finding 1: an erase at a full place with 4+ page files never passes store.room_bytes
// ---------------------------------------------------------------------------------------------

#[test]
fn at_a_full_place_with_many_page_files_an_erase_never_passes_the_room_and_completes() {
    const ROOM: u64 = 900 * 1024;
    const ERASED_0: &[u8] = b"ERASED-MANY-FILES-TARGET-0-a91f";
    const ERASED_1: &[u8] = b"ERASED-MANY-FILES-TARGET-1-b82e";
    const ERASED_2: &[u8] = b"ERASED-MANY-FILES-TARGET-2-c73d";

    let key = Arc::new(FileKey::generate());
    let dir = tempdir().unwrap();
    let (metered, peak) = MeteredFiles::new(dir.path());
    let (store, mut w) = Store::open_on(metered.clone(), key.clone(), BUILD).unwrap();
    w.keep_within_room(Some(ROOM));

    let mut random = Random(41);
    let mut model: BTreeMap<RowKey, Row> = BTreeMap::new();
    let mut next_id = 10u64;

    let target_0 = row_key(&NOTE, 0);
    let target_1 = row_key(&NOTE, 1);
    let target_2 = row_key(&NOTE, 2);
    let erased_term = id(b"many-files-erased-term-4411");
    let term_bytes = erased_term.to_stored();
    let (wl_key, wl_row) = word_list_row(&target_0, erased_term);

    // Build 6 separate page files (>= FEW = 4) of ~64 KiB each, placing erased targets across
    // oldest, second, and fifth files so the erase must rewrite multiple files as well as words.
    for file_idx in 0..6u64 {
        match file_idx {
            0 => {
                apply(
                    &mut w,
                    vec![
                        Op::Put {
                            key: target_0.clone(),
                            row: Row::new(NOTE, place(), stamp(1), ERASED_0.to_vec()),
                        },
                        Op::Put {
                            key: wl_key.clone(),
                            row: wl_row.clone(),
                        },
                    ],
                );
            }
            1 => {
                apply(
                    &mut w,
                    vec![Op::Put {
                        key: target_1.clone(),
                        row: Row::new(NOTE, place(), stamp(2), ERASED_1.to_vec()),
                    }],
                );
            }
            4 => {
                apply(
                    &mut w,
                    vec![Op::Put {
                        key: target_2.clone(),
                        row: Row::new(NOTE, place(), stamp(3), ERASED_2.to_vec()),
                    }],
                );
            }
            _ => {}
        }
        for _ in 0..16 {
            let r = row(&NOTE, &mut random, 4_000, next_id);
            let k = row_key(&NOTE, next_id);
            model.insert(k.clone(), r.clone());
            apply(&mut w, vec![Op::Put { key: k, row: r }]);
            next_id += 1;
        }
        w.compact().unwrap();
    }

    // Fill the rest of the ordinary room down to 1-byte writes until truly full (`store.no_room`).
    let mut hit_full = false;
    for size in [4_000usize, 500, 50, 1] {
        for _ in 0..400 {
            let r = row(&NOTE, &mut random, size, next_id);
            let k = row_key(&NOTE, next_id);
            let change = Change {
                expects: Vec::new(),
                ops: vec![Op::Put {
                    key: k.clone(),
                    row: r.clone(),
                }],
            };
            match w.apply(change) {
                Ok(_) => {
                    model.insert(k, r);
                    next_id += 1;
                }
                Err(refusal) => {
                    assert_eq!(refusal.word, words::NO_ROOM, "{refusal}");
                    hit_full = true;
                    break;
                }
            }
        }
    }
    assert!(hit_full, "vault filled to store.no_room");

    // Confirm even a 1-byte ordinary write is refused now.
    let tiny = w
        .apply(Change {
            expects: Vec::new(),
            ops: vec![Op::Put {
                key: row_key(&NOTE, next_id),
                row: Row::new(NOTE, place(), stamp(next_id), vec![1]),
            }],
        })
        .expect_err("place is truly full for a 1-byte write");
    assert_eq!(tiny.word, words::NO_ROOM);

    let files_before = page_files(dir.path()).len();
    assert!(
        files_before >= 6,
        "expected at least 6 page files (>= 4) before erase, found {files_before}"
    );

    // Measure peak disk use DURING the entire erase (delete + compact_erasing).
    metered.reset_peak();
    let since = store.snapshot().seq();
    w.apply(Change {
        expects: Vec::new(),
        ops: vec![
            Op::Delete {
                key: target_0.clone(),
            },
            Op::Delete {
                key: target_1.clone(),
            },
            Op::Delete {
                key: target_2.clone(),
            },
            Op::Delete {
                key: wl_key.clone(),
            },
        ],
    })
    .expect("deletes land from reserve at full place");

    w.compact_erasing(since)
        .expect("compact_erasing completes at full place with many page files");

    let peak_during_erase = peak.load(Ordering::SeqCst);
    println!("peak during erase: {peak_during_erase} / {ROOM} bytes ({files_before} page files)");
    let after_bytes = MeteredFiles::current_bytes(dir.path());
    assert!(
        peak_during_erase >= after_bytes && peak_during_erase > 0,
        "metered wrapper recorded peak ({peak_during_erase}) >= final ({after_bytes})"
    );
    assert!(
        peak_during_erase <= ROOM,
        "peak disk use DURING erase ({peak_during_erase} bytes) exceeded store.room_bytes ({ROOM} bytes)"
    );
    assert!(
        after_bytes <= ROOM,
        "disk use after erase ({after_bytes} bytes) exceeded store.room_bytes ({ROOM} bytes)"
    );

    // Verify erased targets are gone and all surviving rows still match.
    let snap = store.snapshot();
    assert_eq!(snap.get(&target_0), None);
    assert_eq!(snap.get(&target_1), None);
    assert_eq!(snap.get(&target_2), None);
    assert_eq!(snap.get(&wl_key), None);
    for (k, expected) in &model {
        assert_eq!(snap.get(k).as_ref(), Some(expected), "surviving row {k:?}");
    }

    let unpacked = unpack(&FolderFiles::new(dir.path()), &key).unwrap();
    assert_eq!(unpacked.unopened, 0);
    assert!(unpacked.unlisted.is_empty());
    assert!(!unpacked.holds(ERASED_0), "no file holds ERASED_0");
    assert!(!unpacked.holds(ERASED_1), "no file holds ERASED_1");
    assert!(!unpacked.holds(ERASED_2), "no file holds ERASED_2");
    assert!(!unpacked.holds(&term_bytes), "no file holds erased word");

    drop((snap, store, w));
    let (reopened, _w2) = open(dir.path(), &key);
    let snap2 = reopened.snapshot();
    assert_eq!(snap2.get(&target_0), None);
    assert_eq!(snap2.get(&target_1), None);
    assert_eq!(snap2.get(&target_2), None);
    for (k, expected) in &model {
        assert_eq!(
            snap2.get(k).as_ref(),
            Some(expected),
            "reopened surviving row {k:?}"
        );
    }
}

mod crash_recovery {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    const JOURNAL: &str = "oneiron.journal";

    // One small file of rows and no blobs: a cold open needs its index but
    // reads the payload only when looking up the row (or replaying its update).
    struct Image {
        dir: tempfile::TempDir,
        key: Arc<FileKey>,
        page: PathBuf,
        original: Row,
    }

    impl Image {
        fn made() -> Self {
            let dir = tempdir().unwrap();
            let key = Arc::new(FileKey::generate());
            let original = row(&NOTE, &mut Random(27), 128, 1);
            let (store, mut w) = open(dir.path(), &key);
            apply(&mut w, vec![put(&NOTE, 1, original.clone())]);
            w.compact().unwrap();
            drop((store, w));
            let files = page_files(dir.path());
            assert_eq!(files.len(), 1);
            let page = dir.path().join(&files[0]);
            Self {
                dir,
                key,
                page,
                original,
            }
        }

        fn journal(&self) -> PathBuf {
            self.dir.path().join(JOURNAL)
        }

        fn check_damage(&self) {
            let journal = fs::read(self.journal()).unwrap();
            let page = fs::read(&self.page).unwrap();
            let err = Store::open(self.dir.path(), self.key.clone(), BUILD)
                .err()
                .expect("damaged store opened");
            assert_eq!(err.word, words::DAMAGED, "{err}");
            assert_eq!(fs::read(self.journal()).unwrap(), journal);
            assert_eq!(fs::read(&self.page).unwrap(), page);
        }

        fn check_row(&self, seq: u64, expected: &Row) {
            let (store, _w) = open(self.dir.path(), &self.key);
            assert_eq!(store.durable_seq(), seq);
            let view = store.snapshot();
            assert_eq!(view.get(&row_key(&NOTE, 1)).as_ref(), Some(expected));
            assert!(view.fault().is_none());
        }
    }

    #[test]
    fn a_zeroed_journal_head_beside_pages_is_not_a_new_store() {
        let image = Image::made();
        let head = fs::read(image.journal()).unwrap();
        assert!(!head.is_empty());
        fs::write(image.journal(), vec![0; head.len()]).unwrap();
        image.check_damage();
        fs::write(image.journal(), head).unwrap();
        image.check_row(1, &image.original);
    }

    #[test]
    fn a_single_byte_in_the_page_index_blocks_open_before_any_row_is_read() {
        let image = Image::made();
        let page = fs::read(&image.page).unwrap();
        let (_, index) = page_span(&page);
        assert!(index < page.len());
        flip_byte(&image.page, index);
        image.check_damage();
        flip_byte(&image.page, index);
        image.check_row(1, &image.original);
    }

    #[test]
    fn replay_over_a_damaged_page_does_not_discard_the_replacement() {
        let image = Image::made();
        let replacement = row(&NOTE, &mut Random(28), 128, 2);
        let (store, mut w) = open(image.dir.path(), &image.key);
        apply(&mut w, vec![put(&NOTE, 1, replacement.clone())]);
        assert!(w.log_bytes() > 0);
        drop((store, w));
        let at = corrupt_page_byte(&image.page);
        image.check_damage();
        flip_byte(&image.page, at);
        image.check_row(2, &replacement);
    }

    #[test]
    fn a_torn_overwrite_reopens_at_the_last_commit_not_the_older_snapshot() {
        let image = Image::made();
        let (store, mut w) = open(image.dir.path(), &image.key);
        let stale = store.snapshot();
        let current = row(&NOTE, &mut Random(29), 128, 2);
        apply(&mut w, vec![put(&NOTE, 1, current.clone())]);
        let prefix = fs::read(image.journal()).unwrap();
        apply(
            &mut w,
            vec![Op::Delete {
                key: row_key(&NOTE, 1),
            }],
        );
        assert!(store.snapshot().get(&row_key(&NOTE, 1)).is_none());
        assert_eq!(stale.get(&row_key(&NOTE, 1)), Some(image.original.clone()));
        drop((stale, store, w));
        let mut bytes = fs::read(image.journal()).unwrap();
        assert!(bytes.len() > prefix.len() + 1);
        bytes.pop();
        fs::write(image.journal(), bytes).unwrap();
        image.check_row(2, &current);
        assert_eq!(fs::read(image.journal()).unwrap(), prefix);
    }

    // Fail only journal mutation at the StoreFiles boundary. chmod would let
    // privileged test runners through and can fail before the operation under test.
    fn read_only(dir: &Path) -> Arc<FailFiles> {
        Arc::new(FailFiles {
            inner: FolderFiles::new(dir),
            fail_reads: Arc::new(AtomicUsize::new(0)),
            read_only_journal: true,
        })
    }

    #[test]
    fn a_read_only_journal_refuses_tail_repair_without_losing_the_prefix() {
        let image = Image::made();
        let prefix = fs::read(image.journal()).unwrap();
        let torn = [prefix.as_slice(), &[1, 2, 3]].concat();
        fs::write(image.journal(), &torn).unwrap();
        let err = Store::open_on(read_only(image.dir.path()), image.key.clone(), BUILD)
            .err()
            .expect("a writer must repair the tail");
        assert_eq!(err.word, words::IO, "{err}");
        assert!(err.why.contains("cut the journal"), "{err}");
        assert_eq!(fs::read(image.journal()).unwrap(), torn);
        image.check_row(1, &image.original);
        assert_eq!(fs::read(image.journal()).unwrap(), prefix);
    }

    #[test]
    fn a_read_only_append_stops_the_writer_and_publishes_no_change() {
        let image = Image::made();
        let head = fs::read(image.journal()).unwrap();
        let (store, mut w) =
            Store::open_on(read_only(image.dir.path()), image.key.clone(), BUILD).unwrap();
        let delete = || Change {
            expects: vec![],
            ops: vec![Op::Delete {
                key: row_key(&NOTE, 1),
            }],
        };
        let err = w.apply(delete()).unwrap_err();
        assert_eq!(err.word, words::IO, "{err}");
        assert!(err.why.contains("append to the journal"), "{err}");
        assert_eq!(w.apply(delete()).unwrap_err().word, words::STOPPED);
        assert_eq!(store.durable_seq(), 1);
        assert_eq!(
            store.snapshot().get(&row_key(&NOTE, 1)),
            Some(image.original.clone())
        );
        drop((store, w));
        assert_eq!(fs::read(image.journal()).unwrap(), head);
        image.check_row(1, &image.original);
    }
}
