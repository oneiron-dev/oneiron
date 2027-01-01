use super::fixture::{Letters, Vault, human, id, reader, record_at, register, whole};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_memory::index::{
    VectorEncoding::{F16, F32, I8},
    *,
};
use core_memory::{Body, erase_begin, index_arrived_many, kinds, narrowed::stored_vector, stored};
use core_rows::scope::{Axis, Moment, Place, Window};
use core_rows::store::{
    Batch, Change, Draft, Expected, Indexed, Row, RowKey, View, Want, words::STALE,
};
use core_scope::{ScopeValue, Sight};
use core_store::Snapshot;
use proptest::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const NOTE: Name = Name::new("test.note");
const ALL: Indexed = Indexed {
    words: true,
    vector: true,
    graph: true,
};
fn scope(floor: u8) -> ScopeValue {
    reader(vec![Sight {
        place: whole(),
        window: Window::ALWAYS,
        floor,
    }])
}
pub(super) fn all() -> ScopeValue {
    scope(u8::MAX)
}
pub(super) fn room(name: &str) -> Place {
    Place {
        project: Axis::One(id(name)),
        ..whole()
    }
}
pub(super) fn note(name: &str) -> RowKey {
    RowKey::new(NOTE, name.as_bytes())
}
fn encoded(name: &str) -> Vec<u8> {
    encode_row_key(&note(name))
}
pub(super) fn doc(name: &str, place: Place, text: &str) -> IndexDoc {
    let mut doc = IndexDoc::new(note(name), place, Moment(1), 0);
    doc.text = Some(text.to_owned());
    doc
}
fn hit(row: RowKey, score: f32) -> Hit {
    Hit { row, score }
}
fn query(text: &str, limit: usize) -> Query {
    Query {
        vector: Numbers.embed(text),
        limit,
        ..Query::default()
    }
}
struct Numbers;
impl Embedder for Numbers {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        Some(
            text.split_whitespace()
                .map(|n| n.parse().unwrap())
                .collect(),
        )
    }
}
struct Silent;
impl Embedder for Silent {
    fn embed(&self, _: &str) -> Option<Vec<f32>> {
        None
    }
}
fn entry(doc: &IndexDoc, space: Id) -> VectorEntry {
    let text = doc.text.as_ref().unwrap();
    VectorEntry {
        of: IndexedRow::of(doc),
        vector: Numbers.embed(text).unwrap(),
        text: text_fingerprint(text),
        space,
    }
}
fn filled(fill: VectorFill) -> Batch {
    let VectorFill::Filled(batch) = fill else {
        panic!("vector fill was owed")
    };
    batch
}
impl Vault {
    fn write(&mut self, batch: Batch) {
        self.apply(&human(1), batch)
    }
    fn stale(&mut self, batch: Batch) {
        let change = Change::from_batch(batch, &Self::stamp(&human(1)));
        assert_eq!(self.handle.apply(change).unwrap_err().word, STALE);
    }
    pub(super) fn store_index(&mut self, doc: &IndexDoc) {
        self.write(entries_for(&self.view(), doc, &ALL))
    }
    fn remove_index(&mut self, row: &RowKey) {
        self.write(remove_entries(&self.view(), row))
    }
    fn add_space(&mut self, entry: VectorEntry, encoding: VectorEncoding) {
        self.write(GraphVectorIndex::new(&self.view()).upsert_space(entry, encoding))
    }
}
fn indexed(name: &str, place: Place, text: &str) -> (Vault, IndexDoc) {
    let mut v = Vault::new();
    let d = doc(name, place, text);
    v.store_index(&d);
    v.drain_vectors(2, &Numbers);
    (v, d)
}
fn nodes(v: &dyn View, space: Id, key: &[u8]) -> Vec<Vec<u8>> {
    v.get(&node_key(&space, key))
        .unwrap()
        .body::<NodeEntry>()
        .unwrap()
        .neighbours
}

struct Flat<'a>(&'a dyn View);
impl VectorIndex for Flat<'_> {
    fn upsert(&self, mut entry: VectorEntry, encoding: VectorEncoding) -> Batch {
        let key = vector_key(&encode_row_key(&entry.of.row));
        entry.vector = StoredVector::encode(&entry.vector, encoding).decode();
        Batch::new().put(stored::draft(key, TABLE_VECTOR, entry.of.place, &entry))
    }
    fn remove(&self, row: &RowKey) -> Batch {
        remove_entries(self.0, row)
    }
    fn search(
        &self,
        vector: &[f32],
        space: Id,
        top_k: usize,
        funnel: Option<MrlFunnel>,
        scope: &ScopeValue,
    ) -> Vec<Hit> {
        let q = Query {
            vector: Some(vector.to_vec()),
            vector_space: Some(space),
            limit: top_k,
            ..Query::default()
        };
        search_with_funnel(self.0, scope, &q, funnel.unwrap_or_default())
    }
}

