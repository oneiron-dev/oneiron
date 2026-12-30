//! Allowlisted `RecordBody.fields` indexing (`RECORD_INDEXED_FIELDS`, `record_words`) and
//! visibility-narrowed word corpus statistics (`word_corpus_stats` / `MemoryCalls::word_corpus_stats`).

use super::body_moves::{Vault, everyone, human, id, record_kind, whole};
use super::erased_with::register;
use core_base::register::Name;
use core_memory::index::{TABLE_DOCUMENT, TABLE_POSTING, TABLE_ROW, TABLE_TEXT, TextEntry};
use core_memory::indexing::{RECORD_INDEXED_FIELDS, record_words};
use core_memory::narrowed::{NarrowedMemory, ScopeSeal, ScopedMemory};
use core_memory::shapes::TABLE_RECORD;
use core_memory::*;
use core_rows::memory::{MemoryCalls, Query};
use core_rows::scope::{Axis, Moment, Place, Window, level};
use core_rows::store::{Row, RowKey, View};
use core_scope::{ScopeValue, Sight};
use core_store::Snapshot;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

fn put_rec(
    v: &mut Vault,
    at: u64,
    place: Place,
    text: &str,
    fields: &[(&str, &str)],
    level_val: u8,
    written_from: Vec<RowKey>,
    origin: &str,
) -> RowKey {
    let fields: BTreeMap<String, String> = fields
        .iter()
        .map(|(k, val)| ((*k).to_string(), (*val).to_string()))
        .collect();
    let new = NewRecord {
        place,
        text: text.into(),
        fields,
        source: Source::UserStated,
        level: level_val,
        written_from,
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    };
    let (rid, batch) =
        put_record(&v.view(), &record_kind(), &human(at), new).expect("the record is put");
    v.apply(&human(at), batch);
    record_key(rid)
}

fn found_records(v: &Vault, scope: &ScopeValue, words: &str) -> Vec<RowKey> {
    plain_search(
        &v.view(),
        scope,
        &Query {
            words: Some(words.into()),
            tables: vec![TABLE_RECORD],
            limit: 20,
            ..Query::default()
        },
    )
    .into_iter()
    .map(|f| f.hit.row)
    .collect()
}

fn terms(words: &[&str]) -> Vec<String> {
    words.iter().map(|s| (*s).to_string()).collect()
}

fn index_rows_snapshot(view: &dyn View, table: &Name) -> Vec<(Vec<u8>, Name, Place, Vec<u8>)> {
    view.scan(table, &[])
        .into_iter()
        .map(|(k, r)| (k, r.kind, r.place, r.body))
        .collect()
}

/// A `View` over `Snapshot` that records `View::kept` / `View::keep` cache traffic and
/// `View::weighs` audit calls so tests verify both cache non-poisoning and audit parity.
struct SpyView<'a> {
    inner: &'a Snapshot,
    cache: RefCell<BTreeMap<Vec<u8>, Vec<u8>>>,
    kept_hits: Cell<usize>,
    keep_writes: Cell<usize>,
    weigh_begins: Cell<usize>,
    weigh_depth: Cell<usize>,
}

impl<'a> SpyView<'a> {
    fn new(inner: &'a Snapshot) -> Self {
        Self {
            inner,
            cache: RefCell::new(BTreeMap::new()),
            kept_hits: Cell::new(0),
            keep_writes: Cell::new(0),
            weigh_begins: Cell::new(0),
            weigh_depth: Cell::new(0),
        }
    }
}

