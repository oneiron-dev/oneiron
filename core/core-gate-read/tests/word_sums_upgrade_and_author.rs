//! Through the Gate's read side over a vault: a declaration-only `pack.accept_upgrade` that turns
//! a kind `Holders` moves its rows' words out of the open facet of the word sums in the moment
//! that accepts it, and each reader's word search stays its narrowed full read. A holders list
//! written after the words is searched the same way as `author`, the writer it names, and as an
//! outsider.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_gate_read::folded::Folded;
use core_gate_read::types::{ReadState, Times};
use core_gate_read::verbs::VerbTable;
use core_gate_read::view::{BodyOf, NarrowedView, Reader};
use core_memory::{index as ix, narrowed};
use core_pack::Tables;
use core_pack_api::{BodyForm, Declaration, Version};
use core_rows::memory::{
    Hit, Holders, KIND_HOLDERS, MemoryCalls, NewRecord, Query, Source, TABLE_HOLDERS, TABLE_RECORD,
    WriteContext, Writer, WriterClass,
};
use core_rows::replica::CopyState;
use core_rows::scope::{Moment, Place, ScopeValue, Sight, Window};
use core_rows::store::{
    Batch, Change, Draft, KindDecl, ReaderRule, Row, RowKey, Shape, Stamp, View,
};
use core_rows::words::TABLE_LINEAGE;
use core_store::{Snapshot, Store, WriteHandle};
use std::sync::Arc;

const NOTES: Name = Name::new("notes");
const NOTE: Name = Name::new("notes.note");
const OTHER: Name = Name::new("notes.other");
const OUTSIDER: &str = "outside";
const AUTHOR: &str = "author";

fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.gate.word_sums_upgrade"), &[s.as_bytes()])
}

fn place() -> Place {
    Place::whole_world(id("a"))
}

fn core() -> Declaration {
    let mut core = core_pack::declaration_part();
    core.kinds.extend(core_memory::kinds());
    core
}

/// The notes pack at `version`: both kinds have their words indexed, `OTHER` is read by `other`.
fn notes(version: Version, other: ReaderRule) -> Declaration {
    let mut notes = Declaration::new(NOTES, version);
    notes.body = BodyForm::Compiled;
    for name in [NOTE, OTHER] {
        let mut kind = KindDecl::new(name.clone(), TABLE_RECORD, Shape::Record);
        kind.indexed.words = true;
        if name == OTHER {
            kind.readers = other;
        }
        notes.kinds.push(kind);
    }
    notes
}

/// What the Gate builds again after a commit that changed the catalogue: the tables of the
/// declaration in force, whose table of kinds it hands the Store.
fn tables_in_force(store: &Store) -> Arc<Tables> {
    let (_, row) = core_pack::read_row(&store.snapshot(), &NOTES)
        .unwrap()
        .unwrap();
    let in_force = row.declaration(&row.choice.pin.hash).unwrap();
    Arc::new(core_pack::put_together(&core(), &[in_force]).unwrap())
}

fn stamp(at: u64) -> Stamp {
    Stamp {
        who: id(AUTHOR),
        when: Moment(at),
        basis: id("receipt"),
        machine: id("machine"),
    }
}

fn scope(reader: &str) -> ScopeValue {
    ScopeValue {
        reader: id(reader),
        at: Moment(100),
        sights: vec![Sight {
            place: place(),
            window: Window::ALWAYS,
            floor: 1,
        }],
    }
}

struct Vault {
    store: Store,
    writer: WriteHandle,
    tables: Arc<Tables>,
}

impl Vault {
    /// A vault with the notes pack 1.0.0 installed, both of its kinds open.
    fn new() -> Self {
        let (store, mut writer) = Store::open_in_memory();
        let first = notes(Version::new(1, 0, 0), ReaderRule::Undeclared);
        let (_, install) =
            core_pack::install_given(&store.snapshot(), &first, false, place()).unwrap();
        writer
            .apply(Change::from_batch(install, &stamp(1)))
            .unwrap();
        let tables = tables_in_force(&store);
        writer.set_kinds(&tables.kinds).unwrap();
        Self {
            store,
            writer,
            tables,
        }
    }

