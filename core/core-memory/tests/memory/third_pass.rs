//! Memory's third pass: what the notions above Memory asked for, through a store in memory, as the
//! Gate would apply the batches. The arriving marks are made by hand, as another machine's
//! Replica would send them; step 3's first proof (1.19) is shown on ONE store here.

use core_base::fingerprint::{Id, Purpose};
use core_rows::memory::Query;
use core_memory::index::{self, Embedder, VectorFill};
use core_rows::memory::{TABLE_CLAIM, TABLE_RECORD};
use core_memory::shapes::{KIND_CLAIM, KIND_EDGE, KIND_ERASE_MARK, KIND_RECORD, TABLE_ARCHIVED, TABLE_DOCUMENT, TABLE_EDGE, TABLE_LINEAGE, TABLE_MARK};
use core_memory::words as w;
use core_memory::*;
use core_base::register::{Name, Register, RegisterBuilder};
use core_rows::scope::{Axis, Moment, Place, Window};
use core_scope::{ScopeValue, Sight};
use core_rows::store::{Batch, Change, DocumentForm, KindDecl, Op, Row, RowKey, Shape, Stamp, View, Want};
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
    let new = NewRecord { place, text: text.into(), fields: Default::default(), source: Source::Observed, level: 0, written_from: from, origin: origin.as_bytes().to_vec() };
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
fn has_entries(view: &Snapshot, key: &RowKey) -> bool {
    view.get(&RowKey::new(index::TABLE_ROW, index::encode_row_key(key))).is_some()
}
fn index_rows(view: &Snapshot) -> Vec<(Name, Vec<u8>, Vec<u8>)> {
    index::INDEX_TABLES.iter().flat_map(|t| view.scan(t, b"").into_iter().map(move |(k, r)| (t.clone(), k, r.body))).collect()
}

/// An erase mark as another machine's Replica sends it: its key, and the row with the sender's stamp.
fn arriving_erase(marked: &RowKey, case: &RowKey, stage: PresenceState, detail: Option<EraseCase>, at: u64) -> (RowKey, Row) {
    let mark = Mark::Erased { at: Moment(at), case: case.clone(), stage, detail, kind: None };
    arriving(marked, KIND_ERASE_MARK, &mark, at)
}
fn arriving_delete(marked: &RowKey, by_retention: bool, at: u64) -> (RowKey, Row) {
    let mark = Mark::Deleted { at: Moment(at), by_retention, parts: Vec::new(), kind: None };
    arriving(marked, core_memory::shapes::KIND_DELETE_MARK, &mark, at)
}
fn arriving(marked: &RowKey, kind: Name, mark: &Mark, at: u64) -> (RowKey, Row) {
    let sender = Stamp { who: id("a"), when: Moment(at), basis: id("a-act"), machine: id("a") };
    let row = Row { kind, place: Place::whole_world(id("world")), stamp: sender, body: core_memory::stored::bytes(mark), readers: None };
    (mark_key_of(marked), row)
}
fn erase_case_of(reach: &[&RowKey]) -> Option<EraseCase> {
    Some(EraseCase { reach: reach.iter().map(|k| (*k).clone()).collect(), ..EraseCase::default() })
}

// ---------------------------------------------------------------------------------------------
// Item 1: an erase that arrives is Memory's move (step 3's first proof, on one store)
// ---------------------------------------------------------------------------------------------