impl View for SpyView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.inner.get(key)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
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
fn record_allowlisted_fields_are_searchable_while_non_allowlisted_fields_are_not() {
    assert_eq!(
        RECORD_INDEXED_FIELDS,
        &[
            "title",
            "label",
            "name",
            "doc_id",
            "qualified_id",
            "doc_kind",
            "project",
            "world",
            "status",
        ]
    );

    let mut v = Vault::new();
    let rec = put_rec(
        &mut v,
        10,
        whole(),
        "plain summary body",
        &[
            ("title", "Fence-first"),
            ("label", "RulingLabel"),
            ("name", "AtlasSpec"),
            ("doc_id", "H2"),
            ("qualified_id", "ADR-0042"),
            ("doc_kind", "ruling"),
            ("project", "Atlas"),
            ("world", "HomeWorld"),
            ("status", "active"),
            ("metadata", "zxcvblob"),
            ("turn", "deadbeef"),
            ("compressed", "base64payloadxyz"),
        ],
        0,
        vec![],
        "act-10/rec-1",
    );

    let row = v.view().get(&rec).expect("stored record");
    let body: RecordBody = row.body().expect("record body");
    assert_eq!(
        record_words(&body),
        "plain summary body Fence-first RulingLabel AtlasSpec H2 ADR-0042 ruling Atlas HomeWorld active"
    );

    // Vector text entry stays strictly `body.text` (matching Gate `matches_live_content`).
    let text_rows = v.view().scan(&TABLE_TEXT, &[]);
    assert_eq!(text_rows.len(), 1);
    let text_entry: TextEntry = text_rows[0].1.body().expect("text entry");
    assert_eq!(text_entry.text, "plain summary body");

    let reader = everyone();
    for query in [
        "H2",
        "Fence-first",
        "Atlas",
        "ADR-0042",
        "RulingLabel",
        "AtlasSpec",
        "ruling",
        "HomeWorld",
        "active",
        "summary",
    ] {
        assert_eq!(
            found_records(&v, &reader, query),
            vec![rec.clone()],
            "record must be found by allowlisted field / text `{query}`"
        );
    }

    for secret in ["zxcvblob", "deadbeef", "base64payloadxyz"] {
        assert!(
            found_records(&v, &reader, secret).is_empty(),
            "non-allowlisted field `{secret}` must not be indexed"
        );
    }

    // A record with empty body.text is still searchable by its allowlisted identity fields.
    let empty_text_rec = put_rec(
        &mut v,
        15,
        whole(),
        "",
        &[("doc_id", "S1"), ("metadata", "ignoredblob")],
        0,
        vec![],
        "act-15/rec-empty",
    );
    assert_eq!(found_records(&v, &reader, "S1"), vec![empty_text_rec]);
    assert!(found_records(&v, &reader, "ignoredblob").is_empty());

    // Redacting body.text removes old body terms while keeping allowlisted fields searchable.
    let redacted = redact(
        &v.view(),
        &record_kind(),
        &human(20),
        &rec,
        "scrubbed note".into(),
    )
    .expect("record redacted");
    v.apply(&human(20), redacted);
    assert!(found_records(&v, &reader, "summary").is_empty());
    assert_eq!(found_records(&v, &reader, "scrubbed"), vec![rec.clone()]);
    assert_eq!(found_records(&v, &reader, "H2"), vec![rec.clone()]);
    assert_eq!(found_records(&v, &reader, "Atlas"), vec![rec]);
    assert!(found_records(&v, &reader, "zxcvblob").is_empty());
}

#[test]
fn put_record_and_index_arrived_produce_identical_postings() {
    let mut v = Vault::new();
    let rec = put_rec(
        &mut v,
        10,
        whole(),
        "body alpha text",
        &[
            ("doc_id", "H2"),
            ("title", "Fence-first"),
            ("project", "Atlas"),
            ("qualified_id", "ADR-0042"),
            ("metadata", "zxcvblob"),
            ("turn", "deadbeef"),
        ],
        0,
        vec![],
        "act-10/parity",
    );

    let put_postings = index_rows_snapshot(&v.view(), &TABLE_POSTING);
    let put_docs = index_rows_snapshot(&v.view(), &TABLE_DOCUMENT);
    let put_rows = index_rows_snapshot(&v.view(), &TABLE_ROW);
    let put_text = index_rows_snapshot(&v.view(), &TABLE_TEXT);
    assert!(!put_postings.is_empty(), "put_record must emit postings");

    // Archive removes all index entries; restore + index_arrived rebuilds them from stored_doc.
    let arch = archive(&v.view(), &human(20), &rec).expect("archived");
    v.apply(&human(20), arch);
    assert!(
        index_rows_snapshot(&v.view(), &TABLE_POSTING).is_empty(),
        "archiving removes postings"
    );

    let rest = restore(&v.view(), &rec).expect("restored");
    v.apply(&human(30), rest);
    let reg = register(vec![record_kind()]);
    let arrived = index_arrived(&v.view(), &rec, &reg);
    v.apply(&human(40), arrived);

    assert_eq!(
        index_rows_snapshot(&v.view(), &TABLE_POSTING),
        put_postings,
        "index_arrived must produce identical TABLE_POSTING entries to put_record"
    );
    assert_eq!(
        index_rows_snapshot(&v.view(), &TABLE_DOCUMENT),
        put_docs,
        "index_arrived must produce identical TABLE_DOCUMENT entries to put_record"
    );
    assert_eq!(
        index_rows_snapshot(&v.view(), &TABLE_ROW),
        put_rows,
        "index_arrived must produce identical TABLE_ROW entries to put_record"
    );
    assert_eq!(
        index_rows_snapshot(&v.view(), &TABLE_TEXT),
        put_text,
        "index_arrived must produce identical TABLE_TEXT entries to put_record"
    );
}

