//! A full document/posting read and the impact walk must give the same answer
//! after changes that do not rewrite a single word entry.
use crate::folded::Folded;
use crate::types::{ReadState, Times};
use crate::verbs::VerbTable;
use crate::view::{BodyOf, NarrowedView, Reader};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_memory::{DeleteCause, Lineage, SourceMark, index as ix, narrowed};
use core_pack::Tables;
use core_pack_api::{BodyForm, Declaration, Version};
use core_rows::memory::{
    Hit, KIND_LINEAGE, MemoryCalls, NewRecord, Query, Source, TABLE_RECORD, WriteContext, Writer,
    WriterClass,
};
use core_rows::replica::CopyState;
use core_rows::scope::{Axis, Moment, Place, ScopeValue, Sight, Window, level};
use core_rows::store::{Batch, Change, Draft, KindDecl, ReaderRule, RowKey, Shape, Stamp, View};
use core_rows::words::Corpus;
use core_store::{Store, WriteHandle};
use std::collections::BTreeMap;
use std::sync::Arc;

const NOTES: Name = Name::new("notes");
const NOTE: Name = Name::new("notes.note");
const OTHER: Name = Name::new("notes.other");

fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.gate.word_counts"), &[s.as_bytes()])
}

fn place() -> Place {
    Place::whole_world(id("a"))
}

fn tables(held: bool) -> Arc<Tables> {
    let mut core = core_pack::declaration_part();
    core.kinds.extend(core_memory::kinds());
    let mut notes = Declaration::new(NOTES, Version::new(1, 0, 0));
    notes.body = BodyForm::Compiled;
    for name in [NOTE, OTHER] {
        let mut kind = KindDecl::new(name.clone(), TABLE_RECORD, Shape::Record);
        if held && name == OTHER {
            kind.readers = ReaderRule::Holders;
        } else {
            kind.indexed.words = true;
        }
        notes.kinds.push(kind);
    }
    Arc::new(core_pack::put_together(&core, &[notes]).unwrap())
}

struct Vault {
    store: Store,
    writer: WriteHandle,
    tables: Arc<Tables>,
}

impl Vault {
    fn new() -> Self {
        let (store, mut writer) = Store::open_in_memory();
        let tables = tables(false);
        writer.set_kinds(&tables.kinds).unwrap();
        Self {
            store,
            writer,
            tables,
        }
    }

    fn read(&self) -> ReadState {
        ReadState {
            snapshot: self.store.snapshot(),
            folded: std::sync::Arc::new(Folded::empty()),
            tables: self.tables.clone(),
            verbs: Arc::new(VerbTable::default()),
            copy: CopyState {
                storage: id("copy"),
                joined: true,
            },
            machine: id("machine"),
            times: Times {
                recording: Moment(100),
                authority: Moment(100),
            },
        }
    }

    fn view(&self, window: Window) -> NarrowedView {
        let read = self.read();
        let scope = ScopeValue {
            reader: id("outside"),
            at: Moment(100),
            sights: vec![Sight {
                place: place(),
                window,
                floor: 1,
            }],
        };
        NarrowedView::new(&read, BodyOf::Pack(NOTES), Reader::Value(scope), vec![])
    }

    fn apply(&mut self, at: u64, batch: Batch) {
        let stamp = Stamp {
            who: id("author"),
            when: Moment(at),
            basis: id("receipt"),
            machine: id("machine"),
        };
        self.writer
            .apply(Change::from_batch(batch, &stamp))
            .unwrap();
    }

    fn put(&mut self, kind: Name, at: u64, text: &str) -> RowKey {
        self.put_at(kind, at, text, place())
    }

    fn put_at(&mut self, kind: Name, at: u64, text: &str, place: Place) -> RowKey {
        let kind = self.tables.kinds.get(&kind).unwrap();
        let cx = WriteContext {
            writer: Writer {
                id: id("author"),
                class: WriterClass::Human,
            },
            at: Moment(at),
        };
        let new = NewRecord {
            place,
            text: text.into(),
            fields: Default::default(),
            source: Source::UserStated,
            level: 0,
            written_from: vec![],
            origin: at.to_string().into_bytes(),
            occurred: None,
        };
        let (rid, batch) = core_memory::put_record(&self.store.snapshot(), kind, &cx, new).unwrap();
        self.apply(at, batch);
        RowKey::by_id(TABLE_RECORD, rid.0)
    }
}

fn owner() -> Reader {
    Reader::Everything {
        reader: id("owner"),
        at: Moment(100),
    }
}

