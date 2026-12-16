//! A full document/posting read and the impact walk must give the same answer
//! after changes that do not rewrite a single word entry.
use crate::folded::Folded;
use crate::types::{ReadState, Times};
use crate::verbs::VerbTable;
use crate::view::{BodyOf, NarrowedView, Reader};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_memory::{Lineage, SourceMark, index as ix, narrowed};
use core_pack::Tables;
use core_pack_api::{BodyForm, Declaration, Version};
use core_rows::memory::{
    Hit, Holders, KIND_HOLDERS, KIND_LINEAGE, MemoryCalls, NewRecord, Query, Source, TABLE_RECORD,
    WriteContext, Writer, WriterClass,
};
use core_rows::replica::CopyState;
use core_rows::scope::{Moment, Place, ScopeValue, Sight, Window};
use core_rows::store::{Batch, Change, Draft, KindDecl, ReaderRule, RowKey, Shape, Stamp, View};
use core_store::{Store, WriteHandle};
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

    fn view(&self, window: Window) -> NarrowedView {
        let read = ReadState {
            snapshot: self.store.snapshot(),
            folded: Folded::empty(),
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
        };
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
        let kind = self.tables.kinds.get(&kind).unwrap();
        let cx = WriteContext {
            writer: Writer {
                id: id("author"),
                class: WriterClass::Human,
            },
            at: Moment(at),
        };
        let new = NewRecord {
            place: place(),
            text: text.into(),
            fields: Default::default(),
            source: Source::UserStated,
            level: 0,
            written_from: vec![],
            origin: at.to_string().into_bytes(),
        };
        let (rid, batch) = core_memory::put_record(&self.store.snapshot(), kind, &cx, new).unwrap();
        self.apply(at, batch);
        RowKey::by_id(TABLE_RECORD, rid.0)
    }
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
fn window_and_unreadable_lineage_do_not_change_the_visible_score() {
    let (mut v, row, baseline) = sample();
    let window = Window {
        from: Some(Moment(20)),
        until: None,
    };
    assert_eq!(check(&v.view(window), 2, 1), baseline);
    let key = core_memory::lineage_key(&row);
    let bad = Draft::new(key, KIND_LINEAGE, place(), vec![0xff]);
    v.apply(50, Batch::new().put(bad));
    assert_eq!(check(&v.view(Window::ALWAYS), 2, 1), baseline);
}

#[test]
fn kind_turning_holders_removes_a_posting_from_both_counts() {
    let (mut v, _, baseline) = sample();
    v.tables = tables(true);
    v.writer.set_kinds(&v.tables.kinds).unwrap();
    assert_eq!(check(&v.view(Window::ALWAYS), 2, 1), baseline);
}

#[test]
fn a_later_holders_list_moves_words_in_its_own_commit() {
    let (mut v, row, baseline) = sample();
    let before = v.view(Window::ALWAYS);
    let key = core_memory::holders_key(&row);
    let list = Holders::of_writer(id("author"));
    let draft = Draft::of(key.clone(), KIND_HOLDERS, place(), &list);
    v.apply(50, Batch::new().put(draft));
    assert_eq!(check(&v.view(Window::ALWAYS), 2, 1), baseline);
    let old = check(&before, 3, 2);
    v.apply(60, Batch::new().delete(key));
    assert_eq!(check(&v.view(Window::ALWAYS), 3, 2), old);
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

#[test]
fn the_walk_breaks_impact_ties_by_time_and_stops_at_the_cut() {
    let mut v = Vault::new();
    for n in 1..16 {
        v.put(NOTE, n, "alder tree");
    }
    let newest = v.put(NOTE, 16, "alder tree");
    let view = v.view(Window::ALWAYS);
    let query = Query {
        words: Some("alder".into()),
        ..Query::default()
    };
    let mut hits = Vec::new();
    view.memory().search_each(&view, &query, &mut |found| {
        hits.push(found.hit.row);
        false
    });
    assert_eq!(hits, [newest]);
    let served = view.served();
    let judged = served.iter().filter(|r| r.key.table == ix::TABLE_POSTING);
    assert_eq!(judged.count(), 1);
}