#[test]
fn word_corpus_stats_strict_view_non_interference() {
    let visible_place = whole();
    let hidden_place = Place::whole_world(id("hidden-world"));

    let mut v = Vault::new();
    let vis1 = put_rec(
        &mut v,
        10,
        visible_place,
        "fence notes",
        &[("doc_id", "H2"), ("project", "Atlas")],
        0,
        vec![],
        "act-10/vis1",
    );
    let _vis2 = put_rec(
        &mut v,
        11,
        visible_place,
        "atlas summary",
        &[("doc_id", "S1")],
        0,
        vec![],
        "act-11/vis2",
    );

    // Reader sees `visible_place` up to RESTRICTED (cannot see SEALED or `hidden_place`).
    let reader = ScopeValue {
        reader: id("observer"),
        at: Moment(1000),
        sights: vec![Sight {
            place: visible_place,
            window: Window::ALWAYS,
            floor: level::RESTRICTED,
        }],
    };
    let door = ScopedMemory::for_reader(ReaderScope::sealed(reader.clone()));
    let query_terms = terms(&[
        "Atlas",
        "fence",
        "H2",
        "s1",
        "secretword",
        "sealedword",
        "archivedword",
        "derivedhidden",
        "derivedsealed",
    ]);

    let measure = |v: &Vault| {
        let view = v.view();
        let direct = word_corpus_stats(&view, &reader, &[TABLE_RECORD], &[], &query_terms);
        let via_door = door
            .word_corpus_stats(&view, &[TABLE_RECORD], &[], &query_terms)
            .expect("ScopedMemory provides word_corpus_stats");
        assert_eq!(direct, via_door);
        direct
    };

    let baseline = measure(&v);
    assert_eq!(baseline.documents, 2);
    assert_eq!(baseline.term_df.get("atlas"), Some(&2));
    assert_eq!(baseline.term_df.get("fence"), Some(&1));
    assert_eq!(baseline.term_df.get("h2"), Some(&1));
    assert_eq!(baseline.term_df.get("s1"), Some(&1));
    assert_eq!(baseline.term_df.get("secretword"), Some(&0));
    assert_eq!(baseline.term_df.get("sealedword"), Some(&0));
    assert_eq!(baseline.term_df.get("archivedword"), Some(&0));
    assert_eq!(baseline.term_df.get("derivedhidden"), Some(&0));
    assert_eq!(baseline.term_df.get("derivedsealed"), Some(&0));

    // 1. Add a hidden row in an unreadable place.
    let hidden = put_rec(
        &mut v,
        20,
        hidden_place,
        "atlas fence secretword",
        &[("doc_id", "H2")],
        0,
        vec![],
        "act-20/hidden",
    );
    assert_eq!(
        measure(&v),
        baseline,
        "hidden-place row must not change stats"
    );

    // 2. Add a sealed row inside the reader's visible place.
    let _sealed = put_rec(
        &mut v,
        21,
        visible_place,
        "atlas sealedword",
        &[("doc_id", "H2")],
        level::SEALED,
        vec![],
        "act-21/sealed",
    );
    assert_eq!(measure(&v), baseline, "sealed row must not change stats");

    // 3. Add a visible row and archive it.
    let archived = put_rec(
        &mut v,
        22,
        visible_place,
        "atlas archivedword",
        &[("doc_id", "H2")],
        0,
        vec![],
        "act-22/arch",
    );
    let arch_batch = archive(&v.view(), &human(23), &archived).expect("archived");
    v.apply(&human(23), arch_batch);
    assert_eq!(measure(&v), baseline, "archived row must not change stats");

    // 4. Add a derived row in the visible place whose source is in the hidden place.
    let _derived_from_hidden = put_rec(
        &mut v,
        24,
        visible_place,
        "atlas derivedhidden",
        &[("doc_id", "H2")],
        0,
        vec![hidden.clone()],
        "act-24/derived-hidden",
    );
    assert_eq!(
        measure(&v),
        baseline,
        "derived row with hidden source must not change stats"
    );

    // 5. Add a derived row from a visible row, then redact a separate source to seal its derived child.
    let extra_src = put_rec(
        &mut v,
        25,
        hidden_place,
        "hidden origin",
        &[],
        0,
        vec![],
        "act-25/hidden-src",
    );
    let _derived_multi = put_rec(
        &mut v,
        26,
        visible_place,
        "atlas derivedsealed",
        &[],
        0,
        vec![vis1, extra_src.clone()],
        "act-26/derived-multi",
    );
    let red = redact(
        &v.view(),
        &record_kind(),
        &human(27),
        &extra_src,
        "redacted".into(),
    )
    .expect("redacted hidden source");
    v.apply(&human(27), red);
    assert_eq!(
        measure(&v),
        baseline,
        "sealed derived row must not change stats"
    );

    // 6. Delete a hidden row.
    let del = delete(&v.view(), &human(28), &hidden, DeleteCause::Asked).expect("deleted");
    v.apply(&human(28), del);
    assert_eq!(
        measure(&v),
        baseline,
        "deleting a hidden row must not change stats"
    );
}

