//! A vault written before the lists held the words, each posting and each word document a row of its own: it opens as
//! the vault it would be had this build written it, row for row, and answers the same.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_memory::SourceMark;
use core_memory::index::{
    Hit, INDEX_TABLES, IndexDoc, IndexedRow, Posting, Query, RowEntries, TABLE_DOCUMENT, TABLE_POSTING, TABLE_ROW, WordDocument, document_key, encode_row_key,
    entries_for, posting_key, remove_entries, search, search_narrowed, term_id,
};
use core_rows::scope::{Axis, Moment, Place, Window};
use core_rows::words::{Counted, NO_FACET, PAGE};
use core_rows::store::{
    Batch, Change, Draft, Indexed, Op, Row, RowKey, Stamp, View, Want, WholeView,
};
use core_scope::{ScopeValue, Sight};
use core_secret::FileKey;
use core_store::{Snapshot, Store, WriteHandle};
use proofs_harness::proptest::{self, prelude::*};
use std::collections::BTreeMap;
use tempfile::TempDir;
use std::sync::Arc;

const P: Purpose = Purpose::new("test.words_of_before");
const ALL: Indexed = Indexed { words: true, vector: true, graph: true };

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn world() -> Place {
    Place::whole_world(id("world"))
}
fn room(name: u8) -> Place {
    Place { project: Axis::One(id(&name.to_string())), ..world() }
}
fn stamp(at: u64) -> Stamp {
    let x = id("gate");
    Stamp { who: x, when: Moment(at), basis: x, machine: x }
}
fn sees(place: Place, from: Option<u64>, floor: u8) -> ScopeValue {
    let window = Window { from: from.map(Moment), until: None };
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place, window, floor }] }
}

/// `batch` as the build before wrote it: a list with its words apart, a row for each posting and one for the document.
/// `had`: the rows the same build would take out, read from its own list.
fn as_before(had: &Snapshot, row: &RowKey, batch: Batch) -> Batch {
    let encoded = encode_row_key(row);
    let mut steps: BTreeMap<RowKey, Want> = BTreeMap::new();
    if let Some(row) = had.get(&RowKey::new(TABLE_ROW, encoded.clone())) {
        let list = row.read::<RowEntries>().expect("legacy row entries");
        assert!(list.counted.is_none(), "written as before");
        let postings = list.terms.iter().map(|term| posting_key(term, &encoded));
        for key in postings.chain([document_key(&list.of, &encoded)]) {
            steps.insert(key.clone(), Want::Delete(key));
        }
    }
    let mut out = Batch::new();
    for want in batch.wants {
        let draft = match &want {
            Want::Put(draft) if draft.key.table == TABLE_ROW => draft,
            _ => {
                out.wants.push(want);
                continue;
            }
        };
        let mut list: RowEntries = postcard::from_bytes(&draft.body).unwrap();
        let Some(counted) = list.counted.take() else {
            out.wants.push(want);
            continue;
        };
        let of = &list.of;
        let mut put = |key: RowKey, kind: Name, body: Vec<u8>| {
            let draft = Draft::new(key.clone(), kind, of.place, body);
            steps.insert(key, Want::Put(draft));
        };
        let length = counted.length;
        assert_eq!(list.terms.len(), counted.frequency.len());
        for (term, frequency) in list.terms.iter().zip(&counted.frequency) {
            let posting = Posting { of: of.clone(), frequency: *frequency, length };
            put(posting_key(term, &encoded), TABLE_POSTING, postcard::to_allocvec(&posting).unwrap());
        }
        let document = WordDocument { of: of.clone(), length };
        put(document_key(of, &encoded), TABLE_DOCUMENT, postcard::to_allocvec(&document).unwrap());
        // The body of before ended where the words begin: one byte less, for the words that are not there.
        let mut bare = postcard::to_allocvec(&list).unwrap();
        assert_eq!(bare.pop(), Some(0));
        put(draft.key.clone(), TABLE_ROW, bare);
    }
    out.wants.extend(steps.into_values());
    out
}