#[test]
fn a_custom_vector_index_can_replace_search_and_erase_through_the_same_port() {
    let mut v = Vault::new();
    let initial = entry(&doc("flat", whole(), "0 1"), unnamed_space());
    let row = initial.of.row.clone();
    for vector in [vec![0., 1.], vec![1., 0.]] {
        let view = v.view();
        let backend: &dyn VectorIndex = &Flat(&view);
        v.write(backend.upsert(
            VectorEntry {
                vector,
                ..initial.clone()
            },
            F32,
        ));
    }
    let view = v.view();
    let backend: &dyn VectorIndex = &Flat(&view);
    let hits = backend.search(
        &[1., 0.],
        unnamed_space(),
        1,
        Some(MrlFunnel::new(1, 1)),
        &all(),
    );
    assert_eq!(hits, [hit(row.clone(), 1.)]);
    assert!(view.scan(&TABLE_VECTOR_NODE, b"").is_empty());
    v.write(backend.remove(&row));
    assert_eq!(vectors_standing_in(&v.view(), unnamed_space()), 0);
}

// The version-two envelope is a wire contract shared with Replica.
fn envelope(e: &VectorEntry, encoding: VectorEncoding) -> Vec<u8> {
    stored::bytes(&(
        0u8,
        2u8,
        &e.of,
        e.text,
        e.space,
        StoredVector::encode(&e.vector, encoding),
    ))
}
fn check_wire(v: &Snapshot, doc: &IndexDoc, encoding: Option<VectorEncoding>) {
    let e = entry(doc, unnamed_space());
    let raw = v.get(&vector_key(&encode_row_key(&doc.row))).unwrap();
    let legacy = stored::read_whole::<VectorEntry>(&raw.body);
    assert_eq!(legacy.is_some(), encoding.is_none());
    if let Some(enc) = encoding {
        assert_eq!(raw.body, envelope(&e, enc));
        let mut unknown = raw.body.clone();
        unknown[1] += 1;
        assert!(decode_vector_entry_bytes(&unknown).is_none());
    } else {
        assert_eq!(legacy.as_ref(), Some(&e));
    }
    let decoded = read_vector_entry(&raw).unwrap();
    assert_eq!(raw.body::<VectorEntry>(), Some(decoded.clone()));
    let expected = StoredVector::encode(&e.vector, encoding.unwrap_or(F32)).decode();
    assert_eq!(decoded.vector, expected);
    let mut longer = raw.body;
    longer.push(0);
    assert!(vector_entry_owner(&longer).is_none());
}
fn move_rows(
    v: &mut Vault,
    rows: impl IntoIterator<Item = (IndexDoc, Option<VectorEncoding>)>,
    query: &Query,
) -> Vec<Hit> {
    let space = unnamed_space();
    let before = v.view();
    let hits = search(&before, &all(), query);
    assert_eq!(hits.len(), query.limit);
    assert_eq!(vectors_standing_in(&before, space), hits.len());
    assert_eq!(vectors_owed_in(&before, space), 0);
    for (mut d, enc) in rows {
        check_wire(&before, &d, enc);
        d.place = room("next");
        d.written.0 *= 2;
        d.level = 1;
        v.store_index(&d);
        check_wire(&v.view(), &d, enc);
    }
    assert_eq!(search(&v.view(), &all(), query), hits);
    hits
}

#[test]
fn the_default_fill_uses_half_precision_alongside_legacy_and_full_vectors() {
    let mut v = Vault::new();
    let text = "1 0.1 -0.4";
    let rows = [("legacy", None), ("half", Some(F16)), ("full", Some(F32))].map(|(name, enc)| {
        let mut d = doc(name, whole(), text);
        d.written = Moment(100);
        v.store_index(&d);
        (d, enc)
    });
    let legacy = entry(&rows[0].0, unnamed_space());
    v.write(Flat(&v.view()).upsert(legacy.clone(), F32));
    v.write(filled(vector_fill_with_encoding(
        &v.view(),
        &encoded("full"),
        &Numbers,
        F32,
    )));
    v.drain_vectors(2, &Numbers);
    for (d, enc) in &rows {
        let raw = v.view().get(&vector_key(&encode_row_key(&d.row))).unwrap();
        assert_eq!(
            read_vector_entry(&raw).unwrap().vector == legacy.vector,
            *enc != Some(F16)
        );
    }
    move_rows(&mut v, rows, &query(text, 3));
}

#[test]
fn the_byte_encoded_vector_wins_when_the_shortlist_is_reranked_on_full_components() {
    let mut v = Vault::new();
    let space = unnamed_space();
    let rows = [
        ("legacy", None, "1 2 1"),
        ("half", Some(F16), "1 1 1"),
        ("full", Some(F32), "1 0 0"),
        ("byte", Some(I8), "1 0.25 1"),
    ]
    .map(|(name, enc, text)| {
        let d = doc(name, whole(), text);
        v.store_index(&d);
        let view = v.view();
        let e = entry(&d, space);
        v.write(match enc {
            None => Flat(&view).upsert(e, F32),
            Some(enc) => GraphVectorIndex::new(&view).upsert(e, enc),
        });
        (d, enc)
    });
    let before = v.view();
    let hits = move_rows(&mut v, rows, &query("1 0 1", 4));
    assert_eq!(
        hits.iter().map(|h| h.row.clone()).collect::<Vec<_>>(),
        ["byte", "half", "full", "legacy"].map(note)
    );
    for view in [before, v.view()] {
        let backend = GraphVectorIndex::new(&view);
        let top = |funnel| backend.search(&[1., 0., 1.], space, 4, funnel, &all());
        assert_eq!(top(None), hits);
        assert_eq!(
            top(Some(MrlFunnel::new(2, 2))),
            [hits[0].clone(), hits[2].clone()]
        );
    }
}

