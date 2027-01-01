use super::fixture::{Vault, everyone, human, id, record_kind, register, whole};
use core_base::register::Name;
use core_memory::index::{TABLE_DOCUMENT, TABLE_POSTING, TABLE_ROW, TABLE_TEXT, TextEntry};
use core_memory::indexing::{RECORD_INDEXED_FIELDS, record_words};
use core_memory::narrowed::{NarrowedMemory, ScopeSeal, ScopedMemory};
use core_memory::shapes::TABLE_RECORD;
use core_memory::*;
use core_rows::memory::MemoryCalls;
use core_rows::scope::{Axis, Place, level};
use core_rows::store::{Row, RowKey, View};
use core_rows::words::WordIndex;
use core_store::Snapshot;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

fn record(text: &str, fields: &[(&str, &str)]) -> NewRecord {
    NewRecord {
        place: whole(),
        text: text.into(),
        fields: fields.iter().map(|&(k, v)| (k.into(), v.into())).collect(),
        source: Source::UserStated,
        level: 0,
        written_from: vec![],
        origin: vec![],
        occurred: None,
    }
}

fn put(v: &mut Vault, at: u64, mut new: NewRecord) -> RowKey {
    new.origin = format!("act-{at}").into_bytes();
    v.put(&human(at), new)
}

fn search(v: &Vault, query: &str, expected: Option<&RowKey>) {
    let found = v.word_rows(&everyone(), query, Some(TABLE_RECORD), 20);
    assert!(found.iter().eq(expected), "{query}");
}

#[test]
fn searchable_fields_survive_redaction_but_never_enter_vector_text() {
    let allowed = [
        ("title", "Fence-first"),
        ("label", "RulingLabel"),
        ("name", "AtlasSpec"),
        ("doc_id", "H2"),
        ("qualified_id", "ADR-0042"),
        ("doc_kind", "ruling"),
        ("project", "Atlas"),
        ("world", "HomeWorld"),
        ("status", "active"),
    ];
    let excluded = [
        ("metadata", "zxcvblob"),
        ("turn", "deadbeef"),
        ("compressed", "base64payloadxyz"),
    ];
    assert_eq!(RECORD_INDEXED_FIELDS, &allowed.map(|(name, _)| name));
    let mut v = Vault::new();
    let fields = [allowed.as_slice(), excluded.as_slice()].concat();
    let key = put(&mut v, 10, record("plain summary body", &fields));
    let body: RecordBody = v.view().get(&key).unwrap().body().unwrap();
    assert_eq!(
        record_words(&body),
        "plain summary body Fence-first RulingLabel AtlasSpec H2 ADR-0042 ruling Atlas HomeWorld active"
    );
    let vectors = v.view().scan(&TABLE_TEXT, &[]);
    assert_eq!(vectors.len(), 1);
    assert_eq!(
        vectors[0].1.body::<TextEntry>().unwrap().text,
        "plain summary body"
    );

    let check_fields = |v: &Vault| {
        for (_, term) in allowed {
            search(v, term, Some(&key));
        }
        for (_, term) in excluded {
            search(v, term, None);
        }
    };
    check_fields(&v);
    search(&v, "summary", Some(&key));

    let empty = record("", &[("doc_id", "S1"), ("metadata", "ignoredblob")]);
    let second = put(&mut v, 15, empty);
    search(&v, "S1", Some(&second));
    search(&v, "ignoredblob", None);

    let edit = redact(
        &v.view(),
        &record_kind(),
        &human(20),
        &key,
        "scrubbed note".into(),
    )
    .unwrap();
    v.apply(&human(20), edit);
    check_fields(&v);
    search(&v, "summary", None);
    search(&v, "scrubbed", Some(&key));
}

#[test]
fn put_record_and_index_arrived_produce_identical_postings() {
    let mut v = Vault::new();
    let original = record(
        "body alpha text",
        &[
            ("doc_id", "H2"),
            ("title", "Fence-first"),
            ("project", "Atlas"),
            ("qualified_id", "ADR-0042"),
            ("metadata", "zxcvblob"),
            ("turn", "deadbeef"),
        ],
    );
    let key = put(&mut v, 10, original);
    let before = v.view();
    assert!(!before.scan(&TABLE_POSTING, &[]).is_empty());
    v.apply(&human(20), archive(&v.view(), &human(20), &key).unwrap());
    assert!(v.view().scan(&TABLE_POSTING, &[]).is_empty());
    v.apply(&human(30), restore(&v.view(), &key).unwrap());
    let kinds = register(vec![record_kind()]);
    v.apply(&human(40), index_arrived(&v.view(), &key, &kinds));

    let after = v.view();
    for table in [TABLE_POSTING, TABLE_DOCUMENT, TABLE_ROW, TABLE_TEXT] {
        let rows = |snap: &Snapshot| {
            snap.scan(&table, &[])
                .into_iter()
                .map(|(k, r)| (k, r.kind, r.place, r.body))
                .collect::<Vec<_>>()
        };
        assert_eq!(rows(&before), rows(&after), "{table:?}");
    }
}