/// ME15 and ME16: an erase that arrives takes the rows derived here, at any depth, in its one commit, with
/// their index entries and vectors; and no late arrival or restore from a backup brings one of them back, a
/// vector included. ME17: the keys of every row reached are named for retiring by the same move.
#[test]
fn first_proof_a_row_derived_here_goes_with_an_erase_that_arrives_and_never_comes_back() {
    let mut b = Vault::new();
    // R came from machine A; D and D2 were derived from it HERE and never sent: A's erase names neither.
    let r = record(&mut b, &human(10), whole(), "the memo from a", vec![], "act-10/1");
    let d = record(&mut b, &agent(11), whole(), "a summary of the memo", vec![r.clone()], "act-11/1");
    let d2 = record(&mut b, &agent(12), whole(), "a summary of the summary", vec![d.clone()], "act-12/1");
    b.tick(13);
    let vector_d = index::vector_key(&index::encode_row_key(&d));
    assert!(b.view().get(&vector_d).is_some(), "D has a vector, which a third machine could send back later");

    let (mk, mrow) = arriving_erase(&r, &r, PresenceState::ErasedSweepOwed, erase_case_of(&[&r]), 20);
    let arrived = erase_arrived(&b.view(), &mk, &mrow, MarkLanding::InBatch).unwrap();
    let reached: BTreeSet<RowKey> = arrived.reach.iter().map(|x| x.key.clone()).collect();
    assert_eq!(reached, BTreeSet::from([r.clone(), d.clone(), d2.clone()]), "this machine's own reach, by lineage at any depth");
    assert!(arrived.reach.iter().any(|x| x.key == d && x.why == Reach::DerivedFrom(r.clone())));
    assert_eq!(arrived.retire.iter().collect::<BTreeSet<_>>(), reached.iter().collect(), "the keys of every row reached are retired");
    b.apply(&core(21), arrived.batch);

    let view = b.view();
    for k in [&r, &d, &d2] {
        assert!(view.get(k).is_none() && lineage_of(&view, k).is_none(), "the bytes and the lineage are gone");
        assert!(matches!(mark_of(&view, k), Some(Mark::Erased { case, .. }) if case == r), "and the mark of the same case stays");
        assert_eq!(presence(&view, k), Some(PresenceState::ErasedSweepOwed));
    }
    assert!(index_is_empty(&view), "every index entry and every count, the vectors included (ME-8)");
    let owed = b.store.markers(&w::WORK_ERASE_SWEEP_ARRIVED);
    assert_eq!((owed.len(), row_of_erase_marker(&owed[0].key)), (1, Some(r.clone())), "the sweep of this machine's carriers is owed");
    for way in [WayIn::Arrival, WayIn::RestoreFromBackup] {
        for late in [&r, &d, &d2, &vector_d] {
            assert_eq!(admit_way_in(&view, late, way).unwrap_err().word, w::ROW_ERASED, "a late {} by {way:?}", late.table);
        }
    }
    // A row derived from R on a third machine and arriving now is sealed (ME-7).
    let carried = Lineage { written_from: BTreeSet::from([r.clone()]), sources: [(r.clone(), SourceMark::Unknown)].into(), ..Lineage::default() };
    assert_eq!(seal_arrival(&view, &carried).sealed, Some(SealCause::SourceErased));
}

