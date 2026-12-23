//! Memory's fourth pass: two faults of `erase_arrived` mended (Replica's third pass), the move for
//! a redaction that arrives (replica-23), and no shared count row in the index (gate-j7c-1). Through
//! a store in memory, as the Gate would apply the batches; arriving marks are made by hand, as
//! another machine's Replica would send them.

use core_base::fingerprint::{Id, Purpose};
use core_rows::memory::Query;
use core_memory::index::{self};
use core_rows::memory::{TABLE_CLAIM, TABLE_RECORD};
use core_memory::shapes::{KIND_ERASE_MARK, KIND_RECORD, TABLE_ARCHIVED, TABLE_DOCUMENT, TABLE_EDGE, TABLE_ERASE_SWEPT, TABLE_LINEAGE, TABLE_MARK, KIND_REDACTION_MARK};
use core_memory::*;
use core_base::register::Name;
use core_rows::scope::{Axis, Moment, Place, Window};
use core_scope::{ScopeValue, Sight};
use core_rows::store::{Batch, Change, DocumentForm, KindDecl, Op, Row, RowKey, Shape, Stamp, View};
use core_store::{Snapshot, Store, WriteHandle};

const P: Purpose = Purpose::new("test.memory.fourth");
fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}

struct Vault {
    store: Store,
    handle: WriteHandle,
}

fn stamp(at: Moment) -> Stamp {
    Stamp { who: id("writer-a"), when: at, basis: id("act"), machine: id("this") }
}

impl Vault {
    fn new() -> Vault {
        let (store, handle) = Store::open_in_memory();
        Vault { store, handle }
    }
    fn view(&self) -> Snapshot {
        self.store.snapshot()
    }
    fn apply(&mut self, at: u64, batch: Batch) {
        self.handle.apply(Change::from_batch(batch, &stamp(Moment(at)))).expect("the batch applies");
    }
    /// The batch and, landed as Replica lands them (with the sender's stamp), the carried rows.
    fn land(&mut self, at: u64, batch: Batch, carried: Vec<(RowKey, Row)>) {
        let mut change = Change::from_batch(batch, &stamp(Moment(at)));
        change.ops.extend(carried.into_iter().map(|(key, row)| Op::Put { key, row }));
        self.handle.apply(change).expect("the arrival applies");
    }
}

/// Every table Memory writes, its side tables and its index included.
fn tables() -> Vec<Name> {
    let mut t = vec![TABLE_RECORD, TABLE_ENTITY, TABLE_CLAIM, TABLE_DOCUMENT, TABLE_EDGE, TABLE_LINEAGE, TABLE_MARK, TABLE_ARCHIVED, TABLE_ERASE_SWEPT];
    t.extend(index::INDEX_TABLES.iter().cloned());
    t
}

fn whole() -> Place {
    Place::whole_world(id("world"))
}
fn project(name: &str) -> Place {
    Place { project: Axis::One(id(name)), ..whole() }
}
fn human(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("writer-a"), class: WriterClass::Human }, at: Moment(at) }
}
fn agent(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("dreamer"), class: WriterClass::Agent }, at: Moment(at) }
}
fn kind(name: Name) -> KindDecl {
    kinds().into_iter().find(|k| k.name == name).expect("a kind of Memory")
}
fn note_kind() -> KindDecl {
    let mut k = KindDecl::new(Name::new("test.note"), TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    k.indexed.words = true;
    k
}
fn record(v: &mut Vault, cx: &WriteContext, place: Place, text: &str, from: Vec<RowKey>, origin: &str) -> RowKey {
    let new = NewRecord {
        place,
        text: text.into(),
        fields: Default::default(),
        source: Source::Observed,
        level: 0,
        written_from: from,
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    };
    let (rid, b) = put_record(&v.view(), &kind(KIND_RECORD), cx, new).expect("the record is put");
    v.apply(cx.at.0, b);
    record_key(rid)
}
fn entity(v: &mut Vault, at: u64, label: &str) -> EntityId {
    let eid = entity_id(&note_kind().name, format!("act-1/{label}").as_bytes());
    let b = put_entity(&v.view(), &note_kind(), &human(at), eid, whole(), &EntityBody::new(note_kind().name, label), &[]).unwrap();
    v.apply(at, b);
    eid
}
fn arriving(marked: &RowKey, kind: Name, mark: &Mark, at: u64) -> (RowKey, Row) {
    let sender = Stamp { who: id("a"), when: Moment(at), basis: id("a-act"), machine: id("a") };
    let row = Row { kind, place: whole(), stamp: sender, body: core_memory::stored::bytes(mark), readers: None };
    (mark_key_of(marked), row)
}
fn arriving_erase(marked: &RowKey, case: &RowKey, detail: Option<Vec<&RowKey>>, at: u64) -> (RowKey, Row) {
    let detail = detail.map(|reach| EraseCase { reach: reach.into_iter().cloned().collect(), ..EraseCase::default() });
    let mark = Mark::Erased { at: Moment(at), case: case.clone(), stage: PresenceState::ErasedSweepOwed, detail, kind: None };
    arriving(marked, KIND_ERASE_MARK, &mark, at)
}
fn words_query(text: &str) -> Query {
    Query { words: Some(text.to_string()), limit: 20, ..Query::default() }
}
fn sees_all() -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor: 9 }] }
}