    fn snapshot(&self) -> Snapshot {
        self.store.snapshot()
    }

    /// `pack.accept_upgrade` of the notes pack 1.1.0, whose declaration alone changed: `OTHER` is
    /// read by its holders. Its move writes the catalogue in one commit; after it the Gate builds
    /// the tables again and hands the Store their kinds, which take no commit number.
    fn accept_upgrade(&mut self, at: u64) {
        let changed = notes(Version::new(1, 1, 0), ReaderRule::Holders);
        let (_, batch) = core_pack::accept_declared(&self.snapshot(), &changed, place()).unwrap();
        self.apply(at, batch);
        let accepted = self.snapshot().seq();
        self.tables = tables_in_force(&self.store);
        self.writer.set_kinds(&self.tables.kinds).unwrap();
        assert_eq!(
            self.snapshot().seq(),
            accepted,
            "the kinds are the accepting commit's"
        );
    }

    fn view(&self, reader: &str) -> NarrowedView {
        let read = ReadState {
            snapshot: self.snapshot(),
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
        NarrowedView::new(
            &read,
            BodyOf::Pack(NOTES),
            Reader::Value(scope(reader)),
            vec![],
        )
    }

    fn apply(&mut self, at: u64, batch: Batch) {
        let change = Change::from_batch(batch, &stamp(at));
        self.writer.apply(change).unwrap();
    }

    fn put(&mut self, kind: Name, at: u64, text: &str) -> RowKey {
        let kind = self.tables.kinds.get(&kind).unwrap();
        let cx = WriteContext {
            writer: Writer {
                id: id(AUTHOR),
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
        let (rid, batch) = core_memory::put_record(&self.snapshot(), kind, &cx, new).unwrap();
        self.apply(at, batch);
        RowKey::by_id(TABLE_RECORD, rid.0)
    }

    /// The word tests' sample: two notes, one of them naming "alder", and an `OTHER` record
    /// naming it twice. Gives that note and that record.
    fn sample(&mut self) -> (RowKey, RowKey) {
        let note = self.put(NOTE, 30, "alder tree");
        self.put(NOTE, 40, "cedar");
        let other = self.put(OTHER, 10, "alder alder and more words");
        (note, other)
    }
}

/// One reader's search for "alder" through the Gate: as many documents and postings as given,
/// and the impact walk's hits, each with its score, are the scoped search's for the reader and
/// the narrowed full read's.
fn check(view: &NarrowedView, reader: &str, documents: usize, df: usize) -> Vec<Hit> {
    let query = Query {
        words: Some("alder".into()),
        tables: vec![TABLE_RECORD],
        limit: 20,
        ..Query::default()
    };
    let prefix = ix::partition_key(&TABLE_RECORD, &place(), 0);
    let term = ix::term_id("alder").to_stored();
    assert_eq!(
        view.scan(&ix::TABLE_DOCUMENT, &prefix).len(),
        documents,
        "{reader}"
    );
    assert_eq!(view.scan(&ix::TABLE_POSTING, &term).len(), df, "{reader}");
    assert!(view.whole().word_index().is_some());
    assert!(view.word_index().is_none());
    let full = narrowed::plain_search(view, &query);
    let mut hits = Vec::new();
    view.memory().search_each(view, &query, &mut |found| {
        hits.push(found.hit);
        true
    });
    assert_eq!(hits.len(), df, "{reader}");
    let scoped = ix::search(&view.whole(), &scope(reader), &query);
    assert_eq!(scoped, hits, "{reader}: the scoped hits and scores");
    let full: Vec<Hit> = full.into_iter().map(|found| found.hit).collect();
    assert_eq!(hits, full, "{reader}: the narrowed full read");
    hits
}

fn rows(hits: &[Hit]) -> Vec<RowKey> {
    hits.iter().map(|hit| hit.row.clone()).collect()
}

/// The rows whose posting of "alder" the word sums file in an open facet (held by no one,
/// nothing individual), and in every other facet, with the documents each side counts.
fn filed(base: &Snapshot) -> [(u64, Vec<RowKey>); 2] {
    let index = base
        .word_index()
        .expect("a whole snapshot has its word sums");
    let term = ix::term_id("alder");
    let mut sides: [(u64, Vec<RowKey>); 2] = Default::default();
    for (facet, counts) in index.facets() {
        let side = &mut sides[usize::from(facet.held_by.is_some() || facet.individual)];
        side.0 += counts.corpus().documents;
        let runs = counts.runs(&term).into_iter();
        side.1
            .extend(runs.flat_map(|run| run.rows.map(|(_, row)| row.clone())));
        side.1.sort();
    }
    sides
}

/// Every record, word row and side row of the vault.
fn memory_rows(base: &Snapshot) -> Vec<(Vec<u8>, Row)> {
    let tables = [
        TABLE_RECORD,
        ix::TABLE_DOCUMENT,
        ix::TABLE_POSTING,
        TABLE_HOLDERS,
        TABLE_LINEAGE,
    ];
    tables
        .iter()
        .flat_map(|table| base.scan(table, &[]))
        .collect()
}

#[test]
fn an_accepted_upgrade_to_holders_moves_the_words_out_of_the_open_facet_at_once() {
    let mut v = Vault::new();
    let (note, other) = v.sample();
    let both = {
        let mut both = vec![note.clone(), other.clone()];
        both.sort();
        both
    };
    assert_eq!(filed(&v.snapshot()), [(3, both), (0, vec![])]);
    for reader in [OUTSIDER, AUTHOR] {
        check(&v.view(reader), reader, 3, 2);
    }
    let before = memory_rows(&v.snapshot());

    v.accept_upgrade(50);
    let upgraded = v.snapshot();
    assert_eq!(
        memory_rows(&upgraded),
        before,
        "no record, word row or side row is written"
    );
    // The word sums of the accepting moment itself: the record left the open facet.
    assert_eq!(
        filed(&upgraded),
        [(2, vec![note.clone()]), (1, vec![other.clone()])]
    );
    for reader in [OUTSIDER, AUTHOR] {
        let hits = check(&v.view(reader), reader, 2, 1);
        assert_eq!(rows(&hits), [note.clone()], "{reader}");
    }
}

#[test]
fn a_later_holders_list_is_searched_as_its_author_and_as_an_outsider() {
    let mut v = Vault::new();
    let (note, other) = v.sample();
    let earlier = [OUTSIDER, AUTHOR].map(|r| v.view(r));
    let open = [OUTSIDER, AUTHOR].map(|r| check(&v.view(r), r, 3, 2));
    let key = core_memory::holders_key(&other);
    let list = Holders::of_writer(id(AUTHOR));
    v.apply(
        50,
        Batch::new().put(Draft::of(key.clone(), KIND_HOLDERS, place(), &list)),
    );
    assert_eq!(
        filed(&v.snapshot()),
        [(2, vec![note.clone()]), (1, vec![other.clone()])]
    );
    let outsider = check(&v.view(OUTSIDER), OUTSIDER, 2, 1);
    assert!(
        !rows(&outsider).contains(&other),
        "the outsider is excluded"
    );
    check(&v.view(AUTHOR), AUTHOR, 2, 1);
    // A view of the moment before the list keeps that moment's answers.
    for ((view, reader), hits) in earlier.iter().zip([OUTSIDER, AUTHOR]).zip(&open) {
        assert_eq!(&check(view, reader, 3, 2), hits);
    }
    v.apply(60, Batch::new().delete(key));
    for (reader, hits) in [OUTSIDER, AUTHOR].into_iter().zip(&open) {
        assert_eq!(&check(&v.view(reader), reader, 3, 2), hits);
    }
}