#[test]
fn prefixes_decide_the_shortlist_but_not_the_final_order_or_scores() {
    let mut v = Vault::new();
    for (name, level, text) in [
        ("hidden", 2, "1 0 1"),
        ("prefix", 0, "1 0 0"),
        ("best", 0, "1 0.25 1"),
        ("other", 0, "1 1 0"),
        ("opposite", 0, "-1 0 2"),
        ("short", 0, "1 0"),
    ] {
        let mut d = doc(name, whole(), text);
        d.level = level;
        v.store_index(&d);
    }
    v.drain_vectors(2, &Numbers);
    let view = v.view();
    let scope = scope(0);
    let q = query("1 0 1", 10);
    let exact = search(&view, &scope, &q);
    assert_eq!(exact.len(), 4);
    assert_eq!(exact[0].row, note("best"));
    assert_eq!(exact[1].row, note("prefix"));
    let funnel = |dims, size| search_with_funnel(&view, &scope, &q, MrlFunnel::new(dims, size));
    assert_eq!(funnel(2, 1), exact[1..2]);
    assert_eq!(funnel(2, 2), exact[..2]);
    for (dims, size) in [(2, 4), (2, usize::MAX), (0, 1), (2, 0), (3, 1), (4, 1)] {
        assert_eq!(funnel(dims, size), exact);
    }
    let backend = GraphVectorIndex::new(&view);
    assert_eq!(
        backend.search(
            &[1., 0., 1.],
            unnamed_space(),
            1,
            Some(MrlFunnel::new(2, 2)),
            &scope
        ),
        exact[..1]
    );
}

#[test]
fn erase_then_rebuild_only_relinks_surviving_half_vectors() {
    let mut v = Vault::new();
    let [gone, stays] = ["first", "second"]
        .map(|origin| record_at(&mut v, &human(1), whole(), "abc", vec![], origin));
    v.drain_vectors(2, &Letters);
    let before = v.view();
    let space = unnamed_space();
    assert!(stored_vector(&before, &gone).is_some());
    v.write(erase_begin(&before, &human(1), &gone).unwrap().1);
    for rebuild in [false, true] {
        if rebuild {
            v.remove_index(&stays);
            let both = [gone.clone(), stays.clone()];
            v.write(index_arrived_many(&v.view(), &both, &register(kinds())));
            v.drain_vectors(2, &Letters);
        }
        let view = v.view();
        let key = encode_row_key(&gone);
        for key in [vector_key(&key), text_key(&key), node_key(&space, &key)] {
            assert!(view.get(&key).is_none());
        }
        assert!(stored_vector(&view, &gone).is_none());
        let query = Query {
            vector: Letters.embed("abc"),
            limit: 5,
            ..Query::default()
        };
        let hits = search(&view, &all(), &query);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].row, stays);
        assert_eq!(vectors_standing_in(&view, space), 1);
        if rebuild {
            assert!(nodes(&view, space, &encode_row_key(&stays)).is_empty());
        }
    }
}
fn guard_set(batch: &Batch) -> BTreeMap<RowKey, Expected> {
    let guards: BTreeMap<_, _> = batch
        .expects
        .iter()
        .map(|g| (g.key.clone(), g.is))
        .collect();
    assert_eq!(guards.len(), batch.expects.len(), "one condition per key");
    guards
}
fn node_writes(batch: &Batch) -> usize {
    batch
        .wants
        .iter()
        .filter(|w| matches!(w, Want::Put(d) if d.key.table == TABLE_VECTOR_NODE))
        .count()
}
#[test]
fn one_batch_writes_each_node_once_and_preserves_full_search() {
    let (mut single, mut many) = (Vault::new(), Vault::new());
    let mut single_writes = 0;
    let docs: Vec<_> = (0..64)
        .map(|n| doc(&format!("r{n:02}"), whole(), &format!("127 {n} 0")))
        .collect();
    let keys: Vec<_> = docs
        .iter()
        .map(|d| {
            single.store_index(d);
            many.store_index(d);
            let key = encode_row_key(&d.row);
            let batch = filled(vector_fill(&single.view(), &key, &Numbers));
            single_writes += node_writes(&batch);
            single.write(batch);
            key
        })
        .collect();
    let fill = vector_fill_batch_with_encoding(&many.view(), &keys, &Numbers, I8);
    assert_eq!(fill.cleared, keys);
    assert!(fill.no_answer.is_empty());
    let count = node_writes(&fill.batch);
    assert_eq!(count, keys.len());
    assert!(count < single_writes);
    assert_eq!(guard_set(&fill.batch).len(), keys.len() * 3);
    many.write(fill.batch);
    let view = many.view();
    let space = unnamed_space();
    for (key, d) in keys.iter().zip(&docs) {
        assert_eq!(nodes(&view, space, key).len(), keys.len() - 1);
        assert_eq!(
            view.get(&vector_key(key)).unwrap().body,
            envelope(&entry(d, space), I8)
        );
    }
    let top =
        |v: &Snapshot| GraphVectorIndex::new(v).search(&[127., 31., 0.], space, 10, None, &all());
    let hits = top(&single.view());
    assert_eq!(hits.len(), 10);
    assert_eq!(top(&view), hits);
}

