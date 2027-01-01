//! A full document/posting read and the impact walk must give the same answer
//! after changes that do not rewrite a single word entry.
use crate::test_vault::*;
use crate::view::{BodyOf, NarrowedView, Reader};
use core_base::register::Name;
use core_memory::{DeleteCause, Lineage, SourceMark, index as ix, narrowed};
use core_rows::memory::{
    Hit, KIND_LINEAGE, MemoryCalls, NewRecord, Query, TABLE_RECORD, WordCorpusStats,
};
use core_rows::scope::{Axis, Moment, Place, Window, level};
use core_rows::store::{Batch, Draft, RowKey, View};
use core_rows::words::Corpus;

const RECORD_CORPUS: &[u8] = b"memory.index.words.corpus\0memory.record";

fn outside(window: Window) -> Reader {
    let mut scope = scope_for("outside", &[place()], level::PRIVATE);
    scope.sights[0].window = window;
    Reader::Value(scope)
}

fn place() -> Place {
    world("a")
}

impl Vault {
    fn put_word(&mut self, kind: Name, at: u64, record: NewRecord) -> RowKey {
        let mut cx = context(at);
        cx.writer.id = id("author");
        let decl = self.tables.kinds.get(&kind).unwrap();
        let (rid, batch) =
            core_memory::put_record(&self.store.snapshot(), decl, &cx, record).unwrap();
        self.apply_as(cx.writer.id, batch, at);
        RowKey::by_id(TABLE_RECORD, rid.0)
    }
}

const RECENT: Window = Window {
    from: Some(Moment(20)),
    until: None,
};

#[test]
fn corpus_stats_use_packed_postings_for_the_owner_and_a_restricted_reader() {
    let mut v = vault();
    let project = Place {
        project: Axis::One(id("orchard")),
        ..place()
    };
    for (at, p, text) in [
        (10, place(), "alder secret"),
        (30, project, "alder tree"),
        (40, project, "cedar"),
    ] {
        v.put_word(NOTE, at, v.note(p, level::PUBLIC, text));
    }
    let terms = ["alder", "alder tree", "secret"].map(String::from);
    for (reader, inside, documents, secret) in [
        (owner(), vec![], 3, 1),
        (owner(), vec![project], 2, 0),
        (outside(RECENT), vec![], 2, 0),
    ] {
        let act = || view(&v, reader.clone());
        let view = act();
        assert!(view.whole().word_index().is_some());
        let got = view
            .memory()
            .word_corpus_stats(&view, &[TABLE_RECORD], &inside, &terms)
            .unwrap();
        assert!(
            view.weighed()
                .iter()
                .all(|key| key.table != ix::TABLE_POSTING)
        );
        let oracle = narrowed::word_corpus_stats(&act(), &[TABLE_RECORD], &inside, &terms);
        assert_eq!(got, oracle);
        assert_eq!(got.documents, documents);
        assert_eq!(got.term_df["secret"], secret);
        assert_eq!(got.term_df["alder tree"], 1);
    }
}

#[test]
fn corpus_stats_for_multiple_judges_exclude_held_rows_without_serving_candidates() {
    let mut v = vault();
    v.put_word(NOTE, 10, v.note(place(), level::PUBLIC, "alder tree"));
    let row = v.put_word(
        SECOND_NOTE,
        20,
        v.note(place(), level::PUBLIC, "alder secret"),
    );
    let holders = held(&row, place(), &["author", "owner"]);
    v.apply_as(id("author"), Batch::new().put(holders), 30);
    let act = || {
        let other = Reader::EveryWorld {
            reader: id("outside"),
            at: Moment(100),
        };
        NarrowedView::new(&read(&v), BodyOf::Core, owner(), vec![other])
            .judging_writes_by(&[true, true])
            .core_rows_seen_by_every_reader()
    };
    let view = act();
    let terms = ["secret", "alder", "alder secret"].map(String::from);
    let got = view
        .memory()
        .word_corpus_stats(&view, &[], &[], &terms)
        .unwrap();
    assert!(view.served().is_empty());
    assert_eq!(got, narrowed::word_corpus_stats(&act(), &[], &[], &terms));
    assert_eq!(got.documents, 1);
    assert_eq!(got.term_df["alder"], 1);
    assert_eq!(got.term_df["secret"], 0);
    assert_eq!(got.term_df["alder secret"], 0);
}