#[test]
fn corpus_stats_use_packed_postings_for_the_owner_and_a_restricted_reader() {
    let mut v = Vault::new();
    let project = Place {
        project: Axis::One(id("orchard")),
        ..place()
    };
    v.put(NOTE, 10, "alder secret");
    v.put_at(NOTE, 30, "alder tree", project);
    v.put_at(NOTE, 40, "cedar", project);
    let recent = Window {
        from: Some(Moment(20)),
        until: None,
    };
    let restricted = Reader::Value(ScopeValue {
        reader: id("outside"),
        at: Moment(100),
        sights: vec![Sight {
            place: place(),
            window: recent,
            floor: 1,
        }],
    });
    let terms = ["alder", "alder tree", "secret"].map(String::from);
    for (reader, inside, documents, secret) in [
        (owner(), vec![], 3, 1),
        (owner(), vec![project], 2, 0),
        (restricted, vec![], 2, 0),
    ] {
        let act = || NarrowedView::new(&v.read(), BodyOf::Pack(NOTES), reader.clone(), vec![]);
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
    use core_rows::memory::{Holder, Holders, KIND_HOLDERS};

    let mut v = Vault::new();
    v.put(NOTE, 10, "alder tree");
    let row = v.put(OTHER, 20, "alder secret");
    let mut named = vec![Holder::Person(id("author")), Holder::Person(id("owner"))];
    named.sort();
    let holders = Draft::of(
        core_memory::holders_key(&row),
        KIND_HOLDERS,
        place(),
        &Holders { named },
    );
    v.apply(30, Batch::new().put(holders));
    let act = || {
        let other = Reader::EveryWorld {
            reader: id("outside"),
            at: Moment(100),
        };
        NarrowedView::new(&v.read(), BodyOf::Core, owner(), vec![other])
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
    let mut v = Vault::new();
    v.put(NOTE, 10, "alder secret");
    let door = v.view(Window::ALWAYS);
    let later = v.view(Window {
        from: Some(Moment(20)),
        until: None,
    });
    let got = door
        .memory()
        .word_corpus_stats(&later, &[], &[], &["secret".into()])
        .unwrap();
    assert_eq!(got.documents, 0);
    assert_eq!(got.term_df["secret"], 0);
}

fn check(view: &NarrowedView, documents: usize, df: usize) -> Vec<Hit> {
    let query = Query {
        words: Some("alder".into()),
        tables: vec![TABLE_RECORD],
        limit: 20,
        ..Query::default()
    };
    let prefix = ix::partition_key(&TABLE_RECORD, &place(), 0);
    let term = ix::term_id("alder").to_stored();
    assert_eq!(view.scan(&ix::TABLE_DOCUMENT, &prefix).len(), documents);
    assert_eq!(view.scan(&ix::TABLE_POSTING, &term).len(), df);
    assert!(view.whole().word_index().is_some());
    assert!(view.word_index().is_none());
    let full = narrowed::plain_search(view, &query);
    let mut hits = Vec::new();
    view.memory().search_each(view, &query, &mut |found| {
        hits.push(found.hit);
        true
    });
    assert_eq!(hits.len(), df);
    let scope = view.callers_value(&full[0].hit.row).unwrap();
    assert_eq!(ix::search(&view.whole(), &scope, &query), hits);
    assert_eq!(hits, full.into_iter().map(|f| f.hit).collect::<Vec<_>>());
    hits
}

fn sample() -> (Vault, RowKey, Vec<Hit>) {
    let mut v = Vault::new();
    v.put(NOTE, 30, "alder tree");
    v.put(NOTE, 40, "cedar");
    let baseline = check(&v.view(Window::ALWAYS), 2, 1);
    let row = v.put(OTHER, 10, "alder alder and more words");
    check(&v.view(Window::ALWAYS), 3, 2);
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
    v.apply(50, Batch::new().put(draft));
    assert_eq!(check(&v.view(Window::ALWAYS), 2, 1), baseline);
}

/// A pack's search by words and a vector together, which reads the index rows through its view, and the corpus that view
/// keeps of them for its next one.
fn found_by_scan(v: &Vault) -> (Vec<Hit>, Corpus) {
    let query = Query {
        words: Some("alder".into()),
        vector: Some(vec![1.0]),
        tables: vec![TABLE_RECORD],
        limit: 20,
        ..Query::default()
    };
    let view = v.view(Window::ALWAYS);
    let mut hits = Vec::new();
    view.memory().search_each(&view, &query, &mut |found| {
        hits.push(found.hit);
        true
    });
    let corpus = view.kept(b"memory.index.words.corpus\0memory.record");
    let corpus = corpus.expect("the search kept its corpus");
    (hits, postcard::from_bytes(&corpus).unwrap())
}

/// The words of two records as they come and go, `each` called before the first commit and after every one.
fn history(each: &mut dyn FnMut(&Vault)) {
    let writer = Writer {
        id: id("author"),
        class: WriterClass::Human,
    };
    let at = Moment(50);
    let cx = WriteContext { writer, at };
    let mut v = Vault::new();
    each(&v);
    let first = v.put(NOTE, 30, "alder tree");
    each(&v);
    let second = v.put(OTHER, 10, "alder alder and more words");
    each(&v);
    let batch = core_memory::archive(&v.store.snapshot(), &cx, &second);
    v.apply(50, batch.unwrap());
    each(&v);
    let batch = core_memory::restore(&v.store.snapshot(), &second);
    v.apply(60, batch.unwrap());
    each(&v);
    // What the restore owes the index (`memory.index.owed`), as a tick pays it: a commit of index rows alone.
    let owed = v.store.markers(&ix::WORK_INDEX_OWED).pop().unwrap();
    let row = ix::decode_row_key(&owed.key).unwrap();
    let batch = core_memory::index_arrived(&v.store.snapshot(), &row, &v.tables.kinds);
    v.apply(70, batch);
    each(&v);
    let batch = core_memory::delete(&v.store.snapshot(), &cx, &first, DeleteCause::Asked);
    v.apply(80, batch.unwrap());
    each(&v);
}

/// Memory writes the words of a row as one list, and a view keeps the corpus it summed from the rows that follow from
/// lists: it ends with every list put or deleted. A vault searched after every commit answers, to the bit, as one of
/// the same history that was never searched before.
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
    let mut v = Vault::new();
    let world = place().world;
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
    let hidden_place = Place::whole_world(id("hidden-world"));

    let put_with = |v: &mut Vault,
                    at: u64,
                    at_place: Place,
                    text: &str,
                    fields: &[(&str, &str)],
                    band: u8,
                    from: Vec<RowKey>| {
        let kind = v.tables.kinds.get(&NOTE).unwrap().clone();
        let cx = WriteContext {
            writer: Writer {
                id: id("author"),
                class: WriterClass::Human,
            },
            at: Moment(at),
        };
        let fields: BTreeMap<String, String> = fields
            .iter()
            .map(|(k, val)| ((*k).to_string(), (*val).to_string()))
            .collect();
        let new = NewRecord {
            place: at_place,
            text: text.into(),
            fields,
            source: Source::UserStated,
            level: band,
            written_from: from,
            origin: format!("stats-{at}").into_bytes(),
            occurred: None,
        };
        let (rid, batch) = core_memory::put_record(&v.store.snapshot(), &kind, &cx, new).unwrap();
        v.apply(at, batch);
        RowKey::by_id(TABLE_RECORD, rid.0)
    };

    put_with(
        &mut v,
        10,
        proj_a,
        "alder note",
        &[("doc_id", "H2")],
        0,
        vec![],
    );
    put_with(
        &mut v,
        20,
        proj_b,
        "alder cedar",
        &[("project", "Atlas")],
        0,
        vec![],
    );
    let terms = vec![
        "alder".to_string(),
        "H2".to_string(),
        "atlas".to_string(),
        "secret".to_string(),
    ];

    // Inside-narrowed call first must not populate View::kept and must record weighed + searched.
    let view = v.view(Window::ALWAYS);
    let inside_a = view
        .memory()
        .word_corpus_stats(&view, &[TABLE_RECORD], &[proj_a], &terms)
        .expect("ActMemory implements word_corpus_stats");
    assert!(view.was_searched());
    assert!(!view.weighed().is_empty());
    assert!(
        view.served()
            .iter()
            .all(|s| view.weighed().contains(&s.key)),
        "every index row read by word_corpus_stats is weighed, not handed whole"
    );
    assert_eq!(inside_a.documents, 1);
    assert_eq!(inside_a.term_df.get("alder"), Some(&1));
    assert_eq!(inside_a.term_df.get("h2"), Some(&1));
    assert_eq!(inside_a.term_df.get("atlas"), Some(&0));
    assert_eq!(inside_a.term_df.get("secret"), Some(&0));
    assert!(
        view.kept(b"memory.index.words.corpus\0memory.record")
            .is_none(),
        "inside-narrowed call must not populate View::kept"
    );

    // Un-narrowed call sees both visible rows and populates View::kept.
    let baseline = view
        .memory()
        .word_corpus_stats(&view, &[TABLE_RECORD], &[], &terms)
        .unwrap();
    assert_eq!(baseline.documents, 2);
    assert_eq!(baseline.term_df.get("alder"), Some(&2));
    assert_eq!(baseline.term_df.get("h2"), Some(&1));
    assert_eq!(baseline.term_df.get("atlas"), Some(&1));
    assert_eq!(baseline.term_df.get("secret"), Some(&0));
    assert!(
        view.kept(b"memory.index.words.corpus\0memory.record")
            .is_some()
    );

    // Hidden, sealed, and derived-from-hidden rows leave NarrowedView stats bit-for-bit identical.
    let hidden = put_with(
        &mut v,
        30,
        hidden_place,
        "alder secret",
        &[("doc_id", "H2")],
        0,
        vec![],
    );
    put_with(
        &mut v,
        31,
        proj_a,
        "alder secret",
        &[],
        level::SEALED,
        vec![],
    );
    put_with(&mut v, 32, proj_a, "alder secret", &[], 0, vec![hidden]);

    let after_view = v.view(Window::ALWAYS);
    let after = after_view
        .memory()
        .word_corpus_stats(&after_view, &[TABLE_RECORD], &[], &terms)
        .unwrap();
    assert_eq!(after, baseline);
    let after_a = after_view
        .memory()
        .word_corpus_stats(&after_view, &[TABLE_RECORD], &[proj_a], &terms)
        .unwrap();
    assert_eq!(after_a, inside_a);
}
