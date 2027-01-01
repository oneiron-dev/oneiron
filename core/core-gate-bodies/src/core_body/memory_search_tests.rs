use super::part_a::memory::{
    DocumentAt, DocumentEditForm, DocumentSeen, EDIT_DOCUMENT, KindSelection, PUT_RECORD,
    READ_BY_KIND, READ_BY_PLACE, READ_BY_TIME, READ_DOCUMENT, READ_DOCUMENT_AT, READ_ROW, SEARCH,
    SearchHit, SearchQuery, SeenRow, TableSelection, TimeSelection,
};
use super::part_a::testing::{
    Bench, id, output, project, record_input, registered, text_query, world,
};
use crate::types::{CoreAnswer, CoreVerb, ReadState};
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_gate_read::overlay::Overlay;
use core_gate_read::view::{BodyOf, NarrowedView, Reader, viewer_row_level};
use core_memory::index::{
    GRAPH_FROM, IndexedRow, NodeEntry, TABLE_DOCUMENT, TABLE_POSTING, TABLE_VECTOR,
    TABLE_VECTOR_NODE, VectorEntry, encode_row_key, node_key, text_fingerprint, unnamed_space,
    vector_key,
};
use core_memory::shapes::KIND_RECORD;
use core_pack_api::ActContext;
use core_people::PersonKind;
use core_rows::memory::{EntityBody, Hit, Query, Source, TABLE_ENTITY, TABLE_RECORD, record_key};
use core_rows::readers::Readers;
use core_rows::scope::{Moment, Place, ScopeValue, Window, level};
use core_rows::store::{Batch, Draft, Row, RowIndex, RowKey, StagedView, View};
use core_scope::disclosure::{Clamp, DisclosureProfile, DisclosureSurface, Tier, effective_tier};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;

struct Read<'a> {
    bench: &'a Bench,
    verb: CoreVerb,
    frame: Vec<u8>,
    cx: ActContext,
}

impl Read<'_> {
    fn run(&self, view: &dyn View) -> Result<CoreAnswer, Refusal> {
        let mut facts = self.bench.facts();
        facts.grant_basis = self.bench.grant_basis(&self.cx.actor);
        let answer = (self.verb.run)(&self.cx, view, &self.frame, &facts)?;
        assert!(answer.batch.is_empty() && answer.acts.is_empty());
        Ok(answer)
    }

    fn by(mut self, who: Holder, scope: &ScopeValue) -> Self {
        self.cx.actor = who;
        self.cx.for_whom = who;
        self.cx.scope = scope.clone();
        self
    }

    fn bytes(&self, view: &dyn View) -> Vec<u8> {
        self.run(view).unwrap().output
    }

    fn read<T: DeserializeOwned>(&self, view: &dyn View) -> T {
        output(&self.run(view).unwrap())
    }

    fn hits(&self, view: &dyn View) -> Vec<RowKey> {
        self.read::<Vec<SearchHit>>(view)
            .into_iter()
            .map(|hit| hit.key)
            .collect()
    }
}

struct Corpus {
    bench: Bench,
    owner: Holder,
    member: Holder,
}

impl Corpus {
    fn new() -> Self {
        let (mut bench, owner) = Bench::new().indexed().with_owner();
        let member = bench.person("bob", PersonKind::Human);
        Self {
            bench,
            owner,
            member,
        }
    }

    fn apply(&mut self, batch: Batch) {
        self.bench.apply(self.owner.id, batch).unwrap();
    }

    fn put(&mut self, place: Place, text: &str, level: u8) -> RowKey {
        let mut record = record_input(text, Source::Observed);
        record.level = level;
        self.bench.ask(&PUT_RECORD, self.owner, place, &record)
    }

    fn rewrite(&self, key: &RowKey, readers: Option<Readers>) -> Draft {
        let row = self.bench.view().get(key).unwrap();
        Draft::new(key.clone(), row.kind, row.place, row.body).with_readers(readers)
    }

    fn restrict(&mut self, key: &RowKey) {
        let draft = self.rewrite(key, Some(Readers::named([self.owner.id])));
        self.apply(Batch::new().put(draft));
    }

