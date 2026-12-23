//! A vault written before the lists held the words, each posting and each word document a row of its own: it opens as
//! the vault it would be had this build written it, row for row, and answers the same.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_memory::SourceMark;
use core_memory::index::{
    Hit, INDEX_TABLES, IndexDoc, Posting, Query, RowEntries, TABLE_DOCUMENT, TABLE_POSTING, TABLE_ROW, WordDocument, document_key, encode_row_key,
    entries_for, posting_key, remove_entries, search, search_narrowed,
};
use core_rows::scope::{Axis, Moment, Place, Window};
use core_rows::words::Counted;
use core_rows::store::{Batch, Change, Draft, Indexed, Row, RowKey, Stamp, View, Want, WholeView};
use core_scope::{ScopeValue, Sight};
use core_secret::FileKey;
use core_store::{Snapshot, Store, WriteHandle};
use proofs_harness::proptest::{self, prelude::*};
use std::collections::BTreeMap;
use std::path::Path;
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
    let list = had.get(&RowKey::new(TABLE_ROW, encoded.clone())).and_then(|r| r.read::<RowEntries>());
    if let Some(list) = list {
        assert!(list.counted.is_none(), "written as before");
        let postings = list.terms.iter().map(|term| posting_key(term, &encoded));
        for key in postings.chain([document_key(&list.of, &encoded)]) {
            steps.insert(key.clone(), Want::Delete(key));
        }
    }
    let mut out = Batch::new();
    for want in batch.wants {
        let Want::Put(draft) = &want else {
            out.wants.push(want);
            continue;
        };
        let list = postcard::from_bytes::<RowEntries>(&draft.body).ok().filter(|_| draft.key.table == TABLE_ROW);
        let Some((of, terms, counted)) = list.as_ref().and_then(|l| Some((&l.of, &l.terms, l.counted.as_ref()?))) else {
            out.wants.push(want);
            continue;
        };
        let mut put = |key: RowKey, kind: Name, body: Vec<u8>| {
            let draft = Draft::new(key.clone(), kind, of.place, body);
            steps.insert(key, Want::Put(draft));
        };
        let length = counted.length;
        for (term, frequency) in terms.iter().zip(&counted.frequency) {
            let posting = Posting { of: of.clone(), frequency: *frequency, length };
            put(posting_key(term, &encoded), TABLE_POSTING, postcard::to_allocvec(&posting).unwrap());
        }
        let document = WordDocument { of: of.clone(), length };
        put(document_key(of, &encoded), TABLE_DOCUMENT, postcard::to_allocvec(&document).unwrap());
        // The body of before ended where the words begin: one byte less, for the words that are not there.
        let bare = postcard::to_allocvec(&RowEntries { counted: None, ..list.clone().unwrap() }).unwrap();
        put(draft.key.clone(), TABLE_ROW, bare[..bare.len() - 1].to_vec());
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
}

impl Bench {
    fn open(folder: &Path, key: &Arc<FileKey>) -> Bench {
        let (store, handle) = Store::open(folder, key.clone(), "test").unwrap();
        Bench { store, handle }
    }

    fn apply(&mut self, at: u64, batch: Batch) {
        self.handle.apply(Change::from_batch(Batch { expects: Vec::new(), ..batch }, &stamp(at))).unwrap();
    }
}

/// Every row with the commit that put it. The list of a text without a word is left as it was written: it has no
/// posting to pack, and reads the same.
fn all(store: &Store) -> Vec<(RowKey, Row, Option<u64>)> {
    let view = store.snapshot();
    let as_now = |key: &RowKey, row: &Row| {
        let mut row = row.clone();
        if let Some(list) = row.read::<RowEntries>().filter(|list| key.table == TABLE_ROW && list.terms.is_empty()) {
            row.body = postcard::to_allocvec(&RowEntries { counted: Some(Counted { length: [0; 4], frequency: Vec::new() }), ..list }).unwrap();
        }
        row
    };
    view.raw_rows().map(|(key, row)| (key.clone(), as_now(key, row), view.written_at(key))).collect()
}

fn found(store: &Store) -> Vec<Vec<Hit>> {
    let scopes = [sees(world(), None, u8::MAX), sees(room(0), None, 0), sees(world(), Some(4), 1)];
    let queries = ["tea", "sencha walks the river", "京都", "walking a naïve e-mail"];
    let mut out = Vec::new();
    for (scope, words) in scopes.iter().flat_map(|scope| queries.iter().map(move |words| (scope, words))) {
        let query = Query { words: Some(words.to_string()), limit: 10, ..Query::default() };
        out.push(search(&store.snapshot(), scope, &query));
        out.push(search_narrowed(&store.snapshot(), &query));
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn a_vault_of_before_opens_as_the_vault_this_build_writes(acts in proptest::collection::vec(act(), 1..24)) {
        let (dir_now, dir_before, file_key) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), Arc::new(FileKey::generate()));
        let mut now = Bench::open(dir_now.path(), &file_key);
        let mut before = Bench::open(dir_before.path(), &file_key);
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
                    let old = as_before(&before.store.snapshot(), &d.row, batch.clone());
                    now.apply(at, batch);
                    before.apply(at, old);
                }
                Act::Remove { row } => {
                    let batch = remove_entries(&now.store.snapshot(), &note(*row));
                    if batch.is_empty() {
                        continue;
                    }
                    let old = as_before(&before.store.snapshot(), &note(*row), batch.clone());
                    now.apply(at, batch);
                    before.apply(at, old);
                }
                Act::Compact => {
                    before.handle.compact().unwrap();
                }
            }
        }
        // Read as it stands, each row still its own: the same hits.
        prop_assert_eq!(found(&before.store), found(&now.store));
        // Opened by this build: the same rows, the same commits, the same hits; and again from the image it then writes.
        for _ in 0..2 {
            drop(before);
            before = Bench::open(dir_before.path(), &file_key);
            prop_assert_eq!(all(&before.store), all(&now.store));
            prop_assert_eq!(found(&before.store), found(&now.store));
            before.handle.compact().unwrap();
        }
        // An erase by the row key alone leaves nothing of the row, there as here.
        for row in 0..6 {
            for bench in [&mut before, &mut now] {
                let batch = remove_entries(&bench.store.snapshot(), &note(row));
                if !batch.is_empty() {
                    bench.apply(99, batch);
                }
            }
        }
        for bench in [&before, &now] {
            let view = bench.store.snapshot();
            prop_assert!(INDEX_TABLES.iter().all(|table| view.scan(table, &[]).is_empty()));
        }
    }
}
