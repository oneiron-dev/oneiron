//! An index a store keeps in memory beside one table's rows (row m3-go-open-asks-read-by-person):
//! `WriteHandle::keep_index` and `View::indexed`. Its law: at every moment, what it gives under a
//! key is what a scan of its table keeps for that key, in key order; a snapshot keeps the index of
//! its own moment; nothing of it is written, so a store opened again holds none until handed it.

use crate::tests::*;
use crate::*;
use core_base::register::Name;
use core_secret::FileKey;
use proofs_harness::fold_stored::{self, KeptView};
use proofs_harness::proptest::prelude::*;
use std::collections::BTreeSet;
use std::sync::Arc;

/// Files a row of the test table under each word of its value.
fn words(row: &Row) -> BTreeSet<Vec<u8>> {
    let Some(value) = row.read::<String>() else {
        return BTreeSet::new();
    };
    value
        .split(' ')
        .filter(|w| !w.is_empty())
        .map(|w| w.as_bytes().to_vec())
        .collect()
}

const BY_WORD: RowIndex = RowIndex {
    name: Name::new("test.by_word"),
    table: T,
    keys: words,
};

const VOCABULARY: [&str; 5] = ["red", "green", "blue", "gold", "grey"];

/// What the index must give under `word`: the rows of its table a scan reads whose value holds it.
fn scanned(view: &dyn View, word: &str) -> Vec<(Vec<u8>, Row)> {
    let rows = view.scan(&T, b"").into_iter();
    rows.filter(|(_, row)| words(row).contains(word.as_bytes()))
        .collect()
}

fn filed(view: &dyn View, word: &str) -> Vec<(Vec<u8>, Row)> {
    view.indexed(&BY_WORD, word.as_bytes())
        .expect("the store keeps the index")
}

fn agrees(view: &dyn View, when: &str) {
    for word in VOCABULARY.iter().chain(&["none", ""]) {
        assert_eq!(filed(view, word), scanned(view, word), "{word:?} {when}");
    }
}

/// A walk of writes that is the same at every run: each step puts a value of some of the words
/// under one of a few keys, or deletes one.
struct Walk(u64);