#[derive(Clone, Debug)]
enum Act {
    Index { row: u8, room: u8, level: u8, derived: bool, words: Vec<u8> },
    Remove { row: u8 },
    /// The image is written: a vault of before keeps its rows in it.
    Compact,
}

fn act() -> impl Strategy<Value = Act> {
    let index = (0u8..6, 0u8..2, 0u8..2, any::<bool>(), proptest::collection::vec(0u8..12, 0..20))
        .prop_map(|(row, room, level, derived, words)| Act::Index { row, room, level, derived, words });
    prop_oneof![8 => index, 2 => (0u8..6).prop_map(|row| Act::Remove { row }), 1 => Just(Act::Compact)]
}

const WORDS: [&str; 12] = ["tea", "sencha", "walks", "walking", "the", "Kyoto", "京都のお茶", "42", "naïve", "e-mail", "a", "river"];

fn note(row: u8) -> RowKey {
    let table = if row % 2 == 0 { "test.note" } else { "test.letter" };
    RowKey::new(Name::new(table), format!("row-{row}"))
}

struct Bench {
    store: Store,
    handle: WriteHandle,
    dir: TempDir,
    key: Arc<FileKey>,
}

impl Bench {
    fn open(dir: TempDir, key: Arc<FileKey>) -> Self {
        let (store, handle) = Store::open(dir.path(), key.clone(), "test").unwrap();
        Self { store, handle, dir, key }
    }

    fn pair() -> [Self; 2] {
        let key = Arc::new(FileKey::generate());
        [(); 2].map(|_| Self::open(tempfile::tempdir().unwrap(), key.clone()))
    }

    fn reopen(self) -> Self {
        drop((self.handle, self.store));
        Self::open(self.dir, self.key)
    }

    fn apply_both(&mut self, old: &mut Bench, at: u64, row: &RowKey, batch: Batch) {
        let legacy = as_before(&old.store.snapshot(), row, batch.clone());
        self.apply(at, batch);
        old.apply(at, legacy);
    }

    fn same_as(&self, other: &Bench) {
        assert_eq!(all(&self.store), all(&other.store));
        assert_eq!(found(&self.store), found(&other.store));
    }

    fn erase_all(&mut self, rows: u8, at: u64) {
        for row in 0..rows {
            let batch = remove_entries(&self.store.snapshot(), &note(row));
            if !batch.is_empty() {
                self.apply(at, batch);
            }
        }
        let view = self.store.snapshot();
        assert!(INDEX_TABLES.iter().all(|table| view.scan(table, &[]).is_empty()));
        assert!(view.word_index().unwrap().numbered().is_empty());
    }

    fn apply(&mut self, at: u64, batch: Batch) {
        self.handle.apply(Change::from_batch(Batch { expects: Vec::new(), ..batch }, &stamp(at))).unwrap();
    }
}

/// Every row with the commit that put it. The list of a text without a word is left as it was written: it has no
/// posting to pack, and reads the same.
fn all(store: &Store) -> Vec<(RowKey, Row, Option<u64>)> {
    let view = store.snapshot();
    view.raw_rows().map(|(key, mut row)| {
        let at = view.written_at(&key);
        if key.table == TABLE_ROW {
            let mut list = row.read::<RowEntries>().expect("row entries");
            if list.terms.is_empty() {
                list.counted = Some(Counted { length: [0; 4], frequency: Vec::new() });
                row.body = postcard::to_allocvec(&list).unwrap();
            }
        }
        (key, row, at)
    }).collect()
}