#[test]
fn word_corpus_stats_respects_inside_narrowing() {
    let world = whole().world;
    let proj_a = Place {
        world,
        facet: Axis::Whole,
        relationship: Axis::Whole,
        project: Axis::One(id("proj-a")),
    };
    let proj_b = Place {
        world,
        facet: Axis::Whole,
        relationship: Axis::Whole,
        project: Axis::One(id("proj-b")),
    };

    let mut v = Vault::new();
    put_rec(
        &mut v,
        10,
        proj_a,
        "atlas alpha note",
        &[("doc_id", "H2")],
        0,
        vec![],
        "act-10/a1",
    );
    put_rec(
        &mut v,
        11,
        proj_a,
        "alpha second",
        &[("title", "Fence-first")],
        0,
        vec![],
        "act-11/a2",
    );
    put_rec(
        &mut v,
        12,
        proj_b,
        "beta note",
        &[("project", "Atlas")],
        0,
        vec![],
        "act-12/b1",
    );

    let snap = v.view();
    let spy = SpyView::new(&snap);
    let query_terms = terms(&["atlas", "alpha", "beta", "H2", "fence"]);

    // 1. Narrowed call BEFORE any un-narrowed call must NOT write to View::kept.
    let stats_a = NarrowedMemory
        .word_corpus_stats(&spy, &[TABLE_RECORD], &[proj_a], &query_terms)
        .expect("NarrowedMemory provides word_corpus_stats");
    assert_eq!(stats_a.documents, 2);
    assert_eq!(stats_a.term_df.get("atlas"), Some(&1));
    assert_eq!(stats_a.term_df.get("alpha"), Some(&2));
    assert_eq!(stats_a.term_df.get("beta"), Some(&0));
    assert_eq!(stats_a.term_df.get("h2"), Some(&1));
    assert_eq!(stats_a.term_df.get("fence"), Some(&1));
    assert_eq!(
        spy.keep_writes.get(),
        0,
        "inside-narrowed call must never cache into View::kept"
    );
    assert!(spy.cache.borrow().is_empty());
    assert!(
        spy.weigh_begins.get() > 0,
        "word_corpus_stats must call weighs(true)"
    );
    assert_eq!(
        spy.weigh_depth.get(),
        0,
        "weighs(true)/(false) must balance"
    );

    // 2. Subsequent un-narrowed call sees the full visible corpus (not poisoned by step 1)
    //    and populates View::kept.
    let stats_all = NarrowedMemory
        .word_corpus_stats(&spy, &[TABLE_RECORD], &[], &query_terms)
        .expect("NarrowedMemory provides word_corpus_stats");
    assert_eq!(stats_all.documents, 3);
    assert_eq!(stats_all.term_df.get("atlas"), Some(&2));
    assert_eq!(stats_all.term_df.get("alpha"), Some(&2));
    assert_eq!(stats_all.term_df.get("beta"), Some(&1));
    assert_eq!(stats_all.term_df.get("h2"), Some(&1));
    assert_eq!(stats_all.term_df.get("fence"), Some(&1));
    assert_eq!(spy.keep_writes.get(), 1, "un-narrowed call caches corpus");

    // 3. Narrowed call AFTER View::kept is populated must ignore cached whole-corpus count
    //    and must not overwrite the cache.
    let stats_b = NarrowedMemory
        .word_corpus_stats(&spy, &[TABLE_RECORD], &[proj_b], &query_terms)
        .expect("NarrowedMemory provides word_corpus_stats");
    assert_eq!(stats_b.documents, 1);
    assert_eq!(stats_b.term_df.get("atlas"), Some(&1));
    assert_eq!(stats_b.term_df.get("alpha"), Some(&0));
    assert_eq!(stats_b.term_df.get("beta"), Some(&1));
    assert_eq!(stats_b.term_df.get("h2"), Some(&0));
    assert_eq!(stats_b.term_df.get("fence"), Some(&0));
    assert_eq!(spy.keep_writes.get(), 1);
    assert_eq!(spy.kept_hits.get(), 0);

    // 4. Another un-narrowed call reuses the cached View::kept entry cleanly.
    let stats_all_again = NarrowedMemory
        .word_corpus_stats(&spy, &[TABLE_RECORD], &[], &query_terms)
        .expect("NarrowedMemory provides word_corpus_stats");
    assert_eq!(stats_all_again, stats_all);
    assert!(
        spy.kept_hits.get() >= 1,
        "un-narrowed call reuses View::kept"
    );

    // 5. ScopedMemory agrees with NarrowedMemory on every inside slice and honors term cap (<= 256).
    let scoped = ScopedMemory::for_reader(ReaderScope::sealed(everyone()));
    assert_eq!(
        scoped
            .word_corpus_stats(&spy, &[TABLE_RECORD], &[proj_a], &query_terms)
            .unwrap(),
        stats_a
    );
    assert_eq!(
        scoped
            .word_corpus_stats(&spy, &[TABLE_RECORD], &[proj_b], &query_terms)
            .unwrap(),
        stats_b
    );
    assert_eq!(
        scoped
            .word_corpus_stats(&spy, &[TABLE_RECORD], &[], &query_terms)
            .unwrap(),
        stats_all
    );

    let many_terms: Vec<String> = (0..300).map(|i| format!("term{i}")).collect();
    let capped = scoped
        .word_corpus_stats(&spy, &[TABLE_RECORD], &[], &many_terms)
        .unwrap();
    assert_eq!(capped.documents, 3);
    assert_eq!(capped.term_df.len(), 256, "unique terms are capped at 256");
    assert_eq!(spy.weigh_depth.get(), 0);
}