    fn request(&self, verb: &Name, place: Place, args: &impl Serialize) -> Read<'_> {
        let verb = registered(verb);
        let (frame, cx) = self.bench.framed(
            &verb,
            self.owner,
            place,
            postcard::to_allocvec(args).unwrap(),
        );
        Read {
            bench: &self.bench,
            verb,
            frame,
            cx,
        }
    }

    fn search(&self, query: &SearchQuery) -> Read<'_> {
        self.request(
            &SEARCH,
            query.inside.first().copied().unwrap_or_else(world),
            query,
        )
    }

    fn judged(&self, state: &ReadState) -> NarrowedView {
        NarrowedView::new(
            state,
            BodyOf::Core,
            Reader::Everything {
                reader: self.owner.id,
                at: self.bench.now(),
            },
            vec![Reader::Value(self.bench.visible_to(
                self.member,
                world(),
                level::PUBLIC,
            ))],
        )
        .judging_writes_by(&[true, true])
    }

    fn multi(&self) -> NarrowedView {
        self.judged(&self.bench.read_state())
    }
}

fn vector(text: Option<&str>, limit: u32) -> SearchQuery {
    SearchQuery {
        words: text.map(str::to_owned),
        vector: Some(vec![1.0, 0.0]),
        tables: vec![TABLE_RECORD],
        limit,
        inside: Vec::new(),
    }
}

fn single_reader(state: &ReadState, scope: &ScopeValue) -> NarrowedView {
    NarrowedView::new(
        state,
        BodyOf::Core,
        Reader::Value(scope.clone()),
        Vec::new(),
    )
}

fn served(view: &NarrowedView) -> BTreeSet<RowKey> {
    view.served().into_iter().map(|row| row.key).collect()
}

fn check_hits(call: &Read<'_>, view: &dyn View, base: &NarrowedView, expected: &[RowKey]) {
    assert_eq!(call.hits(view), expected);
    assert_eq!(served(base), expected.iter().cloned().collect());
}

// A view without a packed index can still supply a distinct per-row read judgement.
// Record the keys fetched and returned, including any filtered out of the final answer.
struct Checked<'a> {
    inner: &'a dyn View,
    scope: Option<ScopeValue>,
    denied: &'a [RowKey],
    fetched: RefCell<BTreeSet<RowKey>>,
    returned: RefCell<BTreeSet<RowKey>>,
    max_page: Cell<usize>,
}

impl<'a> Checked<'a> {
    fn new(inner: &'a dyn View, denied: &'a [RowKey]) -> Self {
        Self {
            inner,
            denied,
            scope: None,
            fetched: Default::default(),
            returned: Default::default(),
            max_page: Cell::new(0),
        }
    }
}

impl View for Checked<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        if core_memory::shapes::is_content_table(&key.table) {
            self.fetched.borrow_mut().insert(key.clone());
        }
        self.inner.get(key)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.inner.scan(table, prefix)
    }

    fn scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        self.max_page.set(self.max_page.get().max(limit));
        self.inner.scan_range(table, from, to, limit)
    }

    fn indexed_entries(
        &self,
        index: &RowIndex,
        from: (&[u8], &[u8]),
        to: Option<&[u8]>,
        limit: usize,
    ) -> Option<Vec<(Vec<u8>, Vec<u8>, Row)>> {
        self.max_page.set(self.max_page.get().max(limit));
        self.inner.indexed_entries(index, from, to, limit)
    }

    fn seq(&self) -> u64 {
        self.inner.seq()
    }

    fn callers_value(&self, key: &RowKey) -> Option<ScopeValue> {
        let scope = self
            .scope
            .clone()
            .or_else(|| self.inner.callers_value(key))?;
        Some(if self.denied.contains(key) {
            ScopeValue::nothing(scope.reader, scope.at)
        } else {
            scope
        })
    }

    fn kind_of(&self, kind: &Name) -> Option<core_rows::store::ReaderRule> {
        self.inner.kind_of(kind)
    }

    fn weighs(&self, begins: bool) -> bool {
        self.inner.weighs(begins)
    }

    fn returns(&self, key: &RowKey) {
        self.returned.borrow_mut().insert(key.clone());
        self.inner.returns(key);
    }
}

#[derive(Default)]
struct IndexReads {
    packed: Cell<usize>,
    word_index: Cell<bool>,
    scanned_words: Cell<bool>,
    graph: Cell<bool>,
}

struct IndexedView<'a> {
    inner: &'a dyn View,
    reads: IndexReads,
}

impl<'a> IndexedView<'a> {
    fn new(inner: &'a dyn View) -> Self {
        Self {
            inner,
            reads: IndexReads::default(),
        }
    }

    fn access(&self, table: &Name) {
        if *table == TABLE_VECTOR_NODE {
            self.reads.graph.set(true);
        }
    }

    fn note_scan(&self, table: &Name) {
        self.access(table);
        if *table == TABLE_DOCUMENT || *table == TABLE_POSTING {
            self.reads.scanned_words.set(true);
        }
    }
}