#[test]
fn corpus_stats_with_another_view_cannot_use_the_doors_wider_index() {
    let mut v = vault();
    v.put_word(NOTE, 10, v.note(place(), level::PUBLIC, "alder secret"));
    let door = view(&v, outside(Window::ALWAYS));
    let later = view(&v, outside(RECENT));
    let got = door
        .memory()
        .word_corpus_stats(&later, &[], &[], &["secret".into()])
        .unwrap();
    assert_eq!(got.documents, 0);
    assert_eq!(got.term_df["secret"], 0);
}

fn query() -> Query {
    Query {
        words: Some("alder".into()),
        tables: vec![TABLE_RECORD],
        limit: 20,
        ..Query::default()
    }
}

fn hits(view: &NarrowedView, query: &Query) -> Vec<Hit> {
    let mut result = vec![];
    view.memory().search_each(view, query, &mut |found| {
        result.push(found.hit);
        true
    });
    result
}

fn check(view: &NarrowedView, documents: usize, df: usize) -> Vec<Hit> {
    let query = query();
    let prefix = ix::partition_key(&TABLE_RECORD, &place(), 0);
    let term = ix::term_id("alder").to_stored();
    assert_eq!(view.scan(&ix::TABLE_DOCUMENT, &prefix).len(), documents);
    assert_eq!(view.scan(&ix::TABLE_POSTING, &term).len(), df);
    assert!(view.whole().word_index().is_some());
    assert!(view.word_index().is_none());
    let full = narrowed::plain_search(view, &query);
    let hits = hits(view, &query);
    assert_eq!(hits.len(), df);
    let scope = view.callers_value(&full[0].hit.row).unwrap();
    assert_eq!(ix::search(&view.whole(), &scope, &query), hits);
    assert_eq!(hits, full.into_iter().map(|f| f.hit).collect::<Vec<_>>());
    hits
}

fn sample() -> (Vault, RowKey, Vec<Hit>) {
    let mut v = vault();
    v.put_word(NOTE, 30, v.note(place(), level::PUBLIC, "alder tree"));
    v.put_word(NOTE, 40, v.note(place(), level::PUBLIC, "cedar"));
    let baseline = check(&view(&v, outside(Window::ALWAYS)), 2, 1);
    let row = v.put_word(
        SECOND_NOTE,
        10,
        v.note(place(), level::PUBLIC, "alder alder and more words"),
    );
    check(&view(&v, outside(Window::ALWAYS)), 3, 2);
    (v, row, baseline)
}

#[test]
fn a_lineage_naming_a_missing_kept_source_needs_the_roster() {
    let (mut v, row, baseline) = sample();
    let key = core_memory::lineage_key(&row);
    let table = core_rows::conversation::KEPT_TABLES[0].clone();
    let mut lineage = Lineage::default();
    lineage.sources.insert(
        RowKey::by_id(table, id("missing")),
        SourceMark::Seen {
            place: place(),
            written: Moment(1),
            level: 0,
        },
    );
    let draft = Draft::of(key, KIND_LINEAGE, place(), &lineage);
    v.apply_as(id("author"), Batch::new().put(draft), 50);
    assert_eq!(check(&view(&v, outside(Window::ALWAYS)), 2, 1), baseline);
}

fn found_by_scan(v: &Vault) -> (Vec<Hit>, Corpus) {
    let query = Query {
        vector: Some(vec![1.0]),
        ..query()
    };
    let view = view(v, outside(Window::ALWAYS));
    let hits = hits(&view, &query);
    let corpus = view
        .kept(RECORD_CORPUS)
        .expect("the search kept its corpus");
    (hits, postcard::from_bytes(&corpus).unwrap())
}