#[derive(Default)]
struct Calls(RefCell<Vec<String>>);
impl Embedder for Calls {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        self.0.borrow_mut().push(text.to_owned());
        match text {
            "none" => None,
            "empty" => Some(vec![]),
            "nan" => Some(vec![f32::NAN, 1.]),
            "fresh" => Some(vec![0., 1.]),
            _ => panic!("unexpected request {text}"),
        }
    }
}
fn relink(prefix: &[&str]) {
    let mut v = Vault::new();
    let space = unnamed_space();
    for (name, text) in [
        ("linked", "1 0"),
        ("held", "1 0.5"),
        ("fresh", "fresh"),
        ("none", "none"),
        ("empty", "empty"),
        ("nan", "nan"),
        ("blank", " "),
    ] {
        v.store_index(&doc(name, whole(), text));
    }
    let [linked, held, fresh, wrong] = ["linked", "held", "fresh", "wrong"].map(encoded);
    let unanswered = vector_fill_batch(&v.view(), std::slice::from_ref(&fresh), &Silent);
    assert_eq!(unanswered.no_answer, [fresh.clone()]);
    assert!(unanswered.cleared.is_empty() && unanswered.batch.is_empty());
    let seed = vector_fill_batch(&v.view(), &[linked.clone(), held.clone()], &Numbers);
    v.write(seed.batch);
    let text = v.view().get(&text_key(&fresh)).unwrap();
    let copy = Draft::new(text_key(&wrong), TABLE_TEXT, whole(), text.body);
    v.write(Batch::new().delete(node_key(&space, &held)).put(copy));
    let view = v.view();
    let pending = ["none", "empty", "nan"].map(encoded);
    let mut tail: Vec<_> = [
        "none", "none", "empty", "fresh", "empty", "nan", "held", "fresh", "nan", "held", "linked",
        "linked", "none", "blank", "missing", "wrong",
    ]
    .map(encoded)
    .into();
    tail.insert(7, b"not-a-row-key".to_vec());
    tail.push(vec![]);
    let markers: Vec<_> = prefix.iter().copied().map(encoded).chain(tail).collect();
    let (retry, clear): (Vec<_>, Vec<_>) =
        markers.iter().cloned().partition(|m| pending.contains(m));
    let calls = Calls::default();
    let result = vector_fill_batch_with_encoding(&view, &markers, &calls, I8);
    assert_eq!(result.cleared, clear);
    assert_eq!(result.no_answer, retry);
    let mut asks = calls.0.into_inner();
    asks.sort();
    assert_eq!(asks, ["empty", "fresh", "nan", "none"]);
    let guards = guard_set(&result.batch);
    for key in [text_key(&held), text_key(&fresh), node_key(&space, &linked)] {
        assert_eq!(
            guards[&key],
            Expected::Version(view.get(&key).unwrap().version())
        );
    }
    assert_eq!(guards[&vector_key(&fresh)], Expected::Absent);
    assert_eq!(guards.len(), 6);
    assert_eq!(result.batch.wants.len(), 5);
    v.write(result.batch);
    let after = v.view();
    for key in pending {
        assert!(!guards.contains_key(&text_key(&key)));
        assert!(after.get(&vector_key(&key)).is_none());
    }
    assert!(after.get(&vector_key(&fresh)).is_some());
    assert_eq!(after.get(&vector_key(&held)), view.get(&vector_key(&held)));
    for key in [linked, held, fresh] {
        assert_eq!(nodes(&after, space, &key).len(), 2);
    }
}
#[test]
fn the_first_answer_can_be_a_relink_or_a_retry() {
    relink(&["linked", "held", "fresh", "fresh", "held"]);
    relink(&[]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]
    #[test]
    fn repeated_markers_follow_one_answer_and_one_guard_per_row(
        prefix in prop::collection::vec(
            prop::sample::select(vec![
                "none", "empty", "nan", "held", "fresh", "linked", "blank", "missing", "wrong",
            ]), 0..40,
        ),
    ) {
        relink(&prefix);
    }
}