fn found(store: &Store) -> Vec<Vec<Hit>> {
    let scopes = [sees(world(), None, u8::MAX), sees(room(0), None, 0), sees(world(), Some(4), 1)];
    let queries = ["tea", "sencha walks the river", "京都", "walking a naïve e-mail"];
    let mut out = Vec::new();
    let view = store.snapshot();
    for words in queries {
        let query = Query { words: Some(words.into()), limit: 10, ..Query::default() };
        out.push(search_narrowed(&view, &query));
        out.extend(scopes.iter().map(|scope| search(&view, scope, &query)));
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn a_vault_of_before_opens_as_the_vault_this_build_writes(acts in proptest::collection::vec(act(), 1..24)) {
        let [mut now, mut before] = Bench::pair();
        for (at, act) in (1u64..).zip(&acts) {
            match act {
                Act::Index { row, room: place, level, derived, words } => {
                    let text: Vec<&str> = words.iter().map(|w| WORDS[usize::from(*w)]).collect();
                    let mut d = IndexDoc::new(note(*row), room(*place), Moment(at), *level);
                    d.text = Some(text.join(" "));
                    d.edges.push((id("a"), id("b"), 1.0));
                    if *derived {
                        d.sources.push(SourceMark::Seen { place: world(), written: Moment(1), level: 1 });
                    }
                    let batch = entries_for(&now.store.snapshot(), &d, &ALL);
                    now.apply_both(&mut before, at, &d.row, batch);
                }
                Act::Remove { row } => {
                    let batch = remove_entries(&now.store.snapshot(), &note(*row));
                    if batch.is_empty() {
                        continue;
                    }
                    now.apply_both(&mut before, at, &note(*row), batch);
                }
                Act::Compact => {
                    before.handle.compact().unwrap();
                }
            }
        }
        prop_assert_eq!(found(&before.store), found(&now.store));
        for _ in 0..2 {
            before = before.reopen();
            before.same_as(&now);
            before.handle.compact().unwrap();
        }
        for bench in [&mut before, &mut now] {
            bench.erase_all(6, 99);
        }
    }
}

/// What Memory writes for a row that holds `text`.
fn indexed(vault: &Bench, row: u8, at: u64, text: &str) -> Batch {
    let mut doc = IndexDoc::new(note(row), room(row % 2), Moment(at), 0);
    doc.text = Some(text.to_string());
    entries_for(&vault.store.snapshot(), &doc, &ALL)
}

// Version 6 image plus old and new journal entries. Closing before the first
// compaction must leave the vault readable on each subsequent open.
#[test]
fn a_vault_of_before_opens_the_same_again_until_its_image_is_written() {
    let [mut now, mut before] = Bench::pair();
    let texts = ["tea walks the river", "sencha by the river", "京都のお茶", "a naïve e-mail"];
    for ((row, at), text) in (0..).zip(1..).zip(texts) {
        let batch = indexed(&now, row, at, text);
        now.apply_both(&mut before, at, &note(row), batch);
        if row == 1 {
            before.handle.compact().unwrap();
        }
    }
    let Bench { store, handle, dir, key } = before;
    drop((store, handle));
    let stamp = dir.path().join("oneiron.format");
    let of_before = "core-store journal 6\nbuild test\n";
    std::fs::write(&stamp, of_before).unwrap();
    let mut before = Bench::open(dir, key);
    assert_ne!(std::fs::read_to_string(&stamp).unwrap(), of_before);
    before.same_as(&now);
    before = before.reopen();
    before.same_as(&now);
    for vault in [&mut before, &mut now] {
        let new = indexed(vault, 4, 5, "walking to the river");
        vault.apply(5, new);
        let new = indexed(vault, 5, 6, "sencha, tea, sencha");
        vault.apply(6, new);
        let erased = remove_entries(&vault.store.snapshot(), &note(0));
        vault.apply(7, erased);
    }
    before.same_as(&now);
    before = before.reopen();
    before.same_as(&now);
    let image = before.handle.compact_past_image(u64::MAX).unwrap();
    assert!(image.is_some(), "its image is due however short its log is");
    before = before.reopen();
    before.same_as(&now);
    assert!(before.handle.compact_past_image(0).unwrap().is_none(), "and none is due now");
}

/// One posting or one word document of a row, written or deleted by itself (Memory writes the list alone): the vault
/// reads and finds the same when its journal is read again and from the image written next, and an erase by the row
/// key alone leaves no index row of it.
#[test]
fn a_row_whose_list_came_apart_opens_the_same_and_is_erased_whole() {
    let encoded = encode_row_key(&note(0));
    let listed = |vault: &Bench| {
        let list = vault.store.snapshot().get(&RowKey::new(TABLE_ROW, encoded.clone()));
        list.and_then(|row| row.read::<RowEntries>()).expect("the list of the row")
    };
    for write in ["posting gone", "document gone", "posting", "posting of a new term", "document"] {
        let mut vault = Bench::open(tempfile::tempdir().unwrap(), Arc::new(FileKey::generate()));
        for (row, at, text) in [(0, 1, "tea walks the river"), (1, 2, "sencha by the river")] {
            let batch = indexed(&vault, row, at, text);
            vault.apply(at, batch);
        }
        let RowEntries { of, terms, .. } = listed(&vault);
        let (length, place) = ([9, 0, 0, 0], of.place);
        let posting = |term: &Id| posting_key(term, &encoded);
        let put = |term: &Id| {
            let body = Posting { of: of.clone(), frequency: [3, 0, 0, 0], length };
            Batch::new().put(Draft::of(posting(term), TABLE_POSTING, place, &body))
        };
        let document = document_key(&of, &encoded);
        let words = WordDocument { of: of.clone(), length };
        let batch = match write {
            "posting gone" => Batch::new().delete(posting(&terms[0])),
            "document gone" => Batch::new().delete(document),
            "posting" => put(&terms[0]),
            "posting of a new term" => put(&term_id("sencha")),
            _ => Batch::new().put(Draft::of(document, TABLE_DOCUMENT, place, &words)),
        };
        vault.apply(3, batch);
        let live = (all(&vault.store), found(&vault.store));
        for when in ["from its journal", "from its image"] {
            if when == "from its image" {
                vault.handle.compact().unwrap();
            }
            vault = vault.reopen();
            assert_eq!((all(&vault.store), found(&vault.store)), live, "{write}, {when}");
        }
        assert!(listed(&vault).counted.is_none(), "{write}: the rows beside it say the words");
        vault.erase_all(2, 4);
    }
}

/// One row's words in two documents, each from its own write: which of them the row is scored as, and so which of two
/// rows with one score comes first, hangs on what was written and not on when the words went to the disk.
#[test]
fn a_row_in_two_documents_ranks_the_same_whenever_the_store_wrote_its_words() {
    const R: &str = "r";
    const Q: &str = "q";
    const WRITTEN: [(&str, &str, u64); 4] = [(R, "x", 1), (R, "y", 1), (R, "z", 3), (Q, "x", 2)];
    let posting = |(row, term, at): (&str, &str, u64)| {
        let of = IndexedRow {
            row: RowKey::new(Name::new("test.note"), row.as_bytes()),
            place: world(),
            written: Moment(at),
            level: 0,
            sources: vec![],
        };
        let key = posting_key(&term_id(term), &encode_row_key(&of.row));
        let row = Posting { of, frequency: [1, 0, 0, 0], length: [4, 0, 0, 0] };
        (key, Row::new(TABLE_POSTING, world(), stamp(at), postcard::to_allocvec(&row).unwrap()))
    };
    let put = |w: &mut WriteHandle, written: &[(&str, &str, u64)]| {
        let ops = written
            .iter()
            .map(|one| posting(*one))
            .map(|(key, row)| Op::Put { key, row })
            .collect();
        w.apply(Change {
            expects: vec![],
            ops,
        })
        .unwrap();
    };
    let take_out = |w: &mut WriteHandle| {
        let (key, _) = posting((R, "y", 1));
        w.apply(Change { expects: vec![], ops: vec![Op::Delete { key }] }).unwrap();
    };
    type Ranked = Vec<(RowKey, u32, Moment)>;
    let ranked = |store: &Store| -> (Ranked, Ranked) {
        let view = store.snapshot();
        let index = view.word_index().unwrap();
        let (pages, lots) = (index.pages(), index.lots(&term_id("x")));
        // When the document each row is scored as was written.
        let scored = lots.iter().flat_map(|lot| lot.documents.iter()).filter_map(|number| {
            let (page, at) = (pages[*number as usize / PAGE], *number as usize % PAGE);
            (page.facet[at] != NO_FACET).then(|| index.named(page.scored_as[at]).unwrap())
        });
        let scored: BTreeMap<RowKey, Moment> = scored.collect();
        let asked = |limit| -> Ranked {
            let query = Query { words: Some("x".into()), limit, ..Query::default() };
            let hits = search(&view, &sees(world(), None, u8::MAX), &query);
            hits.into_iter().map(|hit| (hit.row.clone(), hit.score.to_bits(), scored[&hit.row])).collect()
        };
        let all = (asked(10), asked(1));
        assert!(view.fault().is_none());
        all
    };
    let in_a_folder = |run: &dyn Fn(&mut WriteHandle), after: &dyn Fn(&mut WriteHandle)| {
        let (dir, key) = (TempDir::new().unwrap(), Arc::new(FileKey::generate()));
        let (store, mut w) = Store::open(dir.path(), key.clone(), "test").unwrap();
        run(&mut w);
        let live = ranked(&store);
        after(&mut w);
        let told = ranked(&store);
        drop((store, w));
        let (store, _w) = Store::open(dir.path(), key, "test").unwrap();
        [live, told, ranked(&store)]
    };
    let nothing = |_: &mut WriteHandle| {};
    let compact = |w: &mut WriteHandle| drop(w.compact().unwrap());

    let (store, mut w) = Store::open_in_memory();
    put(&mut w, &WRITTEN);
    take_out(&mut w);
    let whole = ranked(&store);
    let rows: Vec<&[u8]> = whole.0.iter().map(|(row, ..)| &row.key[..]).collect();
    assert_eq!(
        rows,
        [Q.as_bytes(), R.as_bytes()],
        "one score: the newer first, and {R} is of moment 1"
    );
    assert!(whole.0[0].1 == whole.0[1].1 && whole.0[1].2 == Moment(1));
    assert_eq!(whole.1, whole.0[..1]);

    let same = |ways: [(Ranked, Ranked); 3], when: &str| {
        for (n, way) in ways.iter().enumerate() {
            assert_eq!(way, &whole, "{when}, read {n}");
        }
    };
    // In one commit, and a commit for each: then the three of a row differ in their commits too.
    for apart in [false, true] {
        let write = |w: &mut WriteHandle| {
            WRITTEN
                .chunks(if apart { 1 } else { 4 })
                .for_each(|some| put(w, some))
        };
        let live = |w: &mut WriteHandle| (write(w), take_out(w)).1;
        same(in_a_folder(&live, &nothing), "never compacted, and read again from the log");
        same(in_a_folder(&live, &compact), "compacted after");
        let before = |w: &mut WriteHandle| (write(w), compact(w), take_out(w)).2;
        same(in_a_folder(&before, &nothing), "compacted before, and read again over the file");
        same(in_a_folder(&before, &compact), "compacted before and after");
        let meanwhile = |w: &mut WriteHandle| {
            write(w);
            assert!(w.compact_past_image_beside(0).unwrap().is_none());
            take_out(w);
        };
        same(
            in_a_folder(&meanwhile, &|w| drop(w.finish_compaction().unwrap())),
            "while a file was written",
        );
        // So many more documents that a segment holds the first.
        let in_a_segment = |w: &mut WriteHandle| {
            write(w);
            for n in 0..300u64 {
                put(w, &[(&format!("more {n}"), "w", 9)]);
            }
            take_out(w);
        };
        same(in_a_folder(&in_a_segment, &nothing), "in a segment");
    }
}

/// One posting of row `row`, written by itself at moment `at`; `hidden`: a source of it is unknown, and no reader with
/// a scope is given it.
type Alone<'a> = (&'a str, &'a str, u64, bool);

fn alone((row, term, at, hidden): Alone) -> (RowKey, Row) {
    let sources = if hidden {
        vec![SourceMark::Unknown]
    } else {
        vec![]
    };
    let of = IndexedRow {
        row: RowKey::new(Name::new("test.note"), row.as_bytes()),
        place: world(),
        written: Moment(at),
        level: 0,
        sources,
    };
    let key = posting_key(&term_id(term), &encode_row_key(&of.row));
    let row = Posting { of, frequency: [1, 0, 0, 0], length: [4, 0, 0, 0] };
    (key, Row::new(TABLE_POSTING, world(), stamp(at), postcard::to_allocvec(&row).unwrap()))
}

fn put_alone(w: &mut WriteHandle, written: &[Alone]) {
    let ops = written
        .iter()
        .map(|one| alone(*one))
        .map(|(key, row)| Op::Put { key, row })
        .collect();
    w.apply(Change {
        expects: vec![],
        ops,
    })
    .unwrap();
}

fn take_alone(w: &mut WriteHandle, of: &[Alone]) {
    let ops = of.iter().map(|one| Op::Delete { key: alone(*one).0 }).collect();
    w.apply(Change { expects: vec![], ops }).unwrap();
}

/// The rows of a snapshot without its word index: a search of it goes through the index rows.
struct RowsAlone<'a>(&'a Snapshot);