#[test]
fn first_proof_parts_written_here_go_with_an_entity_erase_that_arrives_and_late_parts_are_refused() {
    let mut b = Vault::new();
    let e = entity(&mut b, &human(10), whole(), "Alder");
    let f = entity(&mut b, &human(11), whole(), "Birch");
    let c = claim(&mut b, &human(12), new_claim(e, "test.lives_in", "Kyoto", "act-12/1"));
    let x = edit(&mut b, &human(13), e, "notes of alder");
    let g = edge(&mut b, &human(14), e, f);
    assert!(has_entries(&b.view(), &entity_key(e)) && has_entries(&b.view(), &c) && has_entries(&b.view(), &g));

    // A's erase of Alder names Alder alone; the claim, the edit and the edge were written here.
    let ek = entity_key(e);
    let (mk, mrow) = arriving_erase(&ek, &ek, PresenceState::ErasedCompleteOnMachine, erase_case_of(&[&ek]), 20);
    let arrived = erase_arrived(&b.view(), &mk, &mrow, MarkLanding::InBatch).unwrap();
    b.apply(&core(21), arrived.batch);
    let view = b.view();
    for k in [&ek, &c, &x, &g] {
        assert!(view.get(k).is_none() && !has_entries(&view, k), "{} goes, and its entries", k.table);
        assert!(matches!(mark_of(&view, k), Some(Mark::Erased { .. })));
    }
    assert_eq!(presence(&view, &entity_key(f)), Some(PresenceState::Shown), "the other end of the edge stays");
    assert!(has_entries(&view, &entity_key(f)));

    // Parts made on another machine before the erase, never here, so with no mark of their own.
    let late_edit = document_key(e, 7, id("birch"));
    let late_claim = claim_key(e, claim_id(e, &Name::new("test.age"), b"act-99/1"));
    let late_edge = edge_key(f, e, &Name::new("test.knows"));
    for late in [&late_edit, &late_claim, &late_edge] {
        assert!(mark_of(&view, late).is_none());
        for way in [WayIn::Arrival, WayIn::RestoreFromBackup] {
            assert_eq!(admit_way_in(&view, late, way).unwrap_err().word, w::ROW_ERASED, "a late {} by {way:?}", late.table);
        }
    }
    let unrelated = claim_key(f, claim_id(f, &Name::new("test.age"), b"act-99/2"));
    assert!(admit_way_in(&view, &unrelated, WayIn::Arrival).is_ok(), "a part of a row that stands comes in");
}

#[test]
fn me_8_an_erase_that_arrives_takes_every_entry_and_count_out_under_one_upkeep() {
    let mut b = Vault::new();
    let r = record(&mut b, &human(10), whole(), "the source", vec![], "act-10/1");
    record(&mut b, &agent(11), whole(), "first summary", vec![r.clone()], "act-11/1");
    record(&mut b, &agent(12), whole(), "second summary", vec![r.clone()], "act-12/1");
    b.tick(13);
    let derived = index::counts_in(&b.view(), &BTreeSet::new()).into_iter().find(|c| !c.sources.is_empty()).unwrap();
    assert_eq!(derived.documents, 2, "the two derived rows share one count");
    let (mk, mrow) = arriving_erase(&r, &r, PresenceState::ErasedSweepOwed, erase_case_of(&[&r]), 20);
    let arrived = erase_arrived(&b.view(), &mk, &mrow, MarkLanding::InBatch).unwrap();
    b.apply(&core(21), arrived.batch);
    assert!(index_is_empty(&b.view()), "no count is left behind");
}

#[test]
fn a_mark_the_caller_lands_is_not_written_again_by_memorys_batch() {
    let mut b = Vault::new();
    let r = record(&mut b, &human(10), whole(), "the memo", vec![], "act-10/1");
    let (mk, mrow) = arriving_erase(&r, &r, PresenceState::ErasedSweepOwed, erase_case_of(&[&r]), 20);
    let arrived = erase_arrived(&b.view(), &mk, &mrow, MarkLanding::ByCaller).unwrap();
    assert!(!arrived.batch.wants.iter().any(|x| matches!(x, Want::Put(d) if d.key == mk)), "no mark for the marked row");
    b.land(21, arrived.batch, vec![(mk.clone(), mrow.clone())]);
    let view = b.view();
    assert_eq!(view.get(&mk).map(|m| m.stamp), Some(mrow.stamp), "the mark keeps the sender's stamp");
    assert!(view.get(&r).is_none() && admit_way_in(&view, &r, WayIn::Arrival).is_err());
}

