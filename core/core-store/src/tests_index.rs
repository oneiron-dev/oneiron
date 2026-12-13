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

#[test]
fn a_snapshot_keeps_the_index_of_its_moment_and_a_second_keep_changes_nothing() {
    let (store, mut w) = Store::open_in_memory();
    w.keep_index(BY_WORD);
    commit(&mut w, put("a", "red blue").put(draft("b", "blue")));
    let then = store.snapshot();
    commit(
        &mut w,
        put("a", "gold").delete(key("b")).put(draft("c", "red")),
    );
    let keys = |rows: Vec<(Vec<u8>, Row)>| rows.into_iter().map(|(k, _)| k).collect::<Vec<_>>();
    assert_eq!(
        keys(filed(&then, "blue")),
        vec![b"a".to_vec(), b"b".to_vec()]
    );
    assert_eq!(keys(filed(&then, "red")), vec![b"a".to_vec()]);
    let now = store.snapshot();
    assert_eq!(keys(filed(&now, "blue")), Vec::<Vec<u8>>::new());
    assert_eq!(keys(filed(&now, "red")), vec![b"c".to_vec()]);
    assert_eq!(
        text_of(&filed(&now, "gold").into_iter().next().unwrap().1),
        "gold"
    );
    w.keep_index(BY_WORD);
    agrees(&store.snapshot(), "after the same index is handed in again");
    agrees(&then, "of the moment before");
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

#[test]
fn an_overlay_keeps_no_index_and_its_reader_scans() {
    let (store, mut w) = Store::open_in_memory();
    w.keep_index(BY_WORD);
    commit(&mut w, put("a", "red"));
    let overlay = Overlay::go_off_the_record(store.snapshot()).unwrap();
    assert!(overlay.indexed(&BY_WORD, b"red").is_none());
}

#[test]
fn a_store_opened_again_holds_no_index_until_handed_it_then_files_the_rows_it_holds() {
    for d in disks() {
        let fk = Arc::new(FileKey::generate());
        let dir = tempfile::tempdir().unwrap();
        let mut walk = Walk(11);
        let kept = {
            let (store, mut w) = d.open(dir.path(), &fk);
            w.keep_index(BY_WORD);
            for _ in 0..60 {
                commit(&mut w, walk.step());
            }
            let now = store.snapshot();
            VOCABULARY.map(|word| filed(&now, word))
        };
        let (store, mut w) = d.open(dir.path(), &fk);
        assert!(
            store.snapshot().indexed(&BY_WORD, b"red").is_none(),
            "{}: nothing of it on disk",
            d.name
        );
        w.keep_index(BY_WORD);
        let now = store.snapshot();
        assert_eq!(
            VOCABULARY.map(|word| filed(&now, word)),
            kept,
            "{}: the same rows, opened again",
            d.name
        );
        for n in 0..60 {
            commit(&mut w, walk.step());
            agrees(
                &store.snapshot(),
                &format!("{}: write {n} after the open", d.name),
            );
        }
    }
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