impl Walk {
    fn next(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
    fn step(&mut self) -> Batch {
        let k = format!("k{}", self.next(12));
        if self.next(5) == 0 {
            return Batch::new().delete(key(&k));
        }
        let count = self.next(4);
        let chosen: Vec<&str> = (0..count)
            .map(|_| VOCABULARY[self.next(5) as usize])
            .collect();
        put(&k, &chosen.join(" "))
    }
}

#[test]
fn an_index_gives_what_a_scan_of_its_table_keeps_after_every_write() {
    let (store, mut w) = Store::open_in_memory();
    let mut walk = Walk(7);
    for _ in 0..20 {
        commit(&mut w, walk.step());
    }
    let before = store.snapshot();
    assert!(
        before.indexed(&BY_WORD, b"red").is_none(),
        "no index before it is handed in"
    );
    w.keep_index(BY_WORD);
    agrees(&store.snapshot(), "when it is made from the rows held");
    for n in 0..300 {
        commit(&mut w, walk.step());
        agrees(&store.snapshot(), &format!("after write {n}"));
    }
    // A row of another table, under the same key, is filed nowhere.
    let other = RowKey::new(Name::new("test.other"), b"k1".to_vec());
    commit(
        &mut w,
        Batch::new().put(Draft::of(other, K, place(), &"red".to_string())),
    );
    agrees(&store.snapshot(), "after a row of another table");
    assert!(
        before.indexed(&BY_WORD, b"red").is_none(),
        "a snapshot taken before keeps its moment"
    );
}

fn text_of(row: &Row) -> String {
    row.read::<String>().unwrap()
}

#[test]
fn a_shown_snapshot_gives_by_the_index_only_the_rows_it_shows() {
    let (store, mut w) = Store::open_in_memory();
    w.set_kinds(&known()).unwrap();
    w.keep_index(BY_WORD);
    let foreign = Draft::of(key("u"), UNKNOWN, place(), &"red".to_string());
    commit(&mut w, put("a", "red").put(foreign));
    let shown = store.shown();
    assert_eq!(
        filed(&shown, "red").len(),
        1,
        "a row of a kind not known is shown to nobody"
    );
    assert_eq!(filed(&store.snapshot(), "red").len(), 2);
    agrees(&shown, "in a shown snapshot");
    agrees(&store.snapshot(), "in a raw snapshot");
}

/// One write of the test table, for the harness: a value of some of the words (by their place in
/// [`VOCABULARY`]) under one of a few keys, or a delete of one.
#[derive(Clone, Debug)]
enum Write {
    Put(u8, Vec<usize>),
    Delete(u8),
}

/// A store on disk with the index kept, and what opens it again.
struct OnDisk {
    dir: tempfile::TempDir,
    fk: Arc<FileKey>,
    store: Store,
    w: WriteHandle,
}

fn opened(dir: tempfile::TempDir, fk: Arc<FileKey>) -> OnDisk {
    let (store, mut w) = JOURNAL.open(dir.path(), &fk);
    w.keep_index(BY_WORD);
    OnDisk { dir, fk, store, w }
}

/// The store's index under H5 (fold equals stored): the copy kept is what the index files under
/// each word; the fold is what a scan of the table keeps for each; the way back in is the store
/// opened again from its folder and handed the index again, which then files the rows it holds.
struct ByWord;

impl KeptView for ByWord {
    type State = OnDisk;
    type Kept = Vec<Vec<(Vec<u8>, Row)>>;
    type Act = Write;
    fn start() -> OnDisk {
        opened(tempfile::tempdir().unwrap(), Arc::new(FileKey::generate()))
    }
    fn acts() -> BoxedStrategy<Write> {
        let put = (0u8..12, prop::collection::vec(0..VOCABULARY.len(), 0..4));
        prop_oneof![
            put.prop_map(|(k, words)| Write::Put(k, words)),
            (0u8..12).prop_map(Write::Delete),
        ]
        .boxed()
    }
    fn apply(disk: &mut OnDisk, act: &Write) {
        let batch = match act {
            Write::Put(k, words) => {
                let value: Vec<&str> = words.iter().map(|w| VOCABULARY[*w]).collect();
                put(&format!("k{k}"), &value.join(" "))
            }
            Write::Delete(k) => Batch::new().delete(key(&format!("k{k}"))),
        };
        commit(&mut disk.w, batch);
    }
    fn stored(disk: &OnDisk) -> Self::Kept {
        let now = disk.store.snapshot();
        VOCABULARY.iter().map(|word| filed(&now, word)).collect()
    }
    fn fold(disk: &OnDisk) -> Self::Kept {
        let now = disk.store.snapshot();
        VOCABULARY.iter().map(|word| scanned(&now, word)).collect()
    }
    fn back_in(disk: OnDisk) -> OnDisk {
        let OnDisk { dir, fk, store, w } = disk;
        drop((store, w));
        opened(dir, fk)
    }
}

proofs_harness::join!(
    h5_an_index_the_store_keeps_is_the_fold_of_its_table: fold_stored::equals::<ByWord>()
);

#[test]
fn an_index_the_files_do_not_hold_is_written_by_the_next_tick_once() {
    let OnDisk {
        dir,
        fk,
        store,
        mut w,
    } = ByWord::start();
    commit(&mut w, put("a", "red blue"));
    assert!(w.compact_past_image(u64::MAX).unwrap().is_none());
    drop((store, w));

    // Write the table without handing in its index. An unrelated table lies before it.
    let (store, mut w) = JOURNAL.open(dir.path(), &fk);
    w.compact().unwrap();
    w.keep_index(RowIndex {
        name: Name::new("test.other_by_word"),
        table: Name::new("test.other"),
        keys: words,
    });
    assert!(w.compact_past_image(u64::MAX).unwrap().is_none());

    w.keep_index(BY_WORD);
    w.keep_index(BY_WORD);
    assert!(w.compact_past_image(u64::MAX).unwrap().is_some());
    assert!(w.compact_past_image(u64::MAX).unwrap().is_none());
    w.keep_index(BY_WORD);
    assert!(w.compact_past_image(u64::MAX).unwrap().is_none());
    drop((store, w));

    let mut disk = opened(dir, fk);
    agrees(&disk.store.snapshot(), "from the files");
    assert!(disk.w.compact_past_image(u64::MAX).unwrap().is_none());
}

proptest! {
    #[test]
    fn even_empty_index_reads_trace_exactly_the_filed_keys_requested(
        point in prop::collection::vec(any::<u8>(), 0..16),
        probe in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let disk = ByWord::start();
        let mut view = disk.store.snapshot();
        let trace = Arc::new(std::sync::Mutex::new(ReadTrace::default()));
        view.attach_trace(trace.clone());
        view.indexed(&BY_WORD, &point).unwrap();
        view.indexed_range(&BY_WORD.name, b"a", Some(b"c"), 1, true).unwrap();
        view.indexed_entries(&BY_WORD, (b"z", b"row"), None, 1).unwrap();
        let read = trace.lock().unwrap();
        prop_assert!(!read.whole && !read.tables.contains(&T));
        let covered = |key: &[u8]| read.indexed_ranges.iter().any(|(name, lo, hi)| {
            *name == BY_WORD.name
                && key >= lo.as_slice()
                && hi.as_deref().is_none_or(|end| key < end)
        });
        let past = [point.as_slice(), &[0]].concat();
        for key in [point.as_slice(), &past, &probe, b"a", b"b", b"c", b"z"] {
            let between = (b"a".as_slice()..b"c".as_slice()).contains(&key);
            let expected = key == point.as_slice() || between || key >= b"z".as_slice();
            prop_assert_eq!(covered(key), expected);
        }
    }
}

#[test]
fn a_129th_distinct_index_range_spills_to_the_underlying_table() {
    let disk = ByWord::start();
    let mut view = disk.store.snapshot();
    let trace = Arc::new(std::sync::Mutex::new(ReadTrace::default()));
    view.attach_trace(trace.clone());
    for key in (0..128u8).chain([0]) {
        view.indexed(&BY_WORD, &[key]).unwrap();
    }
    assert_eq!(trace.lock().unwrap().indexed_ranges.len(), 128);
    view.indexed(&BY_WORD, &[128]).unwrap();
    let read = trace.lock().unwrap();
    assert!(read.tables.contains(&T));
    assert!(read.indexed_ranges.len() <= 128);
}