/// A deterministic `View` over `Snapshot` that controls `View::past_deadline` and
/// `View::scan_in_time` directly by `TABLE_POSTING` scan count (zero wall-clock sleeps).
struct DeadlineView<'a> {
    inner: &'a Snapshot,
    posting_scans: Cell<usize>,
    cut_posting_scan: Option<(usize, usize)>,
    deadline_after_posting_scans: Option<usize>,
    cut: Cell<bool>,
}

impl<'a> DeadlineView<'a> {
    fn cut_on_posting_scan(inner: &'a Snapshot, scan_num: usize, max_rows: usize) -> Self {
        Self {
            inner,
            posting_scans: Cell::new(0),
            cut_posting_scan: Some((scan_num, max_rows)),
            deadline_after_posting_scans: None,
            cut: Cell::new(false),
        }
    }

    fn deadline_after_posting_scans(inner: &'a Snapshot, scans: usize) -> Self {
        Self {
            inner,
            posting_scans: Cell::new(0),
            cut_posting_scan: None,
            deadline_after_posting_scans: Some(scans),
            cut: Cell::new(false),
        }
    }
}

impl View for DeadlineView<'_> {
    fn past_deadline(&self) -> bool {
        if self
            .deadline_after_posting_scans
            .is_some_and(|after| self.posting_scans.get() >= after)
        {
            self.cut.set(true);
        }
        self.cut.get()
    }

    fn scan_in_time(&self, table: &Name, prefix: &[u8], each: &mut dyn FnMut(Row)) -> bool {
        if *table == TABLE_POSTING {
            let scan_num = self.posting_scans.get() + 1;
            self.posting_scans.set(scan_num);
            let rows = self.inner.scan(table, prefix);
            if let Some(max_rows) = self
                .cut_posting_scan
                .and_then(|(cut_at, max_rows)| (scan_num == cut_at).then_some(max_rows))
            {
                for (_, row) in rows.into_iter().take(max_rows) {
                    each(row);
                }
                self.cut.set(true);
                return false;
            }
            for (_, row) in rows {
                each(row);
            }
            return true;
        }
        for (_, row) in self.inner.scan(table, prefix) {
            each(row);
        }
        true
    }

    fn get(&self, key: &RowKey) -> Option<Row> {
        self.inner.get(key)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.inner.scan(table, prefix)
    }

    fn seq(&self) -> u64 {
        self.inner.seq()
    }
}