impl View for IndexedView<'_> {
    fn word_index(&self) -> Option<&dyn core_rows::words::WordIndex> {
        self.reads.word_index.set(true);
        self.inner.word_index()
    }

    fn find_words(
        &self,
        query: &Query,
        scope: Option<&ScopeValue>,
        each: &mut dyn FnMut(Hit) -> bool,
    ) -> Option<()> {
        self.inner.find_words(query, scope, each)?;
        self.reads.packed.set(self.reads.packed.get() + 1);
        Some(())
    }

    fn get(&self, key: &RowKey) -> Option<Row> {
        self.access(&key.table);
        self.inner.get(key)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.note_scan(table);
        self.inner.scan(table, prefix)
    }

    fn scan_in_time(&self, table: &Name, prefix: &[u8], each: &mut dyn FnMut(Row)) -> bool {
        self.note_scan(table);
        self.inner.scan_in_time(table, prefix, each)
    }

    fn scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        self.note_scan(table);
        self.inner.scan_range(table, from, to, limit)
    }

    fn seq(&self) -> u64 {
        self.inner.seq()
    }

    fn fault(&self) -> Option<Refusal> {
        self.inner.fault()
    }

    fn callers_value(&self, key: &RowKey) -> Option<ScopeValue> {
        self.inner.callers_value(key)
    }

    fn kind_of(&self, kind: &Name) -> Option<core_rows::store::ReaderRule> {
        self.inner.kind_of(kind)
    }

    fn row_admitted_for_all_holders(&self, key: &RowKey) -> Option<bool> {
        self.inner.row_admitted_for_all_holders(key)
    }

    fn probe_search_index_get(&self, key: &RowKey) -> Option<Row> {
        self.access(&key.table);
        self.inner.probe_search_index_get(key)
    }

    fn probe_search_index_get_over(
        &self,
        staged: &dyn StagedView,
        key: &RowKey,
    ) -> Option<Option<Row>> {
        self.access(&key.table);
        self.inner.probe_search_index_get_over(staged, key)
    }

    fn probe_search_index_scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.note_scan(table);
        self.inner.probe_search_index_scan(table, prefix)
    }

    fn probe_search_index_scan_in_time(
        &self,
        table: &Name,
        prefix: &[u8],
        each: &mut dyn FnMut(Row),
    ) -> bool {
        self.note_scan(table);
        self.inner
            .probe_search_index_scan_in_time(table, prefix, each)
    }

    fn probe_search_index_scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        self.note_scan(table);
        self.inner
            .probe_search_index_scan_range(table, from, to, limit)
    }

    fn weighs(&self, begins: bool) -> bool {
        self.inner.weighs(begins)
    }

    fn returns(&self, key: &RowKey) {
        self.inner.returns(key)
    }
}

#[test]
fn restricted_edit_hides_text_and_version_but_leaves_the_entity_visible() {
    let mut c = Corpus::new();
    let entity = c
        .bench
        .note(c.owner, b"third-judge-doc", "clover open entity");
    let key = core_memory::entity_key(entity);
    let text = "clover secret edit text";
    let edit = DocumentEditForm::replace(entity, text.into(), None, Source::UserStated, Vec::new());
    c.bench
        .call(&EDIT_DOCUMENT, c.owner, world(), &edit)
        .unwrap();
    let snap = c.bench.view();
    let table = core_memory::shapes::TABLE_DOCUMENT;
    let edits = snap.scan(&table, &entity.0.to_stored());
    assert_eq!(edits.len(), 1);
    let edit_key = RowKey::new(table, edits[0].0.clone());
    let doc = c.request(&READ_DOCUMENT, world(), &entity);
    let head = DocumentAt {
        document: core_rows::document::DocumentId::head(entity),
        at: None,
    };
    let at = c.request(&READ_DOCUMENT_AT, world(), &head);
    let row = c.request(&READ_ROW, world(), &key);
    let search = c.search(&SearchQuery {
        tables: vec![TABLE_ENTITY],
        ..text_query("clover", 10)
    });

    for permitted in [true, false] {
        let denied = if permitted {
            &[][..]
        } else {
            std::slice::from_ref(&edit_key)
        };
        let view = Checked {
            scope: Some(doc.cx.scope.clone()),
            ..Checked::new(&snap, denied)
        };
        assert_eq!(
            doc.read::<Option<String>>(&view).as_deref(),
            permitted.then_some(text)
        );
        match at.run(&view) {
            Ok(answer) => {
                assert!(permitted);
                assert_eq!(output::<Option<DocumentSeen>>(&answer).unwrap().text, text);
            }
            Err(r) => {
                assert!(!permitted);
                assert_eq!(r.word, core_memory::words::NOT_SHOWN);
            }
        }
        let entity = row.read::<Option<SeenRow>>(&view).unwrap();
        let hits: Vec<SearchHit> = search.read(&view);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].key, key);
        for row in [&entity.row, &hits[0].row] {
            assert_eq!(
                row.read::<EntityBody>().unwrap().text_version.is_some(),
                permitted
            );
        }
    }
}