#[test]
fn last_write_moves_between_active_spaces() {
    let mut v = Vault::new();
    let old = unnamed_space();
    let new = id("new");
    let row = |name, space| entry(&doc(name, whole(), "1"), space);
    let add = |v: &Vault, entries| GraphVectorIndex::new(&v.view()).upsert_many(entries, I8);
    v.write(add(&v, vec![row("a", old), row("b", old)]));
    let batch = add(
        &v,
        vec![row("a", old), row("c", old), row("d", new), row("a", new)],
    );
    let mut written = BTreeSet::new();
    for w in &batch.wants {
        let key = match w {
            Want::Put(d) => &d.key,
            Want::Delete(k) => k,
            Want::Owe { .. } => panic!(),
        };
        assert!(written.insert(key));
    }
    v.write(batch);
    let view = v.view();
    let a = encoded("a");
    assert!(view.get(&node_key(&old, &a)).is_none());
    assert_eq!(
        read_vector_entry(&view.get(&vector_key(&a)).unwrap())
            .unwrap()
            .space,
        new
    );
    for (space, name, neighbour) in [(old, "b", "c"), (new, "a", "d")] {
        assert_eq!(nodes(&view, space, &encoded(name)), [encoded(neighbour)]);
    }
}
struct CountingView<'a> {
    view: &'a Snapshot,
    visited: Cell<usize>,
}

impl View for CountingView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        let row = self.view.get(key);
        if key.table == TABLE_VECTOR && row.is_some() {
            self.visited.set(self.visited.get() + 1);
        }
        row
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let rows = self.view.scan(table, prefix);
        if *table == TABLE_VECTOR {
            self.visited.set(self.visited.get() + rows.len());
        }
        rows
    }

    fn scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        let rows = self.view.scan_range(table, from, to, limit);
        if *table == TABLE_VECTOR {
            self.visited.set(self.visited.get() + rows.len());
        }
        rows
    }

    fn seq(&self) -> u64 {
        self.view.seq()
    }
}

#[test]
fn every_enclosed_place_has_the_search_prefix_and_the_owners_erase_key() {
    let axes = [Axis::Whole, Axis::One(id("a")), Axis::One(id("b"))];
    let mut places = Vec::new();
    for project in axes {
        for relationship in axes {
            for facet in axes {
                places.push(Place {
                    project,
                    relationship,
                    facet,
                    ..whole()
                });
            }
        }
    }
    let space = unnamed_space();
    let row = note("with\0separator");
    let encoded = encode_row_key(&row);
    let mut distinct = BTreeSet::new();
    for inner in &places {
        let stored = vector_partition_key(&space, inner, &encoded);
        assert_eq!(decode_row_key(&stored.key), Some(row.clone()));
        for outer in &places {
            if inner.is_inside(outer) {
                assert!(
                    stored
                        .key
                        .starts_with(&vector_place_scan_prefix(&space, outer))
                );
            }
        }
        assert!(distinct.insert(stored));
    }
}

#[test]
fn overlapping_places_score_each_enclosed_vector_once_even_after_a_wildcard() {
    let mut v = Vault::new();
    let project = room("project");
    let room = Place {
        relationship: Axis::One(id("room")),
        ..project
    };
    let thread = Place {
        facet: Axis::One(id("thread")),
        ..room
    };
    let places = [whole(), project, room, thread];
    for (n, place) in places.into_iter().enumerate() {
        v.store_index(&doc(&n.to_string(), place, "3 4"));
    }
    v.drain_vectors(2, &Numbers);
    let view = v.view();
    let across_rooms = Place {
        relationship: Axis::Whole,
        ..thread
    };
    for inside in [
        vec![project, room],
        vec![room, across_rooms],
        vec![thread],
        vec![whole()],
    ] {
        let expected: Vec<_> = places
            .iter()
            .enumerate()
            .filter(|(_, place)| place.is_inside_one_of(&inside))
            .map(|(n, _)| Hit {
                row: note(&n.to_string()),
                score: 0.6,
            })
            .collect();
        let query = Query {
            inside,
            vector: Some(vec![1.0, 0.0]),
            limit: 10,
            ..Query::default()
        };
        assert_eq!(search_narrowed(&view, &query), expected);
        assert_eq!(search(&view, &all(), &query), expected);
    }
}

#[test]
fn scans_only_visit_requested_places_and_spaces() {
    let space = id("one");
    let (a, b) = (room("a"), room("b"));
    let mut v = Vault::new();
    let mut entries = Vec::new();
    for (place, model, count) in [(b, space, 200), (a, id("two"), 200), (a, space, 5)] {
        for _ in 0..count {
            let d = doc(&format!("r{:03}", entries.len()), place, "1 0");
            entries.push(entry(&d, model));
        }
    }
    v.write(GraphVectorIndex::new(&v.view()).upsert_many(entries, F16));
    let view = CountingView {
        view: &v.view(),
        visited: Cell::default(),
    };
    let q = Query {
        vector_space: Some(space),
        tables: vec![NOTE],
        inside: vec![a],
        ..query("1 0", 10)
    };
    let expected: Vec<_> = (400..405)
        .map(|n| hit(note(&format!("r{n}")), 1.))
        .collect();
    assert_eq!(search(&view, &all(), &q), expected);
    assert!(view.visited.take() <= 10);
    assert_eq!(
        search_with_funnel(&view, &all(), &q, MrlFunnel::new(1, 10)),
        expected
    );
    assert!(view.visited.take() <= 10);
}