#[test]
fn word_corpus_stats_omits_single_token_term_when_scan_cut_by_deadline() {
    let mut v = Vault::new();
    put_rec(
        &mut v,
        10,
        whole(),
        "alpha beta gamma",
        &[],
        0,
        vec![],
        "act-10/d1",
    );
    put_rec(
        &mut v,
        11,
        whole(),
        "alpha beta gamma",
        &[],
        0,
        vec![],
        "act-11/d2",
    );
    put_rec(
        &mut v,
        12,
        whole(),
        "beta gamma",
        &[],
        0,
        vec![],
        "act-12/d3",
    );

    let snap = v.view();
    let reader = everyone();
    let query_terms = terms(&["alpha", "beta", "gamma"]);

    // Baseline without deadline confirms all three terms have exact counts.
    let baseline = word_corpus_stats(&snap, &reader, &[TABLE_RECORD], &[], &query_terms);
    assert_eq!(baseline.documents, 3);
    assert_eq!(baseline.term_df.get("alpha"), Some(&2));
    assert_eq!(baseline.term_df.get("beta"), Some(&3));
    assert_eq!(baseline.term_df.get("gamma"), Some(&3));

    // Cut the second posting scan ("beta") mid-scan at both 0 and 1 rows.
    for max_rows in [0, 1] {
        let scoped_view = DeadlineView::cut_on_posting_scan(&snap, 2, max_rows);
        let scoped = word_corpus_stats(&scoped_view, &reader, &[TABLE_RECORD], &[], &query_terms);
        assert_eq!(scoped.documents, 3);
        assert_eq!(
            scoped.term_df.get("alpha"),
            Some(&2),
            "prior completed term must stay exact"
        );
        assert!(
            !scoped.term_df.contains_key("beta"),
            "single-token term cut at {max_rows} rows must be omitted, not recorded as partial"
        );
        assert!(
            !scoped.term_df.contains_key("gamma"),
            "subsequent term after deadline cut must be omitted"
        );
        assert_eq!(scoped.term_df.len(), 1);
        assert!(scoped_view.cut.get());
        assert_eq!(scoped_view.posting_scans.get(), 2);

        let narrowed_view = DeadlineView::cut_on_posting_scan(&snap, 2, max_rows);
        let narrowed = NarrowedMemory
            .word_corpus_stats(&narrowed_view, &[TABLE_RECORD], &[], &query_terms)
            .expect("NarrowedMemory provides word_corpus_stats");
        assert_eq!(narrowed, scoped);
        assert!(narrowed_view.cut.get());
        assert_eq!(narrowed_view.posting_scans.get(), 2);
    }
}