#[test]
fn largest_read_limit_uses_bounded_pages() {
    let mut c = Corpus::new();
    let limit = u32::MAX;
    let kind = KindSelection {
        kind: KIND_RECORD,
        limit,
    };
    let table = TableSelection {
        table: TABLE_RECORD,
        limit,
    };
    let time = TimeSelection {
        table: TABLE_RECORD,
        written: Window::ALWAYS,
        limit,
    };
    let read_all = |c: &Corpus, expected: BTreeSet<RowKey>| {
        let snap = c.bench.view();
        for call in [
            c.request(&READ_BY_KIND, world(), &kind),
            c.request(&READ_BY_PLACE, world(), &table),
            c.request(&READ_BY_TIME, world(), &time),
        ] {
            let view = Checked::new(&snap, &[]);
            let seen: Vec<SeenRow> = call.read(&view);
            assert_eq!(seen.len(), expected.len());
            assert_eq!(
                seen.into_iter().map(|r| r.key).collect::<BTreeSet<_>>(),
                expected
            );
            assert!((1..=core_rows::store::ROWS_A_LOOK).contains(&view.max_page.get()));
        }
    };
    read_all(&c, BTreeSet::new());
    let first = c.put(world(), "first", level::PUBLIC);
    let second = c.put(world(), "second", level::PUBLIC);
    read_all(&c, BTreeSet::from([first, second]));
}

#[test]
fn hidden_hits_and_non_matches_leave_scores_bytes_and_order_unchanged() {
    let mut c = Corpus::new();
    let first = c.put(world(), "basalt basalt primary", level::PUBLIC);
    let second = c.put(world(), "basalt secondary longer document", level::PUBLIC);
    let shared = [first, second];
    let plain = c.bench.read_state();
    let top_two = |corpus: &Corpus| {
        corpus
            .search(&text_query("basalt", 2))
            .bytes(&corpus.multi())
    };
    let before = top_two(&c);
    let low = c.put(
        world(),
        "basalt private below limit filler one two three four five six seven eight nine",
        level::PRIVATE,
    );
    c.put(
        world(),
        "unrelated private document that changes corpus size and average length",
        level::PRIVATE,
    );
    assert_eq!(top_two(&c), before);
    let high = c.put(
        world(),
        "basalt basalt basalt basalt basalt private",
        level::PRIVATE,
    );
    assert_eq!(top_two(&c), before);
    let readers = c.put(world(), "basalt basalt basalt readers", level::PUBLIC);
    c.restrict(&readers);
    let hidden = c.bench.read_state();
    assert!(plain.snapshot.word_index().is_some() && hidden.snapshot.word_index().is_some());

    let public = c.bench.visible_to(c.member, world(), level::PUBLIC);
    let single = c.search(&text_query("basalt", 10)).by(c.member, &public);
    let same = c.search(&text_query("basalt", 10));
    let mut delegated = c.search(&text_query("basalt", 10));
    delegated.cx.for_whom = c.member;
    for call in [&single, &same, &delegated] {
        let narrow = |state| {
            if call.cx.actor == c.member {
                single_reader(state, &public)
            } else {
                c.judged(state)
            }
        };
        let limited = narrow(&hidden);
        let indexed = IndexedView::new(&limited);
        let answer = call.run(&indexed).unwrap();
        assert_eq!(indexed.reads.packed.get(), 1);
        assert!(!indexed.reads.scanned_words.get());
        assert_eq!(answer.output, call.bytes(&narrow(&plain)));
        let hits: Vec<SearchHit> = output(&answer);
        assert_eq!(hits.into_iter().map(|h| h.key).collect::<Vec<_>>(), shared);
        assert_eq!(served(&limited), BTreeSet::from(shared.clone()));
        let overlay = c.judged(&hidden);
        check_hits(call, &Overlay::new(&overlay), &overlay, &shared);
    }

    let full = NarrowedView::new(
        &hidden,
        BodyOf::Core,
        Reader::Everything {
            reader: c.owner.id,
            at: c.bench.now(),
        },
        Vec::new(),
    );
    let indexed = IndexedView::new(&full);
    let owner_hits = same.hits(&indexed);
    assert_eq!(indexed.reads.packed.get(), 1);
    assert!(!indexed.reads.scanned_words.get());
    assert_eq!(served(&full), owner_hits.iter().cloned().collect());
    assert_eq!(owner_hits.len(), 4);
    assert!(!owner_hits.contains(&readers));
    assert_eq!(
        owner_hits.into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from([shared[0].clone(), shared[1].clone(), low, high]),
    );

    delegated.cx.scope.sights = public.sights;
    let raw = IndexedView::new(&hidden.snapshot);
    assert_eq!(delegated.hits(&raw), shared);
    assert_eq!(delegated.bytes(&raw), delegated.bytes(&plain.snapshot));
    assert!(raw.reads.word_index.get());
    assert!(!raw.reads.scanned_words.get());
}