#[test]
fn unscoped_scans_skip_primary_duplicates_and_foreign_spaces() {
    let mut v = Vault::new();
    let wanted = id("wanted");
    let entries = [("match", wanted), ("foreign", id("elsewhere"))]
        .map(|(name, space)| entry(&doc(name, whole(), "1"), space));
    v.write(GraphVectorIndex::new(&v.view()).upsert_many(entries.into(), F16));
    let view = CountingView {
        view: &v.view(),
        visited: Cell::default(),
    };
    let q = Query {
        vector_space: Some(wanted),
        ..query("1", 5)
    };
    let expected = [hit(note("match"), 1.)];
    assert_eq!(search_narrowed(&view, &q), expected);
    assert!(view.visited.take() <= 2);
    assert_eq!(search(&view, &all(), &q), expected);
    assert!(view.visited.take() <= 2);
}

struct Other;
impl Embedder for Other {
    fn embed(&self, _: &str) -> Option<Vec<f32>> {
        Some(vec![0., 1.])
    }
    fn space(&self) -> Id {
        id("other")
    }
}

#[test]
fn me_29_a_vector_is_kept_only_in_the_embedding_space_it_was_made_in() {
    let (mut v, d) = indexed("rebuild", room("a"), "1 0");
    let key = encode_row_key(&d.row);
    let current = |v: &Vault| read_vector_entry(&v.view().get(&vector_key(&key)).unwrap()).unwrap();
    let old = current(&v);
    assert_eq!(old.space, unnamed_space());
    let view = v.view();
    assert_eq!(vector_fill(&view, &key, &Numbers), VectorFill::NothingOwed);
    assert!(matches!(
        vector_fill(&view, &key, &Other),
        VectorFill::Filled(_)
    ));
    v.write(owe_vectors_again(&view));
    assert_eq!(v.store.markers(&WORK_VECTOR).len(), 1);
    assert_eq!(v.drain_vectors(3, &Other), (1, 0));
    let moved = current(&v);
    assert_eq!(moved.space, Other.space());
    assert_ne!(moved.vector, old.vector);
    assert!(v.store.markers(&WORK_VECTOR).is_empty());
}

#[test]
fn additional_spaces_leave_the_primary_until_promoted() {
    let (mut v, d) = indexed("two models", whole(), "1 0");
    let encoded = encode_row_key(&d.row);
    let primary = vector_key(&encoded);
    let before = v.view();
    let kept = before.get(&primary).unwrap().body::<VectorEntry>().unwrap();
    let fill = |view: &Snapshot| vector_fill_space(view, &encoded, &Other, I8);
    v.write(filled(fill(&before)));
    let view = v.view();
    assert_eq!(fill(&view), VectorFill::NothingOwed);
    let owner = view.get(&primary).unwrap();
    assert_eq!(owner.body::<VectorEntry>(), Some(kept.clone()));
    assert_eq!(entry_of(&primary, &owner), Some(kept.of.clone()));
    let backend = GraphVectorIndex::new(&view);
    let (x, y) = ([1., 0.], [0., 1.]);
    for (space, yes, no) in [(kept.space, x, y), (Other.space(), y, x)] {
        assert!(view.get(&node_key(&space, &encoded)).is_some());
        assert_eq!(vectors_standing_in(&view, space), 1);
        assert_eq!(vectors_owed_in(&view, space), 0);
        let part = vector_partition_key(&space, &whole(), &encoded);
        assert_eq!(decode_row_key(&part.key), Some(d.row.clone()));
        assert_eq!(
            entry_of(&part, &view.get(&part).unwrap()),
            Some(kept.of.clone())
        );
        assert_eq!(
            backend.search(&yes, space, 1, None, &all()),
            [hit(d.row.clone(), 1.)]
        );
        assert!(backend.search(&no, space, 1, None, &all()).is_empty());
    }
    v.write(backend.upsert(
        VectorEntry {
            space: Other.space(),
            vector: y.to_vec(),
            ..kept
        },
        F32,
    ));
    let after = v.view();
    assert_eq!(vectors_standing_in(&after, unnamed_space()), 0);
    assert_eq!(vectors_standing_in(&after, Other.space()), 1);
    assert_eq!(after.get(&primary).unwrap().body[1], 2);
}