#[test]
fn word_corpus_stats_omits_multi_token_term_when_deadline_fires_between_parts() {
    let mut v = Vault::new();
    // "fence" matches two documents that do NOT contain "first", and "first" matches a
    // third document that does NOT contain "fence", so true DF("fence-first") == 0.
    put_rec(
        &mut v,
        10,
        whole(),
        "alpha fence only",
        &[],
        0,
        vec![],
        "act-10/d1",
    );
    put_rec(
        &mut v,
        11,
        whole(),
        "fence alone",
        &[],
        0,
        vec![],
        "act-11/d2",
    );
    put_rec(
        &mut v,
        12,
        whole(),
        "first zeta",
        &[],
        0,
        vec![],
        "act-12/d3",
    );

    let snap = v.view();
    let reader = everyone();
    let query_terms = terms(&["alpha", "fence-first", "zeta"]);

    // Baseline without deadline confirms true DF("fence-first") is 0.
    let baseline = word_corpus_stats(&snap, &reader, &[TABLE_RECORD], &[], &query_terms);
    assert_eq!(baseline.documents, 3);
    assert_eq!(baseline.term_df.get("alpha"), Some(&1));
    assert_eq!(baseline.term_df.get("fence-first"), Some(&0));
    assert_eq!(baseline.term_df.get("zeta"), Some(&1));

    // Scan 1 completes "alpha"; scan 2 completes the first part ("fence") of "fence-first"
    // with 2 rows, then past_deadline() fires before scanning the second part ("first").
    let scoped_view = DeadlineView::deadline_after_posting_scans(&snap, 2);
    let scoped = word_corpus_stats(&scoped_view, &reader, &[TABLE_RECORD], &[], &query_terms);
    assert_eq!(scoped.documents, 3);
    assert_eq!(scoped.term_df.get("alpha"), Some(&1));
    assert!(
        !scoped.term_df.contains_key("fence-first"),
        "multi-token term cut between parts must be omitted, never recorded as first part's count"
    );
    assert!(!scoped.term_df.contains_key("zeta"));
    assert_eq!(scoped.term_df.len(), 1);
    assert!(scoped_view.cut.get());
    assert_eq!(scoped_view.posting_scans.get(), 2);

    let narrowed_view = DeadlineView::deadline_after_posting_scans(&snap, 2);
    let narrowed = NarrowedMemory
        .word_corpus_stats(&narrowed_view, &[TABLE_RECORD], &[], &query_terms)
        .expect("NarrowedMemory provides word_corpus_stats");
    assert_eq!(narrowed, scoped);
    assert!(narrowed_view.cut.get());
    assert_eq!(narrowed_view.posting_scans.get(), 2);
}

#[test]
fn word_corpus_stats_omits_multi_token_term_when_second_part_scan_is_cut() {
    let mut v = Vault::new();
    // All three documents hold both "fence" and "first", so true DF("fence-first") == 3.
    put_rec(
        &mut v,
        10,
        whole(),
        "alpha note",
        &[("title", "Fence-first")],
        0,
        vec![],
        "act-10/d1",
    );
    put_rec(
        &mut v,
        11,
        whole(),
        "middle note",
        &[("title", "Fence-first")],
        0,
        vec![],
        "act-11/d2",
    );
    put_rec(
        &mut v,
        12,
        whole(),
        "zeta note",
        &[("title", "Fence-first")],
        0,
        vec![],
        "act-12/d3",
    );

    let snap = v.view();
    let reader = everyone();
    let query_terms = terms(&["alpha", "fence-first", "zeta"]);

    // Baseline without deadline confirms true DF("fence-first") is 3.
    let baseline = word_corpus_stats(&snap, &reader, &[TABLE_RECORD], &[], &query_terms);
    assert_eq!(baseline.documents, 3);
    assert_eq!(baseline.term_df.get("alpha"), Some(&1));
    assert_eq!(baseline.term_df.get("fence-first"), Some(&3));
    assert_eq!(baseline.term_df.get("zeta"), Some(&1));

    // Scan 1 completes "alpha"; scan 2 completes "fence" (3 rows); scan 3 cuts "first" mid-scan.
    for max_rows in [0, 1] {
        let scoped_view = DeadlineView::cut_on_posting_scan(&snap, 3, max_rows);
        let scoped = word_corpus_stats(&scoped_view, &reader, &[TABLE_RECORD], &[], &query_terms);
        assert_eq!(scoped.documents, 3);
        assert_eq!(scoped.term_df.get("alpha"), Some(&1));
        assert!(
            !scoped.term_df.contains_key("fence-first"),
            "multi-token term whose second part was cut at {max_rows} rows must be omitted"
        );
        assert!(!scoped.term_df.contains_key("zeta"));
        assert_eq!(scoped.term_df.len(), 1);
        assert!(scoped_view.cut.get());
        assert_eq!(scoped_view.posting_scans.get(), 3);

        let narrowed_view = DeadlineView::cut_on_posting_scan(&snap, 3, max_rows);
        let narrowed = NarrowedMemory
            .word_corpus_stats(&narrowed_view, &[TABLE_RECORD], &[], &query_terms)
            .expect("NarrowedMemory provides word_corpus_stats");
        assert_eq!(narrowed, scoped);
        assert!(narrowed_view.cut.get());
        assert_eq!(narrowed_view.posting_scans.get(), 3);
    }
}