#[test]
fn withheld_rows_are_never_fetched_or_returned_by_the_scan_path() {
    let mut c = Corpus::new();
    let visible = c.put(world(), "obsidian shared", level::PUBLIC);
    let before = c.search(&text_query("obsidian", 2)).bytes(&c.multi());
    let high = c.put(
        world(),
        "obsidian obsidian obsidian obsidian private",
        level::PRIVATE,
    );
    let low = c.put(
        world(),
        "obsidian long private document one two three four five six",
        level::PRIVATE,
    );
    let base = c.multi();
    check_hits(
        &c.search(&text_query("obsidian", 1)),
        &base,
        &base,
        std::slice::from_ref(&visible),
    );
    let denied = [
        c.put(
            world(),
            "obsidian obsidian obsidian obsidian denied",
            level::PUBLIC,
        ),
        c.put(
            world(),
            "obsidian long denied document one two three four five six",
            level::PUBLIC,
        ),
    ];
    for limit in [1, 10] {
        let base = c.multi();
        let checked = Checked::new(&base, &denied);
        let call = c.search(&text_query("obsidian", limit));
        let answer = call.run(&checked).unwrap();
        assert_eq!(answer.output, before);
        let hits: Vec<SearchHit> = output(&answer);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].key, visible);
        let served = served(&base);
        for seen in [
            &*checked.fetched.borrow(),
            &*checked.returned.borrow(),
            &served,
        ] {
            assert!(seen.contains(&visible));
            assert!(!seen.contains(&high) && !seen.contains(&low));
            assert!(denied.iter().all(|key| !seen.contains(key)));
        }
    }
}

fn embedding(
    key: &RowKey,
    place: Place,
    written: Moment,
    level: u8,
    text: &str,
    vector: [f32; 2],
) -> Draft {
    let entry = VectorEntry {
        of: IndexedRow {
            row: key.clone(),
            place,
            written,
            level,
            sources: Vec::new(),
        },
        vector: vector.to_vec(),
        text: text_fingerprint(text),
        space: unnamed_space(),
    };
    core_memory::stored::draft(
        vector_key(&encode_row_key(key)),
        TABLE_VECTOR,
        place,
        &entry,
    )
}

impl Corpus {
    fn vectors<const N: usize>(&mut self, rows: [(Place, &str, u8, [f32; 2]); N]) -> [RowKey; N] {
        // The walk starts at the smallest encoded key. Keep the first row at that key.
        let mut origins: Vec<_> = (0..N).map(|i| format!("vec-{i}").into_bytes()).collect();
        origins.sort_by_cached_key(|origin| {
            encode_row_key(&record_key(core_memory::shapes::record_id(
                &KIND_RECORD,
                origin,
            )))
        });
        let mut batch = Batch::new();
        let mut keys = Vec::new();
        for ((place, text, level, vector), origin) in rows.into_iter().zip(origins) {
            let mut record = record_input(text, Source::Observed);
            record.origin = origin;
            record.level = level;
            let key = self.bench.ask(&PUT_RECORD, self.owner, place, &record);
            batch = batch.put(embedding(
                &key,
                place,
                self.bench.now(),
                level,
                text,
                vector,
            ));
            keys.push(key);
        }
        self.apply(batch);
        keys.try_into().unwrap()
    }
}