fn no_vectors(view: &dyn View) {
    for table in [TABLE_VECTOR, TABLE_VECTOR_NODE] {
        assert!(view.scan(&table, &[]).is_empty())
    }
}
#[test]
fn erasure_and_text_changes_take_every_space_even_after_a_move() {
    for erase in [true, false] {
        let (mut v, mut d) = indexed("many", whole(), "1 2");
        let stale = remove_entries(&v.view(), &d.row);
        for space in [id("second"), id("third")] {
            v.add_space(
                VectorEntry {
                    vector: vec![2., 1.],
                    ..entry(&d, space)
                },
                F32,
            );
        }
        v.stale(stale);
        d.place = room("next");
        d.level = 1;
        d.written = Moment(2);
        v.store_index(&d);
        let view = v.view();
        let vectors = view.scan(&TABLE_VECTOR, &[]);
        assert_eq!(vectors.len(), 4);
        assert!(vectors.iter().all(|(_, r)| r.place == d.place));
        assert_eq!(view.scan(&TABLE_VECTOR_NODE, &[]).len(), 3);
        if erase {
            v.remove_index(&d.row)
        } else {
            d.text = Some("changed".into());
            d.written = Moment(3);
            v.store_index(&d);
        }
        no_vectors(&v.view());
    }
}
#[test]
fn legacy_only_recall_and_partitioned_mrl_keep_the_same_vector() {
    let mut v = Vault::new();
    let space = id("parent");
    let d = doc("old", room("a"), "1 0 1");
    let e = entry(&d, space);
    v.write(Flat(&v.view()).upsert(e.clone(), F32));
    let q = Query {
        vector_space: Some(space),
        inside: vec![d.place],
        ..query("1 0 1", 5)
    };
    let hits = search(&v.view(), &all(), &q);
    assert_eq!(hits, [hit(d.row.clone(), 1.)]);
    v.write(GraphVectorIndex::new(&v.view()).upsert(e, F16));
    let view = v.view();
    assert_eq!(
        search_with_funnel(&view, &all(), &q, MrlFunnel::new(2, 1)),
        hits
    );
    let projected = Query {
        vector: Numbers.embed("1 0"),
        vector_space: Some(mrl_prefix_space(space, 3, 2)),
        ..q
    };
    assert_eq!(search_narrowed(&view, &projected), [hit(d.row, 3.)]);
}

fn legacy_pair() -> (Vault, [IndexDoc; 2]) {
    let mut v = Vault::new();
    let pair = ["a", "b"].map(|name| {
        let d = doc(name, room(name), "1 0");
        v.store_index(&d);
        v.write(Flat(&v.view()).upsert(entry(&d, unnamed_space()), F32));
        d
    });
    (v, pair)
}
fn searchable(v: &Snapshot, docs: &[&IndexDoc], partitions: usize) {
    assert_eq!(
        v.scan(&TABLE_VECTOR, &[VECTOR_PARTITION_TAG]).len(),
        partitions
    );
    assert_eq!(vectors_standing_in(v, unnamed_space()), docs.len());
    let places =
        docs.iter()
            .map(|d| vec![d.place])
            .chain([vec![], vec![room("a")], vec![room("b")]]);
    for inside in places {
        let expected: Vec<_> = docs
            .iter()
            .filter(|d| inside.is_empty() || inside.contains(&d.place))
            .map(|d| hit(d.row.clone(), 1.))
            .collect();
        let q = Query {
            inside,
            ..query("1 0", 10)
        };
        assert_eq!(search_narrowed(v, &q), expected);
        assert_eq!(search(v, &all(), &q), expected);
    }
}
#[test]
fn moving_one_legacy_vector_keeps_both_visible_until_a_fill_partitions_all_three() {
    let (mut v, [mut a, b]) = legacy_pair();
    a.place = room("moved");
    v.store_index(&a);
    searchable(&v.view(), &[&a, &b], 0);
    let mut c = doc("c", room("c"), "1 0");
    c.written = Moment(2);
    v.store_index(&c);
    v.write(filled(vector_fill(&v.view(), &encoded("c"), &Numbers)));
    searchable(&v.view(), &[&a, &b, &c], 3);
}
#[test]
fn legacy_updates_cannot_overwrite_a_concurrent_fill() {
    for moved in [true, false] {
        let (mut v, [mut a, mut b]) = legacy_pair();
        let old = vector_partition_key(&unnamed_space(), &a.place, &encoded("a"));
        let mut c = doc("c", a.place, "1 0");
        c.written = Moment(2);
        b.place = a.place;
        v.store_index(&b);
        v.store_index(&c);
        let legacy = v.view();
        assert!(
            legacy
                .scan(&TABLE_VECTOR, &[VECTOR_PARTITION_TAG])
                .is_empty()
        );
        if moved {
            a.place = room("b")
        } else {
            a.level = 1
        }
        let stale = entries_for(&legacy, &a, &ALL);
        v.write(filled(vector_fill(&legacy, &encoded("c"), &Numbers)));
        let filled = v.view();
        assert!(filled.get(&old).is_some());
        let primary = vector_key(&encoded("a"));
        assert_eq!(filled.get(&primary), legacy.get(&primary));
        v.stale(stale);
        v.store_index(&a);
        searchable(&v.view(), &[&a, &b, &c], 3);
    }
}