fn counts<const N: usize>(documents: u64, query: &[String; N], df: [u64; N]) -> WordCorpusStats {
    WordCorpusStats {
        documents,
        term_df: query.iter().map(|s| s.to_lowercase()).zip(df).collect(),
    }
}

#[test]
fn hidden_sealed_archived_and_derived_rows_never_change_the_readers_corpus() {
    let mut v = Vault::new();
    let hidden_world = Place::whole_world(id("hidden-world"));
    let h2 = &[("doc_id", "H2")];
    let visible = record("fence notes", &[("doc_id", "H2"), ("project", "Atlas")]);
    let source = put(&mut v, 10, visible);
    put(&mut v, 11, record("atlas summary", &[("doc_id", "S1")]));

    let reader = everyone();
    let scoped = ScopedMemory::for_reader(ReaderScope::sealed(reader.clone()));
    let query = [
        "Atlas",
        "fence",
        "H2",
        "s1",
        "secretword",
        "sealedword",
        "archivedword",
        "derivedhidden",
        "derivedsealed",
    ]
    .map(String::from);
    let check = |v: &Vault| {
        let view = v.view();
        let expected = counts(2, &query, [2, 1, 1, 1, 0, 0, 0, 0, 0]);
        assert_eq!(
            word_corpus_stats(&view, &reader, &[TABLE_RECORD], &[], &query),
            expected
        );
        assert_eq!(
            scoped
                .word_corpus_stats(&view, &[TABLE_RECORD], &[], &query)
                .unwrap(),
            expected
        );
    };
    check(&v);

    let mut hidden = record("atlas fence secretword", h2);
    hidden.place = hidden_world;
    let other = put(&mut v, 20, hidden);
    check(&v);
    let mut sealed = record("atlas sealedword", h2);
    sealed.level = level::SEALED;
    put(&mut v, 21, sealed);
    check(&v);
    let archived = put(&mut v, 22, record("atlas archivedword", h2));
    v.apply(
        &human(23),
        archive(&v.view(), &human(23), &archived).unwrap(),
    );
    check(&v);
    let mut derived = record("atlas derivedhidden", h2);
    derived.written_from = vec![other.clone()];
    put(&mut v, 24, derived);
    check(&v);

    let mut extra = record("hidden origin", &[]);
    extra.place = hidden_world;
    let second = put(&mut v, 25, extra);
    let mut mixed = record("atlas derivedsealed", &[]);
    mixed.written_from = vec![source, second.clone()];
    let child = put(&mut v, 26, mixed);
    check(&v);
    let batch = redact(
        &v.view(),
        &record_kind(),
        &human(27),
        &second,
        "redacted".into(),
    )
    .unwrap();
    v.apply(&human(27), batch);
    assert_eq!(presence(&v.view(), &child), Some(PresenceState::Sealed));
    check(&v);
    v.apply(
        &human(28),
        delete(&v.view(), &human(28), &other, DeleteCause::Asked).unwrap(),
    );
    check(&v);
}

struct SpyView<'a> {
    packed: Option<&'a dyn WordIndex>,
    inner: &'a Snapshot,
    cache: RefCell<BTreeMap<Vec<u8>, Vec<u8>>>,
    kept_hits: Cell<usize>,
    keep_writes: Cell<usize>,
    weigh_begins: Cell<usize>,
    weigh_depth: Cell<usize>,
}

impl<'a> SpyView<'a> {
    fn packed(inner: &'a Snapshot) -> Self {
        Self {
            packed: Some(inner.word_index().unwrap()),
            ..Self::new(inner)
        }
    }
    fn new(inner: &'a Snapshot) -> Self {
        Self {
            inner,
            packed: None,
            cache: RefCell::new(BTreeMap::new()),
            kept_hits: Cell::new(0),
            keep_writes: Cell::new(0),
            weigh_begins: Cell::new(0),
            weigh_depth: Cell::new(0),
        }
    }
}