#[test]
fn me_4_me_9_me_10_a_delete_that_arrives_takes_the_parts_written_here_once() {
    let mut b = Vault::new();
    let e = entity(&mut b, &human(10), whole(), "Alder");
    let f = entity(&mut b, &human(11), whole(), "Birch");
    let c = claim(&mut b, &human(12), new_claim(e, "test.lives_in", "Kyoto", "act-12/1"));
    let g = edge(&mut b, &human(13), e, f);
    let ek = entity_key(e);
    let (mk, mrow) = arriving_delete(&ek, false, 20);
    let arrived = delete_arrived(&b.view(), &mk, &mrow, MarkLanding::InBatch).unwrap();
    assert!(arrived.retire.is_empty(), "a delete retires no key: it is never an erase (ME-9)");
    b.apply(&core(21), arrived.batch);
    let view = b.view();
    for k in [&ek, &c, &g] {
        assert!(view.get(k).is_none() && !has_entries(&view, k));
        assert!(matches!(mark_of(&view, k), Some(Mark::Deleted { .. })));
    }
    let Some(Mark::Deleted { parts, .. }) = mark_of(&view, &ek) else { panic!("the delete mark") };
    assert_eq!(parts.into_iter().collect::<BTreeSet<_>>(), BTreeSet::from([c.clone(), g.clone()]), "a later erase still reaches them");
    assert!(b.store.markers(&w::WORK_ERASE_SWEEP_ARRIVED).is_empty(), "no sweep is owed for a delete");
    // ME-10: the same delete again changes nothing.
    let again = delete_arrived(&view, &mk, &mrow, MarkLanding::InBatch).unwrap();
    assert!(again.batch.is_empty());
    // ME-4 and ME-9: a late claim about Alder does not arrive, but may come back from a backup.
    let late = claim_key(e, claim_id(e, &Name::new("test.age"), b"act-99/1"));
    assert_eq!(admit_way_in(&view, &late, WayIn::Arrival).unwrap_err().word, w::ROW_DELETED);
    assert!(admit_way_in(&view, &late, WayIn::RestoreFromBackup).is_ok());
}

#[test]
fn me_13_a_drop_by_retention_that_arrives_seals_what_was_derived_here() {
    let mut b = Vault::new();
    let r = record(&mut b, &human(10), whole(), "kept for a while", vec![], "act-10/1");
    let d = record(&mut b, &agent(11), whole(), "derived from it here", vec![r.clone()], "act-11/1");
    let (mk, mrow) = arriving_delete(&r, true, 20);
    let arrived = delete_arrived(&b.view(), &mk, &mrow, MarkLanding::InBatch).unwrap();
    assert_eq!(arrived.sealed, vec![d.clone()]);
    b.apply(&core(21), arrived.batch);
    let view = b.view();
    assert_eq!(lineage_of(&view, &d).and_then(|l| l.sealed), Some(SealCause::SourceDropped));
    assert_eq!(presence(&view, &d), Some(PresenceState::Sealed));
    assert!(index_is_empty(&view), "the dropped row and the sealed one count nowhere");
}

#[test]
fn a_row_handed_in_as_a_mark_that_is_none_is_refused() {
    let mut b = Vault::new();
    let r = record(&mut b, &human(10), whole(), "the memo", vec![], "act-10/1");
    let (mk, mrow) = arriving_delete(&r, false, 20);
    assert_eq!(erase_arrived(&b.view(), &mk, &mrow, MarkLanding::InBatch).unwrap_err().word, w::NOT_A_MARK, "a delete is not an erase");
    let (_, erow) = arriving_erase(&r, &r, PresenceState::ErasedSweepOwed, None, 20);
    assert_eq!(delete_arrived(&b.view(), &mk, &erow, MarkLanding::InBatch).unwrap_err().word, w::NOT_A_MARK);
    assert_eq!(erase_arrived(&b.view(), &r, &erow, MarkLanding::InBatch).unwrap_err().word, w::NOT_A_MARK, "a key that is no mark's");
}

// ---------------------------------------------------------------------------------------------
// Item 2: who writes
// ---------------------------------------------------------------------------------------------

