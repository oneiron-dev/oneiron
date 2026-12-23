//! Memory's third pass: what the notions above Memory asked for, through a store in memory, as the
//! Gate would apply the batches. The arriving marks are made by hand, as another machine's
//! Replica would send them; step 3's first proof (1.19) is shown on ONE store here.

use core_base::fingerprint::{Id, Purpose};
use core_rows::memory::Query;
use core_memory::index::{self, Embedder, VectorFill};
use core_rows::memory::{TABLE_CLAIM, TABLE_RECORD};
use core_memory::shapes::{KIND_CLAIM, KIND_EDGE, KIND_ERASE_MARK, KIND_RECORD, TABLE_ARCHIVED, TABLE_DOCUMENT, TABLE_EDGE, TABLE_MARK};
use core_memory::words as w;
use core_memory::*;
use core_base::register::{Name, Register, RegisterBuilder};
use core_rows::scope::{Axis, Moment, Place, Window};
use core_scope::{ScopeValue, Sight};
use core_rows::store::{Batch, Change, DocumentForm, KindDecl, Op, Row, RowKey, Shape, Stamp, View};
use core_store::{Snapshot, Store, WriteHandle};
use std::collections::BTreeSet;

const P: Purpose = Purpose::new("test.memory.third");
fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}

struct Vault {
    store: Store,
    handle: WriteHandle,
}

fn stamp(at: Moment) -> Stamp {
    Stamp { who: id("alder"), when: at, basis: id("act"), machine: id("this") }
}

impl Vault {
    fn new() -> Vault {
        let (store, handle) = Store::open_in_memory();
        Vault { store, handle }
    }
    fn view(&self) -> Snapshot {
        self.store.snapshot()
    }
    fn apply(&mut self, cx: &WriteContext, batch: Batch) {
        self.handle.apply(Change::from_batch(batch, &stamp(cx.at))).expect("the batch applies");
    }
    /// The batch and, landed as Replica lands them (with the sender's stamp), the carried rows.
    fn land(&mut self, at: u64, batch: Batch, carried: Vec<(RowKey, Row)>) {
        let mut change = Change::from_batch(batch, &stamp(Moment(at)));
        change.ops.extend(carried.into_iter().map(|(key, row)| Op::Put { key, row }));
        self.handle.apply(change).expect("the arrival applies");
    }
    /// The Gate's `tick` for the index: every vector filled, every owed entry made.
    fn tick(&mut self, at: u64) {
        for m in self.store.markers(&index::WORK_VECTOR) {
            let mut change = match index::vector_fill(&self.view(), &m.key, &Letters) {
                VectorFill::Filled(b) => Change::from_batch(b, &stamp(Moment(at))),
                VectorFill::NothingOwed => Change::default(),
                VectorFill::NoAnswer => continue,
            };
            change.ops.push(Op::Clear { work: m.work.clone(), key: m.key.clone(), token: m.token });
            self.handle.apply(change).expect("a fill applies");
        }
    }
}

/// A test embedder: counts of the letters a to e, and a little for every other character.
struct Letters;
impl Embedder for Letters {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        let mut v = vec![0f32; 6];
        for c in text.chars() {
            match c {
                'a'..='e' => v[(c as u8 - b'a') as usize] += 1.0,
                _ => v[5] += 0.1,
            }
        }
        Some(v)
    }
}