fn graph(place: Place, root: &RowKey, neighbours: &[&RowKey], nodes: usize) -> Batch {
    let node = |key: &[u8], neighbours| {
        core_memory::stored::draft(
            node_key(&unnamed_space(), key),
            TABLE_VECTOR_NODE,
            place,
            &NodeEntry { neighbours },
        )
    };
    let root = encode_row_key(root);
    let connected: Vec<_> = neighbours.iter().map(|k| encode_row_key(k)).collect();
    let mut batch = Batch::new();
    for key in &connected {
        batch = batch.put(node(key, vec![root.clone()]));
    }
    batch = batch.put(node(&root, connected));
    for i in neighbours.len() + 1..nodes {
        batch = batch.put(node(format!("z_stub_{i:05}").as_bytes(), Vec::new()));
    }
    batch
}

#[test]
fn graph_and_scan_exclude_private_and_reader_restricted_vectors() {
    let mut c = Corpus::new();
    let [public, private, restricted, unlinked] = c.vectors([
        (world(), "feldspar shared", level::PUBLIC, [0.9, 0.1]),
        (world(), "private vector", level::PRIVATE, [1.0, 0.0]),
        (
            world(),
            "feldspar feldspar restricted",
            level::PUBLIC,
            [1.0, 0.0],
        ),
        (world(), "unlinked control", level::PUBLIC, [1.0, 0.0]),
    ]);
    c.restrict(&restricted);
    let query = vector(None, 5);
    for staged in [false, true] {
        let base = c.multi();
        let overlay = Overlay::new(&base);
        let view: &dyn View = if staged { &overlay } else { &base };
        check_hits(
            &c.search(&text_query("feldspar", 10)),
            view,
            &base,
            std::slice::from_ref(&public),
        );
    }
    // A scan sees the better, unlinked hit. Its disappearance proves the walk ran.
    let base = c.multi();
    check_hits(&c.search(&query), &base, &base, &[unlinked, public.clone()]);
    c.apply(graph(
        world(),
        &public,
        &[&private, &restricted],
        GRAPH_FROM,
    ));
    for staged in [false, true] {
        let base = c.multi();
        let overlay = Overlay::new(&base);
        let view: &dyn View = if staged { &overlay } else { &base };
        check_hits(
            &c.search(&query),
            view,
            &base,
            std::slice::from_ref(&public),
        );
    }
}

#[test]
fn only_the_returned_hit_is_served_and_admitted_to_the_viewer() {
    let mut c = Corpus::new();
    let a = project("a");
    let b = project("b");
    let [hit, unrelated, outside, below, _unlinked] = c.vectors([
        (
            a,
            "granite granite granite primary match",
            level::PUBLIC,
            [0.99, 0.01],
        ),
        (a, "unrelated lavender orchid", level::PUBLIC, [0.0, 1.0]),
        (
            b,
            "granite granite granite granite outside",
            level::PUBLIC,
            [0.95, 0.05],
        ),
        (
            a,
            "granite secondary lower score filler words one two three four",
            level::PUBLIC,
            [0.70, 0.30],
        ),
        (a, "unlinked graph control", level::PUBLIC, [1.0, 0.0]),
    ]);

    let check = |c: &Corpus, query| {
        let call = c.search(&query);
        for staged in [false, true] {
            let base = c.multi();
            let overlay = Overlay::new(&base);
            let view: &dyn View = if staged { &overlay } else { &base };
            check_hits(&call, view, &base, std::slice::from_ref(&hit));
            let snap = c.bench.view();
            let scope = &call.cx.scope;
            let viewers = [c.bench.visible_to(c.member, a, level::PUBLIC)];
            let clamp = Clamp::with_profile(
                scope,
                Some(scope),
                &viewers,
                DisclosureProfile::MeetAllReaders,
            );
            let row = snap.get(&hit).unwrap();
            let level = viewer_row_level(&snap, &hit, &row);
            assert!(
                clamp
                    .admits_row(
                        DisclosureSurface::ViewerRead,
                        effective_tier(Tier::B, level),
                        &row.place,
                        row.stamp.when,
                        level,
                    )
                    .admitted
            );
            assert!(core_memory::readers_field_admits(&snap, &viewers[0], &row));
        }
    };
    check(
        &c,
        SearchQuery {
            inside: vec![a],
            ..text_query("granite", 1)
        },
    );
    check(
        &c,
        SearchQuery {
            inside: vec![a],
            vector: Some(vec![0.99, 0.01]),
            ..vector(None, 1)
        },
    );
    c.apply(graph(
        world(),
        &hit,
        &[&outside, &below, &unrelated],
        GRAPH_FROM,
    ));
    check(&c, vector(None, 1));

    let base = c.multi();
    let overlay = Overlay::new(&base);
    for view in [&base as &dyn View, &overlay] {
        for key in [
            hit.clone(),
            RowKey::by_id(TABLE_ENTITY, id("entity")),
            core_memory::lineage_key(&hit),
            core_memory::holders::holders_key(&hit),
            RowKey::new(core_memory::shapes::TABLE_DOCUMENT, b"doc".to_vec()),
        ] {
            assert_eq!(view.probe_search_index_get(&key), None);
            assert!(
                view.probe_search_index_scan_in_time(&key.table, b"", &mut |_| {
                    panic!("index probe returned content from {}", key.table)
                })
            );
        }
    }
    assert!(served(&base).is_empty());
}