// ---------------------------------------------------------------------------------------------
// Item 1 (a): a repeat of an arriving erase changes nothing (RP-2)
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// Item 1 (b): two erases whose reaches overlap each keep their own case, in either order
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// Item 2: a redaction that arrives (replica-23; R5; ME-13)
// ---------------------------------------------------------------------------------------------

// A locally derived summary must not keep unredacted words after the source redaction arrives.
#[test]
fn a_redaction_that_arrives_seals_what_was_derived_here() {
    use std::collections::BTreeSet;
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "the memo of alder", vec![], "act-10/1");
    let d = record(&mut v, &agent(11), whole(), "a summary quoting alder", vec![r.clone()], "act-11/1");
    let d2 = record(&mut v, &agent(12), whole(), "a digest quoting alder again", vec![d.clone()], "act-12/1");
    let (mk, mrow) = arriving(&r, KIND_REDACTION_MARK, &Mark::Redacted { at: Moment(20) }, 20);
    let a = redaction_arrived(&v.view(), &mk, &mrow, MarkLanding::InBatch).unwrap();
    assert_eq!(a.sealed.iter().collect::<BTreeSet<_>>(), BTreeSet::from([&d, &d2]), "derived here is sealed by the arrival, at any depth");
    v.apply(21, a.batch);
    let view = v.view();
    for k in [&d, &d2] {
        assert_eq!(presence(&view, k), Some(PresenceState::Sealed), "sealed in the commit that lands the redaction");
        assert!(read_row(&view, &sees_all(), k).is_none(), "read by no one: {k:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// Item 3: no shared count row (gate-j7c-1)
// ---------------------------------------------------------------------------------------------

/// A view narrowed for one writer as the Gate's view narrows a pack's body: an index row is given
/// only by `index::entry_admitted`. Memory's other rows pass (a record's put reads only its own
/// key, its mark and its sources, none of them here hidden from the writer).
struct Narrowed<'a> {
    inner: &'a Snapshot,
    scope: ScopeValue,
}
impl Narrowed<'_> {
    fn gives(&self, key: &RowKey, row: &Row) -> bool {
        !key.table.is_under(&index::INDEX_PREFIX) || index::entry_admitted(&self.scope, key, row)
    }
}
impl View for Narrowed<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.inner.get(key).filter(|r| self.gives(key, r))
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.inner.scan(table, prefix).into_iter().filter(|(k, r)| self.gives(&RowKey::new(table.clone(), k.clone()), r)).collect()
    }
    fn seq(&self) -> u64 {
        self.inner.seq()
    }
}

fn writer(name: &str, from: u64) -> (WriteContext, ScopeValue) {
    let cx = WriteContext { writer: Writer { id: id(name), class: WriterClass::Human }, at: Moment(100) };
    let scope = ScopeValue { reader: id(name), at: Moment(100), sights: vec![Sight { place: project("p"), window: Window { from: Some(Moment(from)), until: None }, floor: 9 }] };
    (cx, scope)
}

// ---------------------------------------------------------------------------------------------
// The core wave: the sealed reader scope (card T13), the sealed band and unproved sources (the
// ruling "a sealed row is sealed from everyone else, and the Owner opens it"), gate G1's property
// ---------------------------------------------------------------------------------------------

fn for_reader(reader: &ReaderScope) -> narrowed::ScopedMemory<'static> {
    narrowed::ScopedMemory::for_reader(reader.clone())
}

// ---------------------------------------------------------------------------------------------
// Item 1 (a): a repeat of an arriving erase changes nothing (RP-2)
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// Item 1 (b): two erases whose reaches overlap each keep their own case, in either order
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// Item 2: a redaction that arrives (replica-23; R5; ME-13)
// ---------------------------------------------------------------------------------------------

fn arriving_redaction(marked: &RowKey, at: u64) -> (RowKey, Row) {
    arriving(marked, core_memory::shapes::KIND_REDACTION_MARK, &Mark::Redacted { at: Moment(at) }, at)
}

// Guards against an erased or deleted row returning when a weaker mark replaces its mark.
#[test]
fn an_arriving_redaction_never_weakens_a_delete_or_erase_mark() {
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "the memo", vec![], "act-10/1");
    let b = delete(&v.view(), &human(12), &r, DeleteCause::Asked).unwrap();
    v.apply(12, b);
    assert!(matches!(mark_of(&v.view(), &r), Some(Mark::Deleted { .. })), "the delete mark stands first");
    let (mk, mrow) = arriving_redaction(&r, 20);
    let a = redaction_arrived(&v.view(), &mk, &mrow, MarkLanding::InBatch).unwrap();
    v.apply(21, a.batch);
    assert!(matches!(mark_of(&v.view(), &r), Some(Mark::Deleted { .. })), "a redaction never weakens a delete");

    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "the memo", vec![], "act-10/1");
    let (_, b) = erase_taken(&v.view(), &human(12), &r).unwrap();
    v.apply(12, b);
    assert!(matches!(mark_of(&v.view(), &r), Some(Mark::Erased { .. })), "the erase mark stands first");
    let (mk, mrow) = arriving_redaction(&r, 20);
    let a = redaction_arrived(&v.view(), &mk, &mrow, MarkLanding::InBatch).unwrap();
    v.apply(21, a.batch);
    assert!(matches!(mark_of(&v.view(), &r), Some(Mark::Erased { .. })), "a redaction never weakens an erase");

}