fn whole() -> Place {
    Place::whole_world(id("world"))
}
fn project(name: &str) -> Place {
    Place { project: Axis::One(id(name)), ..whole() }
}
fn human(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("alder"), class: WriterClass::Human }, at: Moment(at) }
}
fn agent(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("dreamer"), class: WriterClass::Agent }, at: Moment(at) }
}
fn core(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("this"), class: WriterClass::Core }, at: Moment(at) }
}
fn machine(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("this"), class: WriterClass::Machine }, at: Moment(at) }
}
fn sight(place: Place, from: Option<u64>, until: Option<u64>) -> Sight {
    Sight { place, window: Window { from: from.map(Moment), until: until.map(Moment) }, floor: 9 }
}
fn reader(sights: Vec<Sight>) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights }
}
fn sees(places: &[Place]) -> ScopeValue {
    reader(places.iter().map(|p| sight(*p, None, None)).collect())
}
fn kind(name: Name) -> KindDecl {
    kinds().into_iter().find(|k| k.name == name).expect("a kind of Memory")
}
fn note_kind() -> KindDecl {
    let mut k = KindDecl::new(Name::new("test.note"), TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    k.indexed.words = true;
    k
}
fn register() -> Register<KindDecl> {
    let mut b = RegisterBuilder::new("kind");
    for k in kinds().into_iter().chain([note_kind()]) {
        b.declare(&Name::new("memory"), k.name.clone(), k).expect("a kind declared once");
    }
    b.close()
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
    v.apply(cx, b);
    record_key(rid)
}
fn entity(v: &mut Vault, cx: &WriteContext, place: Place, label: &str) -> EntityId {
    let eid = entity_id(&note_kind().name, format!("act-1/{label}").as_bytes());
    let b = put_entity(&v.view(), &note_kind(), cx, eid, place, &EntityBody::new(note_kind().name, label), &[]).unwrap();
    v.apply(cx, b);
    eid
}
fn new_claim(subject: EntityId, predicate: &'static str, value: &str, origin: &str) -> NewClaim {
    NewClaim {
        subject,
        predicate: Name::new(predicate),
        value: value.into(),
        holds: Window::ALWAYS,
        place: whole(),
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: 0,
        written_from: Vec::new(),
        origin: origin.as_bytes().to_vec(),
    }
}
fn claim(v: &mut Vault, cx: &WriteContext, new: NewClaim) -> RowKey {
    let subject = new.subject;
    let (cid, b) = state_claim(&v.view(), &kind(KIND_CLAIM), cx, new).expect("the claim is stated");
    v.apply(cx, b);
    claim_key(subject, cid)
}
fn edit(v: &mut Vault, cx: &WriteContext, e: EntityId, text: &str) -> RowKey {
    let number = v.view().scan(&TABLE_DOCUMENT, &e.0.to_stored()).len() as u64;
    let change = DocumentChange { offset: 0, remove: 0, insert: text.into(), source: Source::UserStated, written_from: vec![] };
    let b = edit_document(&v.view(), &note_kind(), cx, e, change).unwrap();
    v.apply(cx, b);
    document_key(e, number, cx.writer.id)
}
fn edge(v: &mut Vault, cx: &WriteContext, from: EntityId, to: EntityId) -> RowKey {
    let new = NewEdge { from, to, relation: Name::new("test.knows"), weight: 1.0, place: whole(), level: 0, written_from: vec![] };
    let b = put_edge(&v.view(), &kind(KIND_EDGE), cx, new).unwrap();
    v.apply(cx, b);
    edge_key(from, to, &Name::new("test.knows"))
}
fn words_query(text: &str, limit: usize) -> Query {
    Query { words: Some(text.to_string()), limit, ..Query::default() }
}
fn index_is_empty(view: &Snapshot) -> bool {
    index::INDEX_TABLES.iter().all(|t| view.scan(t, b"").is_empty())
}
fn index_rows(view: &Snapshot) -> Vec<(Name, Vec<u8>, Vec<u8>)> {
    index::INDEX_TABLES.iter().flat_map(|t| view.scan(t, b"").into_iter().map(move |(k, r)| (t.clone(), k, r.body))).collect()
}

/// An erase mark as another machine's Replica sends it: its key, and the row with the sender's stamp.
fn arriving_erase(marked: &RowKey, case: &RowKey, stage: PresenceState, detail: Option<EraseCase>, at: u64) -> (RowKey, Row) {
    let mark = Mark::Erased { at: Moment(at), case: case.clone(), stage, detail, kind: None };
    arriving(marked, KIND_ERASE_MARK, &mark, at)
}
fn arriving(marked: &RowKey, kind: Name, mark: &Mark, at: u64) -> (RowKey, Row) {
    let sender = Stamp { who: id("a"), when: Moment(at), basis: id("a-act"), machine: id("a") };
    let row = Row { kind, place: Place::whole_world(id("world")), stamp: sender, body: core_memory::stored::bytes(mark), readers: None };
    (mark_key_of(marked), row)
}

// ---------------------------------------------------------------------------------------------
// Item 1: an erase that arrives is Memory's move (step 3's first proof, on one store)
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// Item 2: who writes
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// Item 3: what a level is; the keys both ways
// ---------------------------------------------------------------------------------------------

#[test]
fn every_side_key_and_marker_key_reads_back_to_its_row_and_fails_closed() {
    let mut v = Vault::new();
    let e = entity(&mut v, &human(10), whole(), "Alder");
    let f = entity(&mut v, &human(11), whole(), "Birch");
    let r = record(&mut v, &human(12), whole(), "x", vec![], "act-12/1");
    let c = claim(&mut v, &human(13), new_claim(e, "test.lives_in", "Kyoto", "act-13/1"));
    let x = edit(&mut v, &human(14), e, "notes");
    let g = edge(&mut v, &human(15), e, f);
    for row in [&r, &entity_key(e), &c, &x, &g] {
        assert_eq!(row_of_mark_key(&mark_key_of(row)).as_ref(), Some(row));
        assert_eq!(row_of_lineage_key(&lineage_key(row)).as_ref(), Some(row));
        assert_eq!(row_of_archive_key(&archive_key_of(row)).as_ref(), Some(row));
        for side in [mark_key_of(row), lineage_key(row), archive_key_of(row)] {
            assert_eq!(row_of_side_key(&side).as_ref(), Some(row));
        }
        assert_eq!(row_of_erase_marker(&erase_marker_key(row)).as_ref(), Some(row));
        assert_eq!(row_of_mark_key(row), None, "a content row is no side row");
        assert_eq!(row_of_mark_key(&lineage_key(row)), None, "a lineage key is no mark key");
        assert_eq!(row_of_mark_key(&RowKey::new(TABLE_ARCHIVED, mark_key_of(row).key)), None, "a mark is read only in the mark table");
    }
    let mut torn = mark_key_of(&r);
    torn.key.push(0);
    assert_eq!(row_of_mark_key(&torn), None, "a key with a byte more fails closed");
    assert_eq!(row_of_erase_marker(b"not a row"), None);
    assert_eq!(document_key_parts(&x), Some((e, 0, id("alder"))));
    assert_eq!(entity_of_document_key(&x), Some(e));
    assert_eq!(entities_of_part(&c), vec![e]);
    assert_eq!(entities_of_part(&x), vec![e]);
    assert_eq!(entities_of_part(&g), vec![e, f]);
    assert!(entities_of_part(&r).is_empty() && entities_of_part(&entity_key(e)).is_empty());
    assert!(entities_of_part(&RowKey::new(TABLE_MARK, c.key.clone())).is_empty());
}

// ---------------------------------------------------------------------------------------------
// Item 4: many arrived rows indexed in one batch
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// Item 5: the erase's life to its end, by the steps alone
// ---------------------------------------------------------------------------------------------

/// What one pass of the Gate's `tick` over the erase's markers did.
#[derive(Default)]
struct Ticked {
    waits: Vec<(Name, Needs)>,
    retired: Vec<RowKey>,
    confirms: usize,
    compactions: usize,
}

/// The Gate's `tick` for the erase, knowing nothing of Memory's inside: each marker's step, its
/// need met, its batch committed with the marker cleared when done.
fn tick_erase(v: &mut Vault, at: u64, facts: &HolderFacts) -> Ticked {
    let mut out = Ticked::default();
    for work in [w::WORK_ERASE_PURGE, w::WORK_ERASE_SWEEP, w::WORK_ERASE_SWEEP_ARRIVED, w::WORK_ERASE_CARRY] {
        for m in v.store.markers(&work) {
            let view = v.view();
            let step = if work == w::WORK_ERASE_PURGE {
                purge_step(&view, &core(at), &m)
            } else if work == w::WORK_ERASE_CARRY {
                carry_step(&view, &core(at), &m, facts)
            } else {
                sweep_step(&view, &core(at), &m)
            }
            .expect("a step of the erase");
            match step.needs {
                Needs::Nothing => {}
                Needs::StoreImageThrough(seq) => {
                    assert!(v.handle.compact().expect("the store compacts").seq >= seq);
                    out.compactions += 1;
                }
                other => {
                    out.waits.push((work.clone(), other));
                    continue;
                }
            }
            let mut change = Change::from_batch(step.batch, &stamp(Moment(at)));
            if step.done {
                change.ops.push(Op::Clear { work: m.work.clone(), key: m.key.clone(), token: m.token });
            }
            v.handle.apply(change).expect("the step lands");
            out.retired.extend(step.retire);
            out.confirms += usize::from(step.confirm_here);
        }
    }
    out
}

fn no_marker_of_the_erase(v: &Vault) -> bool {
    [w::WORK_ERASE_PURGE, w::WORK_ERASE_SWEEP, w::WORK_ERASE_SWEEP_ARRIVED, w::WORK_ERASE_CARRY].iter().all(|wk| v.store.markers(wk).is_empty())
}

#[test]
fn me_6_an_erase_waits_for_every_holder_and_closes_only_when_the_silent_one_was_removed() {
    let mut v = Vault::new();
    let (this, m2, m3) = (id("this"), id("m2"), id("m3"));
    let r = record(&mut v, &human(10), whole(), "the memo", vec![], "act-10/1");
    let (_, b) = erase_begin(&v.view(), &human(20), &r).unwrap();
    v.apply(&human(20), b);
    // The carry step before the sweep waits for it; before the purge, for the purge.
    let purge_marker = v.store.markers(&w::WORK_ERASE_PURGE).pop().unwrap();
    let step = purge_step(&v.view(), &core(21), &purge_marker).unwrap();
    let mut change = Change::from_batch(step.batch, &stamp(Moment(21)));
    change.ops.push(Op::Clear { work: purge_marker.work, key: purge_marker.key, token: purge_marker.token });
    v.handle.apply(change).unwrap();
    let carry = v.store.markers(&w::WORK_ERASE_CARRY).pop().unwrap();
    assert_eq!(carry_step(&v.view(), &core(22), &carry, &HolderFacts::default()).unwrap().needs, Needs::Sweep);

    let unknown = HolderFacts::default();
    let t = tick_erase(&mut v, 30, &unknown);
    assert_eq!(t.waits, vec![(w::WORK_ERASE_CARRY, Needs::Confirmations)], "who held the bytes is not known: never complete");
    let held_by = BTreeSet::from([this, m2, m3]);
    let facts = HolderFacts { held_by: held_by.clone(), confirmed: BTreeSet::from([this, m2]), removed: BTreeSet::new() };
    for at in [40, 41, 42] {
        tick_erase(&mut v, at, &facts);
    }
    let p = erase_progress(&v.view(), &r).unwrap();
    assert_eq!((p.complete, p.confirmed), (false, BTreeSet::from([this, m2])), "two of three: complete on this machine only");
    assert_eq!(tick_erase(&mut v, 43, &facts).waits, vec![(w::WORK_ERASE_CARRY, Needs::Confirmations)]);
    let removed = HolderFacts { removed: BTreeSet::from([m3]), ..facts };
    tick_erase(&mut v, 50, &removed);
    let p = erase_progress(&v.view(), &r).unwrap();
    assert_eq!((p.stage, p.complete, p.never_confirmed), (PresenceState::ErasedClosedWithRemovedMachine, true, BTreeSet::from([m3])));
    assert!(no_marker_of_the_erase(&v));
}

// ---------------------------------------------------------------------------------------------
// Item 6: the read door for a body behind a narrowed view
// ---------------------------------------------------------------------------------------------

/// What a test view gives of the index.
#[derive(Clone, Copy, PartialEq)]
enum IndexRows {
    /// By Memory's rule for each entry (`index::entry_admitted`).
    ByEntry,
    /// None, as G3's view gives a pack's body (gate-g3-27).
    Withheld,
    /// Every one.
    All,
}

/// A view narrowed for one reader by Memory's own rules, as G3's view narrows a pack's body: a
/// content row where `read_row` shows it, an edit where `read_document` shows its document, a side
/// row where the row it is about is given, the index by `index`, nothing else.
struct Narrowed<'a> {
    base: &'a Snapshot,
    scope: ScopeValue,
    index: IndexRows,
}