#[test]
fn the_core_writes_no_content_and_a_machine_states_no_belief() {
    let mut v = Vault::new();
    let e = entity(&mut v, &human(10), whole(), "Alder");
    let f = entity(&mut v, &human(11), whole(), "Birch");
    let rec = |source| NewRecord { place: whole(), text: "a log line".into(), fields: Default::default(), source, level: 0, written_from: vec![], origin: b"act-20/1".to_vec() };
    let refused = |r: Result<Batch, core_base::register::Refusal>| r.map(|_| ()).unwrap_err().word;
    for source in [Source::ToolOutput, Source::Imported, Source::Observed] {
        assert_eq!(refused(put_record(&v.view(), &kind(KIND_RECORD), &core(20), rec(source)).map(|x| x.1)), w::WRITES_NO_CONTENT);
    }
    let body = EntityBody::new(note_kind().name, "Cy");
    assert_eq!(refused(put_entity(&v.view(), &note_kind(), &core(20), entity_id(&note_kind().name, b"act-20/2"), whole(), &body, &[])), w::WRITES_NO_CONTENT);
    let new_edge = NewEdge { from: e, to: f, relation: Name::new("test.knows"), weight: 1.0, place: whole(), level: 0, written_from: vec![] };
    assert_eq!(refused(put_edge(&v.view(), &kind(KIND_EDGE), &core(20), new_edge)), w::WRITES_NO_CONTENT);
    let tool = NewClaim { source: Source::ToolOutput, ..new_claim(e, "test.seen", "online", "act-20/3") };
    assert_eq!(refused(state_claim(&v.view(), &kind(KIND_CLAIM), &core(20), tool.clone()).map(|x| x.1)), w::WRITES_NO_CONTENT);
    assert_eq!(refused(state_claim(&v.view(), &kind(KIND_CLAIM), &machine(20), tool).map(|x| x.1)), w::STATES_NO_BELIEF, "a machine never states a belief");
    // A machine brings a tool's output or an import, never an observation of its own.
    assert!(put_record(&v.view(), &kind(KIND_RECORD), &machine(20), rec(Source::ToolOutput)).is_ok());
    assert_eq!(refused(put_record(&v.view(), &kind(KIND_RECORD), &machine(20), rec(Source::Observed)).map(|x| x.1)), w::SOURCE_NOT_THE_WRITERS);
    // The core's upkeep may purge: it writes no content.
    let r = record(&mut v, &human(30), whole(), "to be erased", vec![], "act-30/1");
    let (_, b) = erase_begin(&v.view(), &human(31), &r).unwrap();
    v.apply(&human(31), b);
    assert!(purge(&v.view(), &core(32), &r).is_ok());
    // The stored form of the three classes before them stays.
    let stored = |c: WriterClass| postcard::to_allocvec(&c).unwrap();
    assert_eq!(
        [WriterClass::Human, WriterClass::Agent, WriterClass::Outside, WriterClass::Core, WriterClass::Machine].map(stored),
        [vec![0], vec![1], vec![2], vec![3], vec![4]]
    );
}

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