impl View for SpyView<'_> {
    fn kind_of(&self, kind: &Name) -> Option<core_rows::store::ReaderRule> {
        self.inner.kind_of(kind)
    }
    fn word_index(&self) -> Option<&dyn WordIndex> {
        self.packed
    }
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.inner.get(key)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        // Packed reads may consult witnesses, but never scan documents or postings.
        if self.packed.is_some() {
            assert!(*table != TABLE_DOCUMENT && *table != TABLE_POSTING);
        }
        self.inner.scan(table, prefix)
    }
    fn seq(&self) -> u64 {
        self.inner.seq()
    }
    fn weighs(&self, begins: bool) -> bool {
        let was = self.weigh_depth.get() > 0;
        if begins {
            self.weigh_begins.set(self.weigh_begins.get() + 1);
            self.weigh_depth.set(self.weigh_depth.get() + 1);
        } else {
            self.weigh_depth.set(
                self.weigh_depth
                    .get()
                    .checked_sub(1)
                    .expect("balanced weighs(false)"),
            );
        }
        was
    }
    fn kept(&self, what: &[u8]) -> Option<Vec<u8>> {
        let hit = self.cache.borrow().get(what).cloned();
        if hit.is_some() {
            self.kept_hits.set(self.kept_hits.get() + 1);
        }
        hit
    }
    fn keep(&self, what: &[u8], sum: &[u8]) {
        self.keep_writes.set(self.keep_writes.get() + 1);
        self.cache.borrow_mut().insert(what.to_vec(), sum.to_vec());
    }
}

#[test]
fn narrowing_ignores_the_full_corpus_cache_and_cannot_poison_it() {
    let project = |name| Place {
        project: Axis::One(id(name)),
        ..whole()
    };
    let (a, b) = (project("proj-a"), project("proj-b"));
    let mut v = Vault::new();
    for (at, place, text, field) in [
        (10, a, "atlas alpha note", ("doc_id", "H2")),
        (11, a, "alpha second", ("title", "Fence-first")),
        (12, b, "beta note", ("project", "Atlas")),
    ] {
        let mut new = record(text, &[field]);
        new.place = place;
        put(&mut v, at, new);
    }
    let snapshot = v.view();
    let spy = SpyView::new(&snapshot);
    let query = ["atlas", "alpha", "beta", "H2", "fence"].map(String::from);
    let full = counts(3, &query, [2, 2, 1, 1, 1]);
    let first = counts(2, &query, [1, 2, 0, 1, 1]);
    let second = counts(1, &query, [1, 0, 1, 0, 0]);
    let narrow = |inside: &[Place]| {
        let got = NarrowedMemory
            .word_corpus_stats(&spy, &[TABLE_RECORD], inside, &query)
            .unwrap();
        assert_eq!(spy.weigh_depth.get(), 0);
        got
    };
    assert_eq!(narrow(&[a]), first);
    assert_eq!(spy.keep_writes.get(), 0);
    assert!(spy.cache.borrow().is_empty());
    assert!(spy.weigh_begins.get() > 0);
    assert_eq!(narrow(&[]), full);
    assert_eq!(spy.keep_writes.get(), 1);
    assert_eq!(narrow(&[b]), second);
    assert_eq!(spy.keep_writes.get(), 1);
    assert_eq!(spy.kept_hits.get(), 0);
    assert_eq!(narrow(&[]), full);
    assert!(spy.kept_hits.get() >= 1);

    let scoped = ScopedMemory::for_reader(ReaderScope::sealed(everyone()));
    for (inside, expected) in [(&[a][..], first), (&[b], second), (&[], full)] {
        assert_eq!(
            scoped
                .word_corpus_stats(&spy, &[TABLE_RECORD], inside, &query)
                .unwrap(),
            expected
        );
    }
    let many: Vec<_> = (0..300).map(|i| format!("term{i}")).collect();
    let capped = scoped
        .word_corpus_stats(&spy, &[TABLE_RECORD], &[], &many)
        .unwrap();
    assert_eq!((capped.documents, capped.term_df.len()), (3, 256));
    assert_eq!(spy.weigh_depth.get(), 0);
}