impl Narrowed<'_> {
    fn gives(&self, key: &RowKey, row: &Row) -> bool {
        let t = &key.table;
        if t.is_under(&index::INDEX_PREFIX) {
            return match self.index {
                IndexRows::ByEntry => index::entry_admitted(&self.scope, key, row),
                IndexRows::Withheld => false,
                IndexRows::All => true,
            };
        }
        if [TABLE_RECORD, TABLE_ENTITY, TABLE_CLAIM, TABLE_EDGE].contains(t) {
            return read_row(self.base, &self.scope, key).is_some();
        }
        if *t == TABLE_DOCUMENT {
            return entity_of_document_key(key).is_some_and(|e| read_document(self.base, &self.scope, e).is_some());
        }
        row_of_side_key(key).is_some_and(|about| self.base.get(&about).is_some_and(|r| self.gives(&about, &r)))
    }
}

impl View for Narrowed<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.base.get(key).filter(|row| self.gives(key, row))
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.base.scan(table, prefix).into_iter().filter(|(k, row)| self.gives(&RowKey::new(table.clone(), k.clone()), row)).collect()
    }
    fn seq(&self) -> u64 {
        self.base.seq()
    }
}

/// Visible rows in a, a source in b, a row in a derived from it, rows written over a span of
/// moments (so a window cuts a partition), an entity with a document and edges, a sealed row.
fn search_vault() -> (Vault, RowKey, RowKey) {
    let mut v = Vault::new();
    let (a, b) = (project("a"), project("b"));
    record(&mut v, &human(10), a, "the river runs north past the mill", vec![], "act-10/1");
    record(&mut v, &human(11), a, "river mill road", vec![], "act-11/1");
    record(&mut v, &human(12), a, "a quiet road by the mill", vec![], "act-12/1");
    let s = record(&mut v, &human(13), b, "notes from the mill in b", vec![], "act-13/1");
    let d = record(&mut v, &agent(20), a, "river river mill north mill", vec![s.clone()], "act-20/1");
    let e = entity(&mut v, &human(21), a, "Alder");
    let f = entity(&mut v, &human(22), a, "Birch");
    edit(&mut v, &human(23), e, "river notes of alder");
    edge(&mut v, &human(24), e, f);
    claim(&mut v, &human(25), new_claim(e, "test.lives_in", "by the river mill", "act-25/1"));
    let red = record(&mut v, &human(26), a, "call the mill at 555", vec![], "act-26/1");
    record(&mut v, &agent(27), a, "the mill number is 555", vec![red.clone()], "act-27/1");
    let x = redact(&v.view(), &kind(KIND_RECORD), &human(28), &red, "call the mill".into()).unwrap();
    v.apply(&human(28), x);
    v.tick(30);
    (v, d, entity_key(e))
}