#[test]
fn level_of_reads_a_row_of_any_of_memorys_tables() {
    let mut v = Vault::new();
    let mut body = EntityBody::new(note_kind().name, "Alder");
    body.level = 3;
    let e = entity_id(&note_kind().name, b"act-1/Alder");
    let b = put_entity(&v.view(), &note_kind(), &human(10), e, whole(), &body, &[]).unwrap();
    v.apply(&human(10), b);
    let x = edit(&mut v, &human(11), e, "notes");
    let src = record(&mut v, &human(12), whole(), "a source", vec![], "act-12/1");
    let rec = NewRecord { place: whole(), text: "derived words".into(), fields: Default::default(), source: Source::Inferred, level: 5, written_from: vec![src.clone()], origin: b"act-13/1".to_vec() };
    let (rid, b) = put_record(&v.view(), &kind(KIND_RECORD), &agent(13), rec).unwrap();
    v.apply(&agent(13), b);
    let d = record_key(rid);
    let b = redact(&v.view(), &kind(KIND_RECORD), &human(14), &src, "[redacted]".into()).unwrap();
    v.apply(&human(14), b);
    let view = v.view();
    let level = |k: &RowKey| level_of(&view, k, &view.get(k).expect("the row is here"));
    assert_eq!(level(&entity_key(e)), Some(3));
    assert_eq!(level(&x), Some(3), "an edit has its entity's level");
    assert_eq!(level(&d), Some(5));
    assert_eq!(level(&lineage_key(&d)), Some(5), "a lineage row has its row's level");
    assert_eq!(level(&mark_key_of(&src)), Some(0), "a mark has its row's level while the row is here");
    let posting = view.scan(&index::TABLE_POSTING, b"").into_iter().find(|(_, r)| r.body::<index::Posting>().is_some_and(|p| p.of.row == entity_key(e))).unwrap();
    assert_eq!(level_of(&view, &RowKey::new(index::TABLE_POSTING, posting.0), &posting.1), Some(3), "an index entry has its row's level");
    let document = view.scan(&index::TABLE_DOCUMENT, b"").into_iter().next().unwrap();
    assert!(level_of(&view, &RowKey::new(index::TABLE_DOCUMENT, document.0), &document.1).is_some(), "a word document, the count of its row, has its row's level");
    // Gone: a mark outlives its row; then the level is not known here.
    let b = delete(&view, &human(15), &d, DeleteCause::Asked).unwrap();
    v.apply(&human(15), b);
    let view = v.view();
    assert_eq!(level_of(&view, &mark_key_of(&d), &view.get(&mark_key_of(&d)).unwrap()), None);
    let other = RowKey::new(Name::new("test.other"), b"k".to_vec());
    assert_eq!(level_of(&view, &other, &view.get(&mark_key_of(&d)).unwrap()), None, "a table that is not Memory's");
}

// ---------------------------------------------------------------------------------------------
// Item 4: many arrived rows indexed in one batch
// ---------------------------------------------------------------------------------------------