struct DeadlineView<'a> {
    inner: &'a Snapshot,
    scan: usize,
    rows_before_cut: Option<usize>,
    posting_scans: Cell<usize>,
    cut: Cell<bool>,
}

impl View for DeadlineView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.inner.get(key)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.inner.scan(table, prefix)
    }
    fn seq(&self) -> u64 {
        self.inner.seq()
    }
    fn past_deadline(&self) -> bool {
        if self.rows_before_cut.is_none() && self.posting_scans.get() >= self.scan {
            self.cut.set(true);
        }
        self.cut.get()
    }
    fn scan_in_time(&self, table: &Name, prefix: &[u8], each: &mut dyn FnMut(Row)) -> bool {
        let rows = self.inner.scan(table, prefix);
        if *table == TABLE_POSTING {
            let n = self.posting_scans.get() + 1;
            self.posting_scans.set(n);
            if n == self.scan
                && let Some(limit) = self.rows_before_cut
            {
                for (_, row) in rows.into_iter().take(limit) {
                    each(row);
                }
                self.cut.set(true);
                return false;
            }
        }
        for (_, row) in rows {
            each(row);
        }
        true
    }
}

#[test]
fn interrupted_word_statistics_include_only_complete_terms() {
    let no_fields: &[(&str, &str)] = &[];
    let during: &[Option<usize>] = &[Some(0), Some(1)];
    let title: &[(&str, &str)] = &[("title", "Fence-first")];
    let between: &[Option<usize>] = &[None];
    let cases = [
        (
            ["alpha beta gamma", "alpha beta gamma", "beta gamma"],
            no_fields,
            ["alpha", "beta", "gamma"],
            [2, 3, 3],
            2,
            during,
        ),
        (
            ["alpha fence only", "fence alone", "first zeta"],
            no_fields,
            ["alpha", "fence-first", "zeta"],
            [1, 0, 1],
            2,
            between,
        ),
        (
            ["alpha note", "middle note", "zeta note"],
            title,
            ["alpha", "fence-first", "zeta"],
            [1, 3, 1],
            3,
            during,
        ),
    ];
    for (texts, fields, query, df, scan, cuts) in cases {
        let mut vault = Vault::new();
        for (i, text) in texts.into_iter().enumerate() {
            put(&mut vault, i as u64 + 10, record(text, fields));
        }
        let snapshot = vault.view();
        let reader = everyone();
        let words = query.map(String::from);
        let stats =
            |view: &dyn View| word_corpus_stats(view, &reader, &[TABLE_RECORD], &[], &words);
        assert_eq!(stats(&snapshot), counts(3, &words, df));
        for &cut in cuts {
            let interrupted = || DeadlineView {
                inner: &snapshot,
                scan,
                rows_before_cut: cut,
                posting_scans: Cell::new(0),
                cut: Cell::new(false),
            };
            let scoped = interrupted();
            let narrowed = interrupted();
            let got = stats(&scoped);
            assert_eq!(got.documents, 3);
            assert_eq!(got.term_df.len(), 1);
            assert_eq!(got.term_df.get("alpha"), Some(&df[0]));
            assert_eq!(
                NarrowedMemory
                    .word_corpus_stats(&narrowed, &[TABLE_RECORD], &[], &words)
                    .unwrap(),
                got
            );
            for view in [scoped, narrowed] {
                assert!(view.cut.get());
                assert_eq!(view.posting_scans.get(), scan);
            }
        }
    }
}