impl View for RowsAlone<'_> {
    fn seq(&self) -> u64 {
        self.0.seq()
    }
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.scan(table, prefix)
    }
}

/// The hits for `words` by the packed words and by the scan of the rows, which are the same bit for bit.
fn both_ways(store: &Store, words: &str, limit: usize, when: &str) -> Vec<String> {
    let (view, scope) = (store.snapshot(), sees(world(), None, u8::MAX));
    let query = Query { words: Some(words.into()), limit, ..Query::default() };
    let told = |hits: Vec<Hit>| -> Vec<(String, u32)> {
        hits.into_iter().map(|hit| (String::from_utf8(hit.row.key).unwrap(), hit.score.to_bits())).collect()
    };
    let (packed, scanned) = (
        told(search(&view, &scope, &query)),
        told(search(&RowsAlone(&view), &scope, &query)),
    );
    assert!(view.word_index().is_some() && view.fault().is_none());
    assert_eq!(packed, scanned, "{words:?}, {limit} of them, {when}");
    packed.into_iter().map(|(row, _)| row).collect()
}

/// `check` of a vault as it stands after `write`, compacted, and opened again.
fn however_it_lies(write: &dyn Fn(&mut WriteHandle), check: &dyn Fn(&Store, &str)) {
    let (dir, key) = (TempDir::new().unwrap(), Arc::new(FileKey::generate()));
    let (mut store, mut w) = Store::open(dir.path(), key.clone(), "test").unwrap();
    write(&mut w);
    check(&store, "as it was written");
    for when in ["from its journal", "from its file"] {
        drop((store, w));
        (store, w) = Store::open(dir.path(), key.clone(), "test").unwrap();
        check(&store, when);
        w.compact().unwrap();
        check(&store, &format!("{when}, compacted"));
    }
}