/// ME27 (with `me27_a_long_text_is_indexed_whole_and_found_by_its_last_word`): a whole cohort of arrived rows
/// is indexed in one batch, none left out, with the counts of one commit for each.
#[test]
fn index_arrived_many_counts_as_the_rows_indexed_one_commit_at_a_time() {
    let mut a = Vault::new();
    let (pa, pb) = (project("a"), project("b"));
    let s = record(&mut a, &human(10), pb, "the source in b", vec![], "act-10/1");
    let mut rows = vec![s.clone()];
    for (i, text) in ["river mill road", "a quiet road by the mill", "river stones"].iter().enumerate() {
        rows.push(record(&mut a, &human(11 + i as u64), pa, text, vec![], &format!("act-11/{i}")));
    }
    rows.push(record(&mut a, &agent(15), pa, "river words derived", vec![s.clone()], "act-15/1"));
    rows.push(record(&mut a, &agent(16), pa, "more river words derived", vec![s.clone()], "act-16/1"));
    let e = entity(&mut a, &human(17), pa, "Alder");
    let f = entity(&mut a, &human(18), pa, "Birch");
    rows.extend([edit(&mut a, &human(19), e, "river notes"), edit(&mut a, &human(20), e, "more "), entity_key(f)]);
    rows.push(edge(&mut a, &human(21), e, f));
    rows.push(rows[1].clone());

    // Two machines take the same rows in as Replica lands them (stamped, no index entries).
    let copy = |a: &Vault| {
        let mut b = Vault::new();
        let view = a.view();
        let mut ops = Vec::new();
        for table in [TABLE_RECORD, TABLE_ENTITY, TABLE_DOCUMENT, TABLE_EDGE, TABLE_LINEAGE] {
            ops.extend(view.scan(&table, b"").into_iter().map(|(k, row)| Op::Put { key: RowKey::new(table.clone(), k), row }));
        }
        b.handle.apply(Change { expects: Vec::new(), ops }).unwrap();
        b
    };
    let (mut one, mut many) = (copy(&a), copy(&a));
    for key in &rows {
        let batch = index_arrived(&one.view(), key, &register());
        one.handle.apply(Change::from_batch(batch, &stamp(Moment(30)))).unwrap();
    }
    let batch = index_arrived_many(&many.view(), &rows, &register());
    many.handle.apply(Change::from_batch(batch, &stamp(Moment(30)))).unwrap();
    assert_eq!(index_rows(&one.view()), index_rows(&many.view()), "every entry and every count the same");
    let documents: u64 = index::counts_in(&many.view(), &BTreeSet::new()).into_iter().map(|c| c.documents).sum();
    assert_eq!(documents, 8, "six records and two entities, each counted once");
    let both = sees(&[pa, pb]);
    assert_eq!(plain_search(&many.view(), &both, &words_query("river", 10)), plain_search(&one.view(), &both, &words_query("river", 10)));
}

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
fn an_erase_is_walked_to_complete_on_one_store_by_the_steps_alone() {
    let mut v = Vault::new();
    let this = id("this");
    let r = record(&mut v, &human(10), whole(), "the memo", vec![], "act-10/1");
    let d = record(&mut v, &agent(11), whole(), "a summary of it", vec![r.clone()], "act-11/1");
    v.tick(12);
    let (_, b) = erase_begin(&v.view(), &human(20), &r).unwrap();
    v.apply(&human(20), b);
    let p = erase_progress(&v.view(), &r).expect("the erase was taken");
    assert_eq!((p.stage, p.purged, p.swept_here, p.complete), (PresenceState::EraseBegun, false, false, false));
    assert_eq!(p.reach, vec![r.clone(), d.clone()]);

    // First tick: the purge, then this machine's sweep; the carry waits for Replica's confirmations.
    let replica = HolderFacts { held_by: BTreeSet::from([this]), confirmed: BTreeSet::new(), removed: BTreeSet::new() };
    let t = tick_erase(&mut v, 30, &replica);
    assert_eq!(t.retired, vec![r.clone(), d.clone()], "the keys of every row reached, after the purge");
    assert_eq!((t.compactions, t.confirms), (1, 1), "the store compacted once, then this machine confirms");
    assert_eq!(t.waits, vec![(w::WORK_ERASE_CARRY, Needs::Confirmations)]);
    let p = erase_progress(&v.view(), &r).unwrap();
    assert_eq!((p.stage, p.purged, p.swept_here, p.complete), (PresenceState::ErasedCompleteOnMachine, true, true, false));
    assert!(index_is_empty(&v.view()));

    // Replica wrote this machine's confirmation; the next tick folds it and the erase is complete.
    let replica = HolderFacts { confirmed: BTreeSet::from([this]), ..replica };
    let t = tick_erase(&mut v, 40, &replica);
    assert!(t.waits.is_empty());
    let p = erase_progress(&v.view(), &r).unwrap();
    assert_eq!((p.stage, p.complete, p.confirmed), (PresenceState::ErasedCompleteInVault, true, BTreeSet::from([this])));
    assert!(no_marker_of_the_erase(&v), "every marker was cleared in the commit that ended its work");
    assert!(tick_erase(&mut v, 50, &replica).waits.is_empty(), "nothing is left to do");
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

#[test]
fn the_sweep_on_a_machine_an_erase_arrived_at_moves_no_stage_and_then_this_machine_confirms() {
    let mut b = Vault::new();
    let r = record(&mut b, &human(10), whole(), "the memo from a", vec![], "act-10/1");
    let d = record(&mut b, &agent(11), whole(), "derived here", vec![r.clone()], "act-11/1");
    // Only the mark of a reached row has come; the asked row's has not.
    let (mk, mrow) = arriving_erase(&d, &r, PresenceState::ErasedSweepOwed, None, 20);
    let arrived = erase_arrived(&b.view(), &mk, &mrow, MarkLanding::InBatch).unwrap();
    b.apply(&core(21), arrived.batch);
    assert!(b.view().get(&d).is_none() && b.view().get(&r).is_some(), "the mark of D takes D only");
    let t = tick_erase(&mut b, 22, &HolderFacts::default());
    assert_eq!(t.waits, vec![(w::WORK_ERASE_SWEEP_ARRIVED, Needs::AskedRowsMark)]);
    // Then the asked row's mark arrives.
    let (mk, mrow) = arriving_erase(&r, &r, PresenceState::ErasedSweepOwed, erase_case_of(&[&r, &d]), 20);
    let arrived = erase_arrived(&b.view(), &mk, &mrow, MarkLanding::InBatch).unwrap();
    b.apply(&core(23), arrived.batch);
    let t = tick_erase(&mut b, 24, &HolderFacts::default());
    assert_eq!((t.compactions, t.confirms, t.waits.len()), (1, 1, 0));
    let p = erase_progress(&b.view(), &r).unwrap();
    assert_eq!((p.stage, p.swept_here), (PresenceState::ErasedSweepOwed, true), "swept here; the travelling stage did not move");
    assert!(no_marker_of_the_erase(&b), "no purge, no carry here: the machine that asked carries it");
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

#[test]
fn the_narrowed_door_on_a_whole_view_shows_what_the_reader_may_not_see_but_never_a_sealed_row() {
    let (v, d, _) = search_vault();
    let base = v.view();
    let scope = sees(&[project("a")]);
    assert!(read_row(&base, &scope, &d).is_none());
    assert!(core_memory::narrowed::read_row(&base, &d).is_some(), "a whole view trusted as narrowed shows the derived row whose source is in b");
    let sealed = record_key(record_id(&KIND_RECORD, b"act-27/1"));
    assert_eq!(presence(&base, &sealed), Some(PresenceState::Sealed));
    assert!(core_memory::narrowed::read_row(&base, &sealed).is_none(), "a sealed row is no reader's to see, whatever the view");
}

// ---------------------------------------------------------------------------------------------
// One list per sort, after the third pass
// ---------------------------------------------------------------------------------------------

#[test]
fn the_third_pass_adds_its_kind_words_and_work_to_the_one_lists() {
    let ks = kinds();
    let swept = ks.iter().find(|k| k.name == core_memory::shapes::KIND_ERASE_SWEPT).expect("the record of a sweep");
    assert_eq!(swept.table, core_memory::shapes::TABLE_ERASE_SWEPT);
    assert!(matches!(swept.travel, core_rows::store::Travel::StaysOnOneMachine { .. }), "each machine's own sweep");
    assert_eq!(ks.iter().map(|k| &k.name).collect::<BTreeSet<_>>().len(), ks.len());
    let ws = core_memory::words();
    assert_eq!((ws.len(), ws.iter().collect::<BTreeSet<_>>().len()), (25, 25));
    assert!([w::WRITES_NO_CONTENT, w::STATES_NO_BELIEF, w::NOT_A_MARK].iter().all(|x| ws.contains(x)));
    assert!([w::SOURCE_NOT_SHOWN, w::NO_SOURCE_NAMED, w::MOVE_NOT_MADE, w::SIDE_ROWS_NOT_HANDED].iter().all(|x| ws.contains(x)), "the words of a body's moves");
    assert!(w::work().contains(&w::WORK_ERASE_SWEEP_ARRIVED));
    assert_eq!(PresenceState::ErasedClosedWithRemovedMachine.erase_order(), 5);
    let (r, sealed) = (RowKey::new(TABLE_RECORD, b"r".to_vec()), Mark::Redacted { at: Moment(1) });
    assert!(sealed.strength() < Mark::Deleted { at: Moment(1), by_retention: false, parts: vec![], kind: None }.strength());
    assert!(Mark::Erased { at: Moment(1), case: r, stage: PresenceState::EraseBegun, detail: None, kind: None }.strength() == 3);
}