fn readers() -> Vec<ScopeValue> {
    let (a, b) = (project("a"), project("b"));
    vec![
        sees(&[a]),
        sees(&[a, b]),
        reader(vec![sight(whole(), Some(12), None)]),
        reader(vec![sight(a, None, Some(22)), sight(b, Some(15), None)]),
        reader(vec![sight(a, None, None), sight(b, Some(15), None)]),
    ]
}

#[test]
fn a_body_behind_a_view_narrowed_by_entry_searches_exactly_as_the_scoped_search_without_a_scope_value() {
    let (v, _, ek) = search_vault();
    let base = v.view();
    let query = Query { words: Some("river mill north".into()), vector: Letters.embed("river mill"), limit: 10, ..Query::default() };
    let mut hits_seen = 0;
    for scope in readers() {
        let view = Narrowed { base: &base, scope: scope.clone(), index: IndexRows::ByEntry };
        for limit in [0, 1, 2, 10] {
            let cut = Query { limit, ..query.clone() };
            let narrowed = core_memory::narrowed::plain_search(&view, &cut);
            assert_eq!(narrowed, plain_search(&base, &scope, &cut), "hits, scores and the cut, bit for bit");
            hits_seen += narrowed.len();
        }
        assert_eq!(index::search_narrowed(&view, &query), index::search(&base, &scope, &query));
        assert_eq!(core_memory::narrowed::graph_walk(&view, &[Id::from_stored(&ek.key).unwrap()], 8), index::graph_walk(&base, &scope, &[Id::from_stored(&ek.key).unwrap()], 8));
        for table in [TABLE_RECORD, TABLE_ENTITY, TABLE_CLAIM, TABLE_EDGE] {
            let filter = Filter::default();
            assert_eq!(core_memory::narrowed::read_rows(&view, &table, &filter, 2), read_rows(&base, &scope, &table, &filter, 2));
            assert_eq!(core_memory::narrowed::count_rows(&view, &table, &filter), count_rows(&base, &scope, &table, &filter));
        }
        let e = EntityId(Id::from_stored(&ek.key).unwrap());
        assert_eq!(core_memory::narrowed::claims_about(&view, e), claims_about(&base, &scope, e));
        // A document the view withholds reads as an entity with no document.
        let (narrowed, scoped) = (core_memory::narrowed::read_document(&view, e), read_document(&base, &scope, e));
        assert!(narrowed == scoped || (scoped.is_none() && narrowed.as_deref() == Some("")));
    }
    assert!(hits_seen > 20, "the readers find something");
}