/// A posting that the query does not name is of the same row and of an earlier moment: it stands for the row's
/// documents in the index, and says nothing of when the row's hit was written.
#[test]
fn a_posting_that_is_not_asked_for_does_not_date_the_hit_of_its_row() {
    const WRITTEN: [Alone; 4] = [
        ("r", "x", 3, false),
        ("r", "y", 3, false),
        ("r", "z", 1, false),
        ("q", "x", 2, false),
    ];
    for apart in [false, true] {
        for compacted in [false, true] {
            let write = |w: &mut WriteHandle| {
                WRITTEN.chunks(if apart { 1 } else { 4 }).for_each(|some| put_alone(w, some));
                if compacted {
                    w.compact().unwrap();
                }
                take_alone(w, &WRITTEN[1..2]);
            };
            however_it_lies(&write, &|store, when| {
                assert_eq!(
                    both_ways(store, "x", 10, when),
                    ["r", "q"],
                    "one score, and r is of moment 3"
                );
                assert_eq!(both_ways(store, "x", 1, when), ["r"]);
                both_ways(store, "x z", 10, when);
                both_ways(store, "z x", 1, when);
            });
        }
    }
}

/// The first document of a row is one the reader is not given: the others score as one hit, also when the file of the
/// words was read whole because most of its numbers were of documents that had gone.
#[test]
fn a_row_whose_first_document_is_hidden_is_one_hit_whatever_became_of_its_numbers() {
    // The term that sorts first as a posting is the one written alone.
    let mut words = ["xa", "xb", "xc"];
    words.sort_by_key(|word| term_id(word).to_stored());
    let [a, x, y] = words;
    let filler: Vec<String> = (0..70_000).map(|n| format!("more {n}")).collect();
    let filler: Vec<Alone> = filler.iter().map(|row| (row.as_str(), "w", 9, false)).collect();
    let write = |w: &mut WriteHandle| {
        put_alone(w, &[("r", a, 2, false)]);
        put_alone(w, &[("r", x, 2, false), ("r", y, 2, false)]);
        put_alone(w, &[("r", "z", 1, true)]);
        put_alone(w, &[("q", x, 2, false)]);
        put_alone(w, &filler);
        take_alone(w, &filler);
        w.compact().unwrap();
    };
    however_it_lies(&write, &|store, when| {
        assert_eq!(both_ways(store, &format!("{x} {y}"), 2, when), ["r", "q"], "{when}");
        assert_eq!(both_ways(store, &format!("{a} {x} {y}"), 2, when), ["r", "q"], "{when}");
        assert_eq!(both_ways(store, &format!("z {y}"), 2, when), ["r"], "{when}");
        assert!(both_ways(store, "z", 2, when).is_empty(), "{when}");
    });
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, failure_persistence: None, ..ProptestConfig::default() })]
    /// Rows whose postings came apart in any way: the packed words answer as the scan of the rows.
    #[test]
    fn postings_written_by_themselves_rank_as_the_scan_of_their_rows(
        acts in proptest::collection::vec((0..4usize, 0..5usize, 1..5u64, 0..5u8, 0..6u8), 1..40),
    ) {
        const ROWS: [&str; 4] = ["r", "q", "p", "o"];
        const TERMS: [&str; 5] = ["ua", "ub", "uc", "ud", "ue"];
        let (dir, key) = (TempDir::new().unwrap(), Arc::new(FileKey::generate()));
        let (mut store, mut w) = Store::open(dir.path(), key.clone(), "test").unwrap();
        for (row, term, at, hidden, act) in acts {
            let one = (ROWS[row], TERMS[term], at, hidden == 0);
            match act {
                0 => take_alone(&mut w, &[one]),
                1 => {
                    put_alone(&mut w, &[one, (ROWS[row], TERMS[(term + 1) % 5], at, hidden == 0)]);
                    w.compact().unwrap();
                }
                2 => {
                    drop((store, w));
                    (store, w) = Store::open(dir.path(), key.clone(), "test").unwrap();
                }
                _ => put_alone(&mut w, &[one]),
            }
            for words in ["ua", "ue ub", "ud ua uc", "ua ub uc ud ue"] {
                both_ways(&store, words, 10, "all");
                both_ways(&store, words, 1, "the first");
            }
        }
    }
}