fn partition(d: &IndexDoc, space: Id, vector: Vec<f32>) -> Draft {
    let e = VectorEntry {
        vector,
        ..entry(d, space)
    };
    let key = vector_partition_key(&space, &d.place, &encode_row_key(&d.row));
    Draft::new(key, TABLE_VECTOR, d.place, envelope(&e, F16))
}
#[test]
fn first_arriving_partition_files_legacy_vectors_without_overwriting_the_arrival() {
    let (mut v, [a, b]) = legacy_pair();
    let arriving = partition(&a, unnamed_space(), vec![1., 0.]);
    let batch = vector_arrived_body(&v.view(), &arriving.key.key, Some(&arriving.body));
    assert!(batch.expects.is_empty());
    v.write(Batch::new().put(arriving.clone()).and(batch));
    let after = v.view();
    assert_eq!(after.get(&arriving.key).unwrap().body, arriving.body);
    let other = vector_partition_key(&unnamed_space(), &b.place, &encoded("b"));
    assert!(after.get(&other).is_some());
    searchable(&after, &[&a, &b], 2);
}
#[test]
fn a_replacement_primary_retires_the_old_space_and_extras_before_erase() {
    let (mut v, d) = indexed("multiple", whole(), "1 0");
    let row = encode_row_key(&d.row);
    v.add_space(
        VectorEntry {
            vector: vec![0., 1.],
            ..entry(&d, id("third"))
        },
        I8,
    );
    let before = v.view();
    let incoming = partition(&d, id("second"), vec![1., 1.]);
    let upkeep = vector_arrived_body(&before, &row, Some(&incoming.body));
    let owner = Draft {
        key: vector_key(&row),
        ..incoming.clone()
    };
    v.write(Batch::new().put(incoming).put(owner).and(upkeep));
    let after = v.view();
    for space in [unnamed_space(), id("third")] {
        for key in [
            node_key(&space, &row),
            vector_partition_key(&space, &whole(), &row),
        ] {
            assert!(before.get(&key).is_some());
            assert!(after.get(&key).is_none());
        }
    }
    v.remove_index(&d.row);
    no_vectors(&v.view());
}
#[test]
fn owing_again_repairs_a_missing_partition_without_embedding() {
    let mut v = Vault::new();
    for name in ["a", "b"] {
        v.store_index(&doc(name, whole(), "1 0"));
    }
    v.drain_vectors(2, &Numbers);
    let key = encoded("a");
    let space = unnamed_space();
    let part = vector_partition_key(&space, &whole(), &key);
    v.write(Batch::new().delete(part.clone()));
    let before = v.view();
    let owner = vector_key(&key);
    assert!(before.get(&node_key(&space, &key)).is_some());
    v.write(owe_vectors_again(&before));
    let marker = v
        .store
        .markers(&WORK_VECTOR)
        .into_iter()
        .find(|m| m.key == key)
        .unwrap();
    v.write(filled(vector_fill(&v.view(), &marker.key, &Silent)));
    let after = v.view();
    assert_eq!(after.get(&owner), before.get(&owner));
    assert!(after.get(&part).is_some());
}

#[test]
fn the_index_excludes_rows_with_named_readers_and_their_derivatives() {
    use core_memory::{Lineage, SourceMark, is_held, lineage_draft};
    use core_rows::readers::Readers;
    let mut v = Vault::new();
    let place = room("a");
    let text = "lantern harbour";
    let mut admitted = BTreeSet::new();
    for (name, restricted) in [("plain", false), ("restricted", true)] {
        let mut source = doc(name, place, text);
        source.written = Moment(10);
        let mut child = doc(&format!("derived-{name}"), place, text);
        child.written = Moment(20);
        let mut lineage = Lineage::default();
        lineage.written_from.insert(source.row.clone());
        lineage.sources.insert(
            source.row.clone(),
            SourceMark::Seen {
                place,
                written: source.written,
                level: 0,
            },
        );
        child.sources = lineage.marks();
        let draft = |d: &IndexDoc| Draft::new(d.row.clone(), NOTE, place, d.row.key.clone());
        let names = restricted.then(|| Readers::named([id("alice")]));
        v.write(
            Batch::new()
                .put(draft(&source).with_readers(names))
                .put(draft(&child))
                .put(lineage_draft(&child.row, place, &lineage)),
        );
        for d in [source, child] {
            v.store_index(&d);
            assert!(!is_held(&v.view(), &d.row));
            if !restricted {
                admitted.insert(d.row);
            }
        }
    }
    v.drain_vectors(21, &Letters);
    let v = v.view();
    for q in [
        Query {
            words: Some(text.into()),
            limit: 10,
            ..Query::default()
        },
        Query {
            vector: Letters.embed(text),
            limit: 10,
            ..Query::default()
        },
    ] {
        assert_eq!(
            search_narrowed(&v, &q).len(),
            4,
            "all four rows are indexed"
        );
        for scope in [
            all(),
            ScopeValue {
                reader: id("alice"),
                ..all()
            },
        ] {
            let hits: BTreeSet<_> = search(&v, &scope, &q).into_iter().map(|h| h.row).collect();
            assert_eq!(hits, admitted);
        }
    }
}