fn history(each: &mut dyn FnMut(&Vault)) {
    let mut cx = context(50);
    cx.writer.id = id("author");
    let mut v = vault();
    each(&v);
    let first = v.put_word(NOTE, 30, v.note(place(), level::PUBLIC, "alder tree"));
    each(&v);
    let second = v.put_word(
        SECOND_NOTE,
        10,
        v.note(place(), level::PUBLIC, "alder alder and more words"),
    );
    each(&v);
    let batch = core_memory::archive(&v.store.snapshot(), &cx, &second);
    v.apply_as(id("author"), batch.unwrap(), 50);
    each(&v);
    let batch = core_memory::restore(&v.store.snapshot(), &second);
    v.apply_as(id("author"), batch.unwrap(), 60);
    each(&v);
    // What the restore owes the index (`memory.index.owed`), as a tick pays it: a commit of index rows alone.
    let owed = v.store.markers(&ix::WORK_INDEX_OWED).pop().unwrap();
    let row = ix::decode_row_key(&owed.key).unwrap();
    let batch = core_memory::index_arrived(&v.store.snapshot(), &row, &v.tables.kinds);
    v.apply_as(id("author"), batch, 70);
    each(&v);
    let batch = core_memory::delete(&v.store.snapshot(), &cx, &first, DeleteCause::Asked);
    v.apply_as(id("author"), batch.unwrap(), 80);
    each(&v);
}

// Search after every commit and compare with the first-ever search of each prefix.
#[test]
fn a_kept_corpus_ends_with_every_change_of_a_list() {
    let mut kept = Vec::new();
    history(&mut |v| kept.push(found_by_scan(v)));
    let counts = |(hits, corpus): &(Vec<Hit>, Corpus)| (hits.len(), corpus.documents);
    let counts: Vec<_> = kept.iter().map(counts).collect();
    assert_eq!(
        counts,
        [(0, 0), (1, 1), (2, 2), (1, 1), (1, 1), (2, 2), (1, 1)]
    );
    for (n, kept) in kept.iter().enumerate() {
        let mut commits = 0..;
        history(&mut |v| {
            if commits.next() == Some(n) {
                assert_eq!(*kept, found_by_scan(v), "after {n} commits");
            }
        });
    }
}

#[test]
fn act_memory_word_corpus_stats_narrows_caches_and_weighs() {
    let mut v = vault();
    let project = |name| Place {
        project: Axis::One(id(name)),
        ..place()
    };
    let a = project("proj-a");
    let b = project("proj-b");
    let remote = world("hidden-world");
    let with_field = |v: &Vault, p, text, k: &str, value: &str| NewRecord {
        fields: [(k.to_owned(), value.to_owned())].into(),
        ..v.note(p, level::PUBLIC, text)
    };
    v.put_word(NOTE, 10, with_field(&v, a, "alder note", "doc_id", "H2"));
    v.put_word(
        NOTE,
        20,
        with_field(&v, b, "alder cedar", "project", "Atlas"),
    );
    let terms = ["alder", "H2", "atlas", "secret"].map(str::to_owned);
    let stats = |view: &NarrowedView, inside: &[Place]| {
        view.memory()
            .word_corpus_stats(view, &[TABLE_RECORD], inside, &terms)
            .unwrap()
    };
    let counts =
        |s: &WordCorpusStats| ["alder", "h2", "atlas", "secret"].map(|term| s.term_df[term]);
    let act = view(&v, outside(Window::ALWAYS));
    let inside_a = stats(&act, &[a]);
    assert!(act.was_searched());
    let weighed = act.weighed();
    assert!(!weighed.is_empty());
    assert!(act.served().iter().all(|s| weighed.contains(&s.key)));
    assert_eq!((inside_a.documents, counts(&inside_a)), (1, [1, 1, 0, 0]));
    assert!(act.kept(RECORD_CORPUS).is_none());
    let baseline = stats(&act, &[]);
    assert_eq!((baseline.documents, counts(&baseline)), (2, [2, 1, 1, 0]));
    assert!(act.kept(RECORD_CORPUS).is_some());

    let hidden = v.put_word(
        NOTE,
        30,
        with_field(&v, remote, "alder secret", "doc_id", "H2"),
    );
    v.put_word(NOTE, 31, v.note(a, level::SEALED, "alder secret"));
    v.put_word(
        NOTE,
        32,
        NewRecord {
            written_from: vec![hidden],
            ..v.note(a, level::PUBLIC, "alder secret")
        },
    );
    let after = view(&v, outside(Window::ALWAYS));
    assert_eq!(stats(&after, &[]), baseline);
    assert_eq!(stats(&after, &[a]), inside_a);
}