#[test]
fn overlays_apply_restores_tombstones_and_reader_changes_before_search() {
    let mut c = Corpus::new();
    let [archive, marked, widened, deleted, narrowed, control] = [
        "archived", "marked", "widened", "deleted", "narrowed", "visible",
    ]
    .map(|tag| c.put(world(), &format!("topaz {tag}"), level::PUBLIC));
    let archive_key = core_memory::archive_key_of(&archive);
    let mark_key = core_memory::mark_key_of(&marked);
    let at = c.bench.now();
    let only_owner = Some(Readers::named([c.owner.id]));
    c.apply(
        Batch::new()
            .put(Draft::of(
                archive_key.clone(),
                core_memory::shapes::KIND_ARCHIVE_MARK,
                world(),
                &core_memory::marks::ArchiveMark { at },
            ))
            .put(Draft::of(
                mark_key.clone(),
                core_memory::shapes::KIND_DELETE_MARK,
                world(),
                &core_memory::Mark::Deleted {
                    at,
                    by_retention: false,
                    parts: Vec::new(),
                    kind: Some(KIND_RECORD),
                },
            ))
            .put(c.rewrite(&widened, only_owner.clone())),
    );
    let call = c.search(&text_query("topaz", 20));
    let keys = |view: &dyn View| call.hits(view).into_iter().collect::<BTreeSet<_>>();
    assert_eq!(
        keys(&c.multi()),
        BTreeSet::from([deleted.clone(), narrowed.clone(), control.clone()])
    );
    let base = c.multi();
    let mut overlay = Overlay::new(&base);
    overlay.take_in(
        Batch::new()
            .delete(archive_key)
            .delete(mark_key)
            .put(c.rewrite(&widened, None))
            .delete(deleted.clone())
            .put(c.rewrite(&narrowed, only_owner)),
    );
    let expected = BTreeSet::from([archive, marked, widened, control]);
    assert_eq!(keys(&overlay), expected);
    assert!(served(&base).is_subset(&expected));
}

#[test]
fn an_outer_put_replaces_an_inner_delete_on_a_snapshot() {
    let mut c = Corpus::new();
    let key = c.put(world(), "jasper", level::PUBLIC);
    let snap = c.bench.view();
    let mut inner = Overlay::new(&snap);
    inner.take_in(Batch::new().delete(key.clone()));
    let call = c.search(&text_query("jasper", 10));
    assert_eq!(inner.row_admitted_for_all_holders(&key), Some(false));
    assert!(call.hits(&inner).is_empty());
    let mut outer = Overlay::new(&inner);
    outer.take_in(Batch::new().put(c.rewrite(&key, None)));
    let top = Overlay::new(&outer);
    for view in [&outer, &top] {
        assert_eq!(view.row_admitted_for_all_holders(&key), None);
        assert!(core_memory::read_row(view, &call.cx.scope, &key).is_some());
        assert_eq!(call.hits(view), std::slice::from_ref(&key));
    }
}

#[test]
fn unlimited_search_returns_every_visible_hit_beyond_the_graph_beam() {
    let mut c = Corpus::new();
    let mut vectors = Batch::new();
    let mut visible = Vec::new();
    for i in 0..130 {
        let text = format!("amber probe item {i:03}");
        let key = c.put(world(), &text, level::PUBLIC);
        vectors = vectors.put(embedding(
            &key,
            world(),
            c.bench.now(),
            level::PUBLIC,
            &text,
            [1.0, 0.0],
        ));
        visible.push(key);
    }
    for (text, level) in [
        ("amber private", level::PRIVATE),
        ("amber sealed", level::SEALED),
    ] {
        let key = c.put(world(), text, level);
        vectors = vectors.put(embedding(
            &key,
            world(),
            c.bench.now(),
            level,
            text,
            [1.0, 0.0],
        ));
    }
    c.apply(vectors.and(graph(world(), &visible[0], &[&visible[1]], 2)));
    let expected = BTreeSet::from_iter(visible);
    let state = c.bench.read_state();
    let scope = c.bench.visible_to(c.member, world(), level::PUBLIC);
    for query in [
        text_query("amber", 0),
        vector(None, 0),
        vector(Some("amber"), 0),
        SearchQuery {
            tables: Vec::new(),
            ..vector(Some("amber"), 0)
        },
    ] {
        let call = c.search(&query).by(c.member, &scope);
        for staged in [false, true] {
            let base = single_reader(&state, &scope);
            let overlay = Overlay::new(&base);
            let view = IndexedView::new(if staged { &overlay } else { &base });
            let keys = call.hits(&view);
            assert_eq!(keys.len(), 130);
            assert_eq!(keys.into_iter().collect::<BTreeSet<_>>(), expected);
            assert!(!view.reads.graph.get());
            assert_eq!(served(&base), expected);
        }
    }
}