#[test]
fn corpus_stats_by_facet_match_the_scan_and_ignore_hidden_and_removed_rows() {
    use super::fixture::{reader, sight};
    use super::vectors::{NOTE, all, doc, room};
    use core_memory::index::corpus_stats;
    use core_rows::memory::{Holders, KIND_HOLDERS};
    use core_rows::readers::Readers;
    use core_rows::scope::Moment;
    use core_rows::store::{Batch, Draft, KindDecl, Shape};

    const LETTER: Name = Name::new("test.letter");
    let (a, b) = (room("a"), room("b"));
    let indexed = |v: &mut Vault, table, label, place, at, text| {
        let mut d = doc(label, place, text);
        d.row.table = table;
        d.written = Moment(at);
        v.store_index(&d);
        d.row
    };
    let mut v = Vault::new();
    for (table, label, place, at, text) in [
        (NOTE, "one", a, 30, "river mill"),
        (NOTE, "two", b, 10, "river upstream"),
        (LETTER, "three", a, 40, "river"),
        (LETTER, "four", b, 50, "mill"),
    ] {
        indexed(&mut v, table, label, place, at, text);
    }
    let expected = [
        "river",
        "!!!",
        "river mill",
        "mill mill",
        "upstream",
        "secret",
    ]
    .map(String::from);
    let mut terms = expected.to_vec();
    terms.extend([" River ", "  "].map(String::from));
    let full = all();
    let recent = reader(vec![core_scope::Sight {
        floor: 1,
        ..sight(whole(), Some(20), None)
    }]);
    let public = v.view();
    let before = corpus_stats(&SpyView::packed(&public), &full, &[], &[], &terms);
    assert_eq!(before, counts(4, &expected, [3, 0, 1, 2, 1, 0]));

    let secret = "secret river mill";
    let restricted = indexed(&mut v, NOTE, "restricted", a, 30, secret);
    let held = indexed(&mut v, NOTE, "held", a, 30, secret);
    let guarded =
        Draft::new(restricted, NOTE, a, vec![]).with_readers(Some(Readers::named([id("alice")])));
    let holders = Draft::of(
        holders_key(&held),
        KIND_HOLDERS,
        a,
        &Holders::of_writer(id("bob")),
    );
    v.apply(&human(1), Batch::new().put(guarded).put(holders));
    let mut kind = KindDecl::new(NOTE, TABLE_RECORD, Shape::Record);
    kind.indexed.words = true;
    let cx = human(1);
    for origin in ["archive", "delete"] {
        let mut new = record(secret, &[]);
        new.origin = origin.as_bytes().to_vec();
        new.place = a;
        let (rid, writes) = put_record(&v.view(), &kind, &cx, new).unwrap();
        v.apply(&cx, writes);
        let key = record_key(rid);
        let removed = if origin == "archive" {
            archive(&v.view(), &cx, &key)
        } else {
            delete(&v.view(), &cx, &key, DeleteCause::Asked)
        };
        v.apply(&cx, removed.unwrap());
    }
    let snap = v.view();
    for scope in [&full, &recent] {
        for tables in [vec![], vec![NOTE], vec![LETTER]] {
            for inside in [vec![], vec![a], vec![b]] {
                let read = |v: &SpyView<'_>| corpus_stats(v, scope, &tables, &inside, &terms);
                let packed = read(&SpyView::packed(&snap));
                assert_eq!(packed, read(&SpyView::new(&snap)));
                assert_eq!(packed, read(&SpyView::new(&public)));
                assert_eq!(packed.term_df["secret"], 0);
            }
        }
    }
    assert_eq!(
        corpus_stats(&SpyView::packed(&snap), &full, &[], &[], &terms),
        before
    );
}

#[test]
fn a_missing_word_document_never_zeroes_the_remaining_postings() {
    use super::vectors::{all, doc, room};
    use core_memory::index::{IndexedRow, document_key, encode_row_key};
    use core_rows::memory::Query;
    use core_rows::store::Batch;

    let mut v = Vault::new();
    let first = doc("a", room("a"), "river stones");
    let second = doc("b", room("a"), "river reeds");
    v.store_index(&first);
    v.store_index(&second);
    let lost = document_key(&IndexedRow::of(&first), &encode_row_key(&first.row));
    v.apply(&human(1), Batch::new().delete(lost));
    let query = Query {
        words: Some("river".into()),
        limit: 10,
        ..Default::default()
    };
    let hits = index::search(&v.view(), &all(), &query);
    assert_eq!(hits.len(), 2);
    for row in [first.row, second.row] {
        assert!(
            hits.iter()
                .any(|h| h.row == row && h.score.is_finite() && h.score > 0.)
        );
    }
}

#[test]
fn words_inside_unspaced_japanese_text_rank_the_matching_row_first() {
    use core_memory::index::tokenise;
    assert_eq!(
        tokenise("The River, rose-2 times"),
        ["the", "river", "rose", "2", "times"]
    );
    let river = "今日は川へ行きました";
    assert!(tokenise(river).len() > 3);
    let mut v = Vault::new();
    let first = put(&mut v, 100, record(river, &[]));
    let second = put(&mut v, 101, record("明日は山に登ります", &[]));
    let found = |words| v.word_rows(&everyone(), words, None, 10);
    assert_eq!(found("行きました").first(), Some(&first));
    assert_eq!(found("登ります").first(), Some(&second));
    assert!(found("海").is_empty());
}