#[test]
fn a_view_that_withholds_the_index_finds_nothing_and_one_that_gives_all_of_it_moves_the_scores() {
    let (v, d, _) = search_vault();
    let base = v.view();
    let scope = sees(&[project("a")]);
    let query = words_query("river mill north", 10);
    let withheld = Narrowed { base: &base, scope: scope.clone(), index: IndexRows::Withheld };
    assert!(core_memory::narrowed::plain_search(&withheld, &query).is_empty(), "G3 as built: no search for a pack's body");
    let all = Narrowed { base: &base, scope: scope.clone(), index: IndexRows::All };
    let leaky = core_memory::narrowed::plain_search(&all, &query);
    let exact = plain_search(&base, &scope, &query);
    assert!(leaky.iter().all(|f| read_row(&base, &scope, &f.hit.row).is_some()) && !leaky.iter().any(|f| f.hit.row == d), "no hidden row is returned");
    let rows = |found: &[Found]| found.iter().map(|f| f.hit.row.clone()).collect::<BTreeSet<_>>();
    assert_eq!(rows(&leaky), rows(&exact));
    assert_ne!(leaky, exact, "but the hidden derived row counts in every word's frequency and moves every score (#9980)");
}

// ---------------------------------------------------------------------------------------------
// One list per sort, after the third pass
// ---------------------------------------------------------------------------------------------