#[test]
fn empty_table_selection_searches_kept_turns_only_for_room_members() {
    use core_memory::index::{IndexDoc, entries_for};
    use core_rows::conversation::{
        ConversationBody, ConversationId, SessionId, TABLE_CONVERSATION, TABLE_TURN, TurnBody,
        TurnId, Within, conversation_key, turn_key,
    };
    use core_rows::store::Indexed;
    use core_scope::log::History;

    let mut c = Corpus::new();
    let outsider = c.bench.person("carol", PersonKind::Human);
    let place = project("studio");
    let room = c.bench.room(c.owner, place);
    c.bench
        .join_room(c.owner, place, room, c.member, History::Full);
    let ordinary = "cobalt lantern ordinary record";
    let record = c.put(place, ordinary, level::PUBLIC);
    let at = c.bench.now();
    let conversation = ConversationId::of(&[b"kept-probe-conv"]);
    let conv = conversation_key(conversation);
    let turn = turn_key(conversation, TurnId::of(&[b"kept-probe-turn"]));
    let body = ConversationBody {
        person: c.owner.id,
        at,
        level: level::PUBLIC,
        within: Some(Within::Room(room)),
        kept: Vec::new(),
    };
    let text = "cobalt lantern room conversation";
    let message = TurnBody {
        conversation,
        session: SessionId::of(&[b"session"]),
        author: c.owner.id,
        at,
        follows: None,
        thread: None,
        text: text.into(),
        level: level::PUBLIC,
        kept: Vec::new(),
    };
    let doc = IndexDoc {
        text: Some(text.into()),
        ..IndexDoc::new(turn.clone(), place, at, level::PUBLIC)
    };
    let index = entries_for(
        &c.bench.view(),
        &doc,
        &Indexed {
            words: true,
            vector: false,
            graph: false,
        },
    );
    c.apply(
        index
            .put(Draft::in_form(conv.clone(), TABLE_CONVERSATION, place, &body).unwrap())
            .put(Draft::in_form(turn.clone(), TABLE_TURN, place, &message).unwrap())
            .put(embedding(&turn, place, at, level::PUBLIC, text, [1.0, 0.0]))
            .put(embedding(
                &record,
                place,
                at,
                level::PUBLIC,
                ordinary,
                [1.0, 0.0],
            ))
            .and(graph(place, &turn, &[&record], 2)),
    );

    let member = ScopeValue {
        reader: c.member.id,
        at,
        sights: c.bench.stored_room(room).sights_of(&c.member.id),
    };
    assert!(!member.sights.is_empty());
    let other = c.bench.visible_to(outsider, place, level::RESTRICTED);
    let state = c.bench.read_state();
    for term in [None, Some("cobalt")] {
        for (who, scope, explicit) in [
            (c.member, &member, false),
            (outsider, &other, false),
            (c.member, &member, true),
        ] {
            let mut query = vector(term, 10);
            if !explicit {
                query.tables.clear();
            }
            let call = c.request(&SEARCH, place, &query).by(who, scope);
            let base = single_reader(&state, scope);
            let view = IndexedView::new(&base);
            let mut expected = BTreeSet::from([record.clone()]);
            if who == c.member && !explicit {
                expected.insert(turn.clone());
            }
            let keys = call.hits(&view);
            assert_eq!(keys.len(), expected.len());
            assert_eq!(keys.into_iter().collect::<BTreeSet<_>>(), expected);
            assert_eq!(view.reads.graph.get(), explicit);
            if who == outsider {
                let found = served(&base);
                assert!(found.contains(&record));
                assert!(!found.contains(&turn) && !found.contains(&conv));
                assert!(
                    !found
                        .iter()
                        .any(|k| k.key.ends_with(&encode_row_key(&turn)))
                );
            }
        }
    }
}
