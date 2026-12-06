//! Memory's fourth pass: two faults of `erase_arrived` mended (Replica's third pass), the move for
//! a redaction that arrives (replica-23), and no shared count row in the index (gate-j7c-1). Through
//! a store in memory, as the Gate would apply the batches; arriving marks are made by hand, as
//! another machine's Replica would send them.

use core_base::fingerprint::{Id, Purpose};
use core_rows::memory::Query;
use core_memory::index::{self};
use core_rows::memory::{TABLE_CLAIM, TABLE_RECORD};
use core_memory::shapes::{KIND_ERASE_MARK, KIND_RECORD, KIND_REDACTION_MARK, TABLE_ARCHIVED, TABLE_DOCUMENT, TABLE_EDGE, TABLE_ERASE_SWEPT, TABLE_LINEAGE, TABLE_MARK};
use core_memory::words as w;
use core_memory::*;
use core_base::register::Name;
use core_rows::scope::{Axis, Moment, Place, Window};
use core_scope::{ScopeValue, Sight};
use core_rows::store::{Batch, Change, DocumentForm, Indexed, KindDecl, Op, Row, RowKey, Shape, Stamp, View, Want};
use core_store::{Snapshot, Store, WriteHandle};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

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
/// Every row of the store, stamps included.
fn every_row(view: &Snapshot) -> BTreeMap<RowKey, Row> {
    tables().into_iter().flat_map(|t| view.scan(&t, b"").into_iter().map(move |(k, r)| (RowKey::new(t.clone(), k), r))).collect()
}
/// Every row of the store without its stamp: what two stores written in another order must share.
fn every_row_unstamped(view: &Snapshot) -> BTreeMap<RowKey, (Name, Place, Vec<u8>)> {
    every_row(view).into_iter().map(|(k, r)| (k, (r.kind, r.place, r.body))).collect()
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
    let new = NewRecord { place, text: text.into(), fields: Default::default(), source: Source::Observed, level: 0, written_from: from, origin: origin.as_bytes().to_vec() };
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

/// Three stores an erase can arrive at: a source with rows derived here at two depths; an entity
/// with a claim, an edit and an edge written here; an entity deleted here before the erase came.
fn three_stores() -> Vec<(Vault, RowKey)> {
    let mut out = Vec::new();
    let mut a = Vault::new();
    let r = record(&mut a, &human(10), whole(), "the memo", vec![], "act-10/1");
    let d = record(&mut a, &agent(11), whole(), "a summary", vec![r.clone()], "act-11/1");
    record(&mut a, &agent(12), whole(), "a summary of the summary", vec![d], "act-12/1");
    out.push((a, r));
    for deleted_first in [false, true] {
        let mut b = Vault::new();
        let e = entity(&mut b, 10, "Alder");
        let f = entity(&mut b, 11, "Birch");
        let new = NewClaim {
            subject: e,
            predicate: Name::new("test.lives_in"),
            value: "Kyoto".into(),
            holds: Window::ALWAYS,
            place: whole(),
            source: Source::UserStated,
            stake: Stake::Ordinary,
            level: 0,
            written_from: Vec::new(),
            origin: b"act-12/1".to_vec(),
        };
        let (_, cb) = state_claim(&b.view(), &kind(shapes::KIND_CLAIM), &human(12), new).unwrap();
        b.apply(12, cb);
        let change = DocumentChange { offset: 0, remove: 0, insert: "notes of alder".into(), source: Source::UserStated, written_from: vec![] };
        let eb = edit_document(&b.view(), &note_kind(), &human(13), e, change).unwrap();
        b.apply(13, eb);
        let edge = NewEdge { from: e, to: f, relation: Name::new("test.knows"), weight: 1.0, place: whole(), level: 0, written_from: vec![] };
        let gb = put_edge(&b.view(), &kind(shapes::KIND_EDGE), &human(14), edge).unwrap();
        b.apply(14, gb);
        if deleted_first {
            let db = delete(&b.view(), &human(15), &entity_key(e), DeleteCause::Asked).unwrap();
            b.apply(15, db);
        }
        out.push((b, entity_key(e)));
    }
    out
}

#[test]
fn rp_2_an_erase_that_arrives_twice_changes_no_row_of_the_store_the_second_time() {
    for landing in [MarkLanding::InBatch, MarkLanding::ByCaller] {
        for (mut v, asked) in three_stores() {
            let (mk, mrow) = arriving_erase(&asked, &asked, Some(vec![&asked]), 20);
            let carried = || if landing == MarkLanding::ByCaller { vec![(mk.clone(), mrow.clone())] } else { Vec::new() };
            let first = erase_arrived(&v.view(), &mk, &mrow, landing).unwrap();
            assert!(first.reach.len() > 1, "the first arrival reaches rows here");
            v.land(21, first.batch, carried());
            let before = every_row(&v.view());
            let markers = v.store.markers(&w::WORK_ERASE_SWEEP_ARRIVED).len();

            // The same unit again (Replica's merge keeps the mark it holds: nothing carried).
            let again = erase_arrived(&v.view(), &mk, &mrow, landing).unwrap();
            assert!(again.batch.wants.is_empty(), "{landing:?}: the repeat asks for no write: {:?}", again.batch.wants);
            assert!(again.sealed.is_empty());
            v.land(22, again.batch, Vec::new());
            assert_eq!(every_row(&v.view()), before, "{landing:?}: every row of the store, stamps included, is as after the first");
            assert_eq!(v.store.markers(&w::WORK_ERASE_SWEEP_ARRIVED).len(), markers, "no second sweep is owed");
        }
    }
}

#[test]
fn rp_2_an_erase_mark_written_again_unchanged_or_at_an_earlier_stage_is_not_written() {
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "the memo", vec![], "act-10/1");
    let (_, b) = erase_begin(&v.view(), &human(11), &r).unwrap();
    v.apply(11, b);
    let b = purge(&v.view(), &human(12), &r).unwrap();
    v.apply(12, b);
    let before = every_row(&v.view());
    // An older copy of the same erase arrives: the same case at an earlier stage.
    let older = Mark::Erased { at: Moment(11), case: r.clone(), stage: PresenceState::EraseBegun, detail: None, kind: None };
    let (mk, mrow) = arriving(&r, KIND_ERASE_MARK, &older, 11);
    let a = erase_arrived(&v.view(), &mk, &mrow, MarkLanding::InBatch).unwrap();
    assert!(a.batch.wants.is_empty());
    v.apply(13, a.batch);
    assert_eq!(every_row(&v.view()), before);
    assert_eq!(presence(&v.view(), &r), Some(PresenceState::ErasedSweepOwed), "the stage is not moved back");
}

// ---------------------------------------------------------------------------------------------
// Item 1 (b): two erases whose reaches overlap each keep their own case, in either order
// ---------------------------------------------------------------------------------------------

/// RA; RB derived from RA (so in RA's reach); D derived from RB (so in both reaches).
fn overlapping() -> (Vault, RowKey, RowKey, RowKey) {
    let mut v = Vault::new();
    let ra = record(&mut v, &human(10), whole(), "the first memo", vec![], "act-10/1");
    let rb = record(&mut v, &agent(11), whole(), "a note on the memo", vec![ra.clone()], "act-11/1");
    let d = record(&mut v, &agent(12), whole(), "a summary of the note", vec![rb.clone()], "act-12/1");
    (v, ra, rb, d)
}

#[test]
fn two_erases_whose_reaches_overlap_end_in_the_same_rows_in_either_order_and_each_asked_row_keeps_its_case() {
    for landing in [MarkLanding::InBatch, MarkLanding::ByCaller] {
        let mut ends = Vec::new();
        for a_first in [true, false] {
            let (mut v, ra, rb, d) = overlapping();
            // Each machine that asked stated its own reach: A reached RB and D, B reached D.
            let a = arriving_erase(&ra, &ra, Some(vec![&ra, &rb, &d]), 30);
            let b = arriving_erase(&rb, &rb, Some(vec![&rb, &d]), 40);
            let order = if a_first { [&a, &b] } else { [&b, &a] };
            for (n, (mk, mrow)) in order.into_iter().enumerate() {
                let arrived = erase_arrived(&v.view(), mk, mrow, landing).unwrap();
                // Under ByCaller the caller lands the mark row by its merge, here as Memory's rule
                // ([`case_kept`]) says it should: the asked row's own case over a reach mark.
                let carried = match (landing, mark_of(&v.view(), &row_of_mark_key(mk).unwrap())) {
                    (MarkLanding::InBatch, _) => Vec::new(),
                    (MarkLanding::ByCaller, Some(Mark::Erased { case, .. })) => {
                        let marked = row_of_mark_key(mk).unwrap();
                        let Some(Mark::Erased { case: new, .. }) = mrow.body::<Mark>() else { panic!("an erase mark") };
                        if case_kept(&marked, &case, &new) == &new { vec![(mk.clone(), mrow.clone())] } else { Vec::new() }
                    }
                    (MarkLanding::ByCaller, _) => vec![(mk.clone(), mrow.clone())],
                };
                v.land(50 + n as u64, arrived.batch, carried);
            }
            let view = v.view();
            let case_of = |k: &RowKey| match mark_of(&view, k) {
                Some(Mark::Erased { case, detail, .. }) => (case, detail),
                other => panic!("an erase mark, not {other:?}"),
            };
            assert_eq!(case_of(&ra), (ra.clone(), Some(EraseCase { reach: vec![ra.clone(), rb.clone(), d.clone()], ..EraseCase::default() })));
            assert_eq!(
                case_of(&rb),
                (rb.clone(), Some(EraseCase { reach: vec![rb.clone(), d.clone()], ..EraseCase::default() })),
                "{landing:?}, A first {a_first}: RB keeps its own case and its details"
            );
            assert_eq!(case_of(&d).0, if ra <= rb { ra.clone() } else { rb.clone() }, "D, reached by both, keeps the smaller asked key");
            assert!(erase_case(&view, &ra).is_some() && erase_case(&view, &rb).is_some(), "both erases have their case");
            for k in [&ra, &rb, &d] {
                assert!(view.get(k).is_none() && admit_way_in(&view, k, WayIn::Arrival).is_err());
            }
            ends.push(every_row_unstamped(&view));
        }
        assert_eq!(ends[0], ends[1], "{landing:?}: both orders end in the same rows");
    }
}

#[test]
fn case_kept_is_the_rows_own_erase_else_the_smaller_asked_key_in_either_order() {
    let (x, a, b) = (RowKey::new(TABLE_RECORD, b"x".to_vec()), RowKey::new(TABLE_RECORD, b"a".to_vec()), RowKey::new(TABLE_RECORD, b"b".to_vec()));
    assert_eq!(case_kept(&x, &a, &b), &a);
    assert_eq!(case_kept(&x, &b, &a), &a);
    assert_eq!(case_kept(&b, &a, &b), &b, "B's own erase over A's reach mark");
    assert_eq!(case_kept(&b, &b, &a), &b);
}

// ---------------------------------------------------------------------------------------------
// Item 2: a redaction that arrives (replica-23; R5; ME-13)
// ---------------------------------------------------------------------------------------------

fn arriving_redaction(marked: &RowKey, at: u64) -> (RowKey, Row) {
    arriving(marked, KIND_REDACTION_MARK, &Mark::Redacted { at: Moment(at) }, at)
}

#[test]
fn me_13_a_redaction_that_arrives_seals_what_was_derived_here_in_the_same_batch() {
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "the memo of alder", vec![], "act-10/1");
    let d = record(&mut v, &agent(11), whole(), "a summary quoting alder", vec![r.clone()], "act-11/1");
    let d2 = record(&mut v, &agent(12), whole(), "a digest quoting alder again", vec![d.clone()], "act-12/1");
    let other = record(&mut v, &human(13), whole(), "an unrelated note on alder", vec![], "act-13/1");
    let (mk, mrow) = arriving_redaction(&r, 20);
    let a = redaction_arrived(&v.view(), &mk, &mrow, MarkLanding::InBatch).unwrap();
    assert_eq!(a.sealed.iter().collect::<BTreeSet<_>>(), BTreeSet::from([&d, &d2]), "this machine's own reach, at any depth");
    assert!(a.retire.is_empty(), "a redaction is not an erase: no key is retired");
    assert!(!a.batch.wants.iter().any(|x| matches!(x, Want::Owe { .. })), "and no sweep is owed");
    v.apply(21, a.batch);
    let view = v.view();
    for k in [&d, &d2] {
        assert_eq!(presence(&view, k), Some(PresenceState::Sealed));
        assert!(read_row(&view, &sees_all(), k).is_none(), "read by no one");
    }
    assert!(matches!(mark_of(&view, &r), Some(Mark::Redacted { .. })), "the mark is landed");
    assert_eq!(presence(&view, &other), Some(PresenceState::Shown));
    let found: Vec<RowKey> = index::search(&view, &sees_all(), &words_query("quoting")).into_iter().map(|h| h.row).collect();
    assert!(found.is_empty(), "the sealed rows' entries went in the same batch: {found:?}");

    // A repeat changes nothing.
    let before = every_row(&view);
    let again = redaction_arrived(&view, &mk, &mrow, MarkLanding::InBatch).unwrap();
    assert!(again.batch.wants.is_empty() && again.sealed.is_empty());
    v.apply(22, again.batch);
    assert_eq!(every_row(&v.view()), before);
}

#[test]
fn me_13_a_redaction_the_caller_lands_is_not_written_by_memory_and_never_weakens_a_delete() {
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "the memo", vec![], "act-10/1");
    let d = record(&mut v, &agent(11), whole(), "a summary", vec![r.clone()], "act-11/1");
    let (mk, mrow) = arriving_redaction(&r, 20);
    let a = redaction_arrived(&v.view(), &mk, &mrow, MarkLanding::ByCaller).unwrap();
    assert!(!a.batch.wants.iter().any(|x| matches!(x, Want::Put(p) if p.key == mk)), "no mark for the marked row");
    assert_eq!(a.sealed, vec![d.clone()]);

    // Deleted here first (a delete does not follow lineage, memory-12): the redaction still seals
    // what was derived, and the delete mark stays.
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "the memo", vec![], "act-10/1");
    let d = record(&mut v, &agent(11), whole(), "a summary", vec![r.clone()], "act-11/1");
    let b = delete(&v.view(), &human(12), &r, DeleteCause::Asked).unwrap();
    v.apply(12, b);
    let a = redaction_arrived(&v.view(), &mk, &mrow, MarkLanding::InBatch).unwrap();
    v.apply(21, a.batch);
    assert!(matches!(mark_of(&v.view(), &r), Some(Mark::Deleted { .. })), "a redaction never weakens a delete");
    assert_eq!(presence(&v.view(), &d), Some(PresenceState::Sealed));
    // Not a redaction mark: refused.
    let (ek, erow) = arriving_erase(&r, &r, None, 30);
    assert_eq!(redaction_arrived(&v.view(), &ek, &erow, MarkLanding::InBatch).unwrap_err().word, w::NOT_A_MARK);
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
fn put_for(view: &dyn View, cx: &WriteContext, text: &str, origin: &str) -> Batch {
    let new = NewRecord { place: project("p"), text: text.into(), fields: Default::default(), source: Source::UserStated, level: 0, written_from: vec![], origin: origin.as_bytes().to_vec() };
    put_record(view, &kind(KIND_RECORD), cx, new).expect("the record is put").1
}

#[test]
fn gate_j7c_1_two_writers_who_see_different_windows_of_one_place_both_write_in_either_order() {
    let mut ends = Vec::new();
    for first_is_a in [true, false] {
        let mut v = Vault::new();
        // Rows written before either writer's window: their counts were the shared row before.
        record(&mut v, &human(10), project("p"), "an old letter about the river", vec![], "act-10/1");
        record(&mut v, &human(60), project("p"), "a later letter about the mill", vec![], "act-60/1");
        let snap = v.view();
        let (alder, a_sees) = writer("writer-a", 50);
        let (birch, b_sees) = writer("writer-b", 80);
        let a_view = Narrowed { inner: &snap, scope: a_sees.clone() };
        let b_view = Narrowed { inner: &snap, scope: b_sees.clone() };
        let a_put = put_for(&a_view, &alder, "alder writes of the river", "act-100/alder");
        let b_put = put_for(&b_view, &birch, "birch writes of the mill", "act-100/birch");
        // Neither expects a row its view hides: no refusal can tell it that a hidden row exists.
        for (put, view) in [(&a_put, &a_view), (&b_put, &b_view)] {
            assert!(put.expects.iter().all(|e| view.get(&e.key) == snap.get(&e.key)), "an expectation on a hidden row");
        }
        let (one, two) = if first_is_a { (a_put, b_put) } else { (b_put, a_put) };
        v.apply(100, one);
        v.handle.apply(Change::from_batch(two, &stamp(Moment(100)))).expect("the second lands too: no shared count is stale");
        let view = v.view();
        assert!(view.scan(&index::TABLE_COUNT, b"").is_empty(), "no shared count row");
        let counts = index::counts_in(&view, &BTreeSet::from([TABLE_RECORD]));
        assert_eq!(counts.iter().map(|c| c.documents).sum::<u64>(), 4);
        // Narrow before any count, bit for bit: the scoped search equals the narrowed door's.
        for scope in [a_sees, b_sees, sees_all()] {
            let narrowed = Narrowed { inner: &view, scope: scope.clone() };
            for q in ["river", "mill", "letter writes"] {
                assert_eq!(index::search(&view, &scope, &words_query(q)), index::search_narrowed(&narrowed, &words_query(q)), "{q}");
            }
        }
        ends.push(every_row_unstamped(&view));
    }
    assert_eq!(ends[0], ends[1], "either order ends in the same index rows");
}

#[test]
fn memory_25_the_cost_per_search_of_summing_the_counts_over_10000_rows() {
    let (store, mut handle) = Store::open_in_memory();
    let view = store.snapshot();
    let mut upkeep = index::Upkeep::new(&view);
    let words = Indexed { words: true, vector: false, graph: false };
    for i in 0..10_000u32 {
        let row = RowKey::new(TABLE_RECORD, format!("r{i:05}").into_bytes());
        let mut doc = index::IndexDoc::new(row, project("p"), Moment(u64::from(i)), 0);
        doc.text = Some(format!("a letter about the river number{i}"));
        upkeep.index(&doc, &words);
    }
    handle.apply(Change::from_batch(upkeep.finish(), &stamp(Moment(10_000)))).expect("the index applies");
    let view = store.snapshot();
    assert_eq!(view.scan(&index::TABLE_DOCUMENT, b"").len(), 10_000);
    let whole_reader = ScopeValue { reader: id("r"), at: Moment(20_000), sights: vec![Sight { place: project("p"), window: Window::ALWAYS, floor: 9 }] };
    let window_reader = ScopeValue { reader: id("r"), at: Moment(20_000), sights: vec![Sight { place: project("p"), window: Window { from: Some(Moment(5_000)), until: None }, floor: 9 }] };
    // One term held by one row: the time is the corpus, a scan of the 10,000 word documents.
    let query = words_query("number7777");
    for (name, scope) in [("a reader who sees the place for all time", &whole_reader), ("a reader who sees it from moment 5000", &window_reader)] {
        let hits = index::search(&view, scope, &query);
        assert_eq!(hits.len(), 1);
        let runs = 5;
        let started = Instant::now();
        for _ in 0..runs {
            std::hint::black_box(index::search(&view, scope, &query));
        }
        let each = started.elapsed() / runs;
        println!("memory-25: one search over 10,000 word documents, {name}: {each:?} (debug build, mean of {runs})");
    }
    let started = Instant::now();
    let counts = index::counts_in(&view, &BTreeSet::new());
    println!("memory-25: counts_in over 10,000 word documents: {:?} (debug build)", started.elapsed());
    assert_eq!((counts.len(), counts[0].documents), (1, 10_000));
}

// ---------------------------------------------------------------------------------------------
// The core wave: the sealed reader scope (card T13), the sealed band and unproved sources (the
// ruling "a sealed row is sealed from everyone else, and the Owner opens it"), gate G1's property
// ---------------------------------------------------------------------------------------------

fn in_project(from: Option<u64>, floor: u8) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: project("p"), window: Window { from: from.map(Moment), until: None }, floor }] }
}
/// One body: it is handed Memory's calls and a view, and holds no scope. What it gets: the hits
/// of a search with their scores, and how many records it can list.
fn one_body(view: &dyn View, memory: &dyn core_rows::memory::MemoryCalls) -> (Vec<(RowKey, u32)>, usize) {
    let hits = memory.plain_search(view, &words_query("river"));
    (hits.into_iter().map(|f| (f.hit.row, f.hit.score.to_bits())).collect(), memory.read_rows(view, &TABLE_RECORD, &Filter::default(), 0).len())
}
fn for_reader(reader: &ReaderScope) -> narrowed::ScopedMemory<'static> {
    narrowed::ScopedMemory::for_reader(reader.clone())
}

/// Card T13's test on Memory's side: the promise that a body's search finds and counts only what
/// its reader may see, by the scope the Gate sealed.
#[test]
fn t13_two_readers_at_one_place_with_different_sight_get_different_hits_and_counts_from_the_same_body() {
    let (mut v, mut twin) = (Vault::new(), Vault::new());
    record(&mut v, &human(10), project("p"), "an old letter about the river", vec![], "act-10/1");
    for vault in [&mut v, &mut twin] {
        record(vault, &human(60), project("p"), "a later letter about the river and the mill", vec![], "act-60/1");
    }
    let view = v.view();
    let whole_history = ReaderScope::sealed(in_project(None, 9));
    let since_joining = ReaderScope::sealed(in_project(Some(50), 9));
    let (early, late) = (one_body(&view, &for_reader(&whole_history)), one_body(&view, &for_reader(&since_joining)));
    assert_eq!(late.1, narrowed::scoped::count_rows(&view, &since_joining, &TABLE_RECORD, &Filter::default()), "the count is the list's length");
    assert_eq!((early.0.len(), early.1), (2, 2), "the reader of the whole history finds and counts both");
    assert_eq!((late.0.len(), late.1), (1, 1), "the reader who joined later finds and counts one");
    assert_eq!(late, one_body(&twin.view(), &for_reader(&since_joining)), "narrow before any count: as in a vault that never held the old letter");
    assert_ne!(early.0.iter().find(|h| h.0 == late.0[0].0).map(|h| h.1), Some(late.0[0].1), "and the row both find is scored over two corpora");
    // A body can ask for less of its scope; asking for more changes nothing.
    assert_eq!(one_body(&view, &for_reader(&whole_history.less(project("p"), Some(Moment(50))))), late);
    assert_eq!(one_body(&view, &for_reader(&since_joining.less(whole(), None))), late);
    assert_eq!(one_body(&view, &for_reader(&whole_history.less(project("another"), None))), (vec![], 0));
    assert_eq!(format!("{since_joining:?}"), "ReaderScope(sealed)", "a body cannot read the scope it holds");
    // The door that trusts the view gives the same body every row of the whole view: why it goes.
    assert_eq!(one_body(&view, &narrowed::NarrowedMemory).1, 2);
}

/// The Owner's ruling and SC26, at Memory's read and in its index: a sealed row goes to the reader
/// rule at the sealed band, which only the Owner's scope reaches; a row whose lineage cannot be
/// read is unproved, and nobody is shown it, the Owner included.
#[test]
fn a_sealed_row_is_opened_by_the_owner_alone_and_a_lineage_that_cannot_be_read_admits_no_one() {
    let mut v = Vault::new();
    let source = record(&mut v, &human(10), project("p"), "the memo about the river", vec![], "act-10/1");
    let sealed = record(&mut v, &agent(11), project("p"), "a summary of the memo", vec![source.clone()], "act-11/1");
    let unproved = record(&mut v, &agent(12), project("p"), "another summary of the memo", vec![source.clone()], "act-12/1");
    let b = redact(&v.view(), &kind(KIND_RECORD), &human(20), &source, "the memo, redacted".into()).expect("the source is redacted");
    v.apply(20, b);
    // The second summary's lineage row is damaged in the store: it is there and does not read.
    let damaged = Row { body: vec![0xff, 0xff, 0xff], ..v.view().get(&lineage_key(&unproved)).expect("a lineage row") };
    v.land(21, Batch::new(), vec![(lineage_key(&unproved), damaged)]);
    let view = v.view();
    assert_eq!(presence(&view, &sealed), Some(PresenceState::Sealed));
    assert_eq!(lineage_held(&view, &unproved), Held::Unreadable);
    assert_eq!(lineage_held(&view, &source), Held::Ground);
    let owner = core_scope::reader::reader_scope(id("owner"), Moment(1000), core_scope::reader::Proved::Owner { worlds: &[id("world")] });
    let admin = in_project(None, core_rows::scope::level::RESTRICTED);
    assert!(read_row(&view, &owner, &sealed).is_some(), "the Owner opens the sealed row");
    assert!(read_row(&view, &admin, &sealed).is_none(), "nobody else does");
    assert_eq!(count_rows(&view, &admin, &TABLE_RECORD, &Filter::default()), 1, "and it adds to no count of theirs");
    for reader in [&owner, &admin] {
        assert!(read_row(&view, reader, &source).is_some());
        assert!(read_row(&view, reader, &unproved).is_none(), "unproved sources are refused before any band");
    }
    assert_eq!(count_rows(&view, &owner, &TABLE_RECORD, &Filter::default()), 2);
    // An index entry made for a row whose lineage cannot be read carries an unknown source.
    let mut again = Vault::new();
    again.land(1, Batch::new(), every_row(&view).into_iter().filter(|(k, _)| !k.table.is_under(&index::INDEX_PREFIX)).collect());
    let mut register = core_base::register::RegisterBuilder::new("kind");
    for k in kinds() {
        register.declare(&Name::new("memory"), k.name.clone(), k).expect("a kind of Memory is declared once");
    }
    let owed = index_arrived(&again.view(), &unproved, &register.close());
    again.apply(2, owed);
    assert!(again.view().get(&RowKey::new(index::TABLE_ROW, index::encode_row_key(&unproved))).is_some(), "the row has its index entries");
    assert!(index::search(&again.view(), &owner, &words_query("another summary")).is_empty(), "the index does not give it to the Owner either, before any read back");
}

/// Gate G1's property, on Memory's side first: two records in one batch, and two writes one after
/// the other at one place and level, are all found and all counted, with the scores of a vault
/// where each was written alone.
#[test]
fn g1_two_records_in_one_batch_and_two_writes_one_after_the_other_at_one_place_are_found_and_counted() {
    let texts = [("the river rose", "act-100/1"), ("the river fell", "act-100/2"), ("the river froze", "act-101/1"), ("the river thawed again", "act-102/1")];
    let (alder, _) = writer("writer-a", 0);
    let mut v = Vault::new();
    let snap = v.view();
    v.apply(100, put_for(&snap, &alder, texts[0].0, texts[0].1).and(put_for(&snap, &alder, texts[1].0, texts[1].1)));
    let mut one_by_one = Vault::new();
    for (text, origin) in &texts[..2] {
        let b = put_for(&one_by_one.view(), &alder, text, origin);
        one_by_one.apply(100, b);
    }
    for vault in [&mut v, &mut one_by_one] {
        for (text, origin) in &texts[2..] {
            let b = put_for(&vault.view(), &alder, text, origin);
            vault.apply(100, b);
        }
    }
    let view = v.view();
    let found = plain_search(&view, &sees_all(), &words_query("river"));
    assert_eq!(found.len(), 4, "every record is found");
    assert_eq!(count_rows(&view, &sees_all(), &TABLE_RECORD, &Filter::default()), 4, "and counted");
    assert_eq!(index::counts_in(&view, &BTreeSet::from([TABLE_RECORD])).iter().map(|c| c.documents).sum::<u64>(), 4, "in the index too");
    let scores = |f: Vec<Found>| f.into_iter().map(|f| (f.hit.row, f.hit.score.to_bits())).collect::<Vec<_>>();
    assert_eq!(scores(found), scores(plain_search(&one_by_one.view(), &sees_all(), &words_query("river"))));
    assert_eq!(every_row_unstamped(&view), every_row_unstamped(&one_by_one.view()), "one batch or two commits: the same rows");
}

/// Card T11's first state, TAKEN: in the erase's first commit the mark is written and the live
/// rows, their lineage and their index entries are gone, so no read on this machine gives a
/// reached row, the Owner's included; what the commit leaves holds no content; and it ends in the
/// rows of the two commits it replaces.
/// ME14 and ME16: the mark, the purge of the asked row and the purge of what was derived from it are one
/// commit. ME17: what that commit leaves holds no word of the erased content, and a row the erase does not
/// reach is unchanged. ME18 and ME23: the report of the scrub names what it could not remove, apart from
/// "taken" and from "erased here", and holds no content.
#[test]
fn t11_an_erase_is_taken_in_its_first_commit_and_no_read_gives_a_reached_row_after_it() {
    let filled = || {
        let mut v = Vault::new();
        let memo = record(&mut v, &human(10), project("p"), "the memo about the harbour", vec![], "act-10/1");
        let summary = record(&mut v, &agent(11), project("p"), "a summary of the harbour memo", vec![memo.clone()], "act-11/1");
        let other = record(&mut v, &human(12), project("p"), "a letter about the mill", vec![], "act-12/1");
        (v, memo, summary, other)
    };
    let (mut v, memo, summary, other) = filled();
    let (statement, taken) = erase_taken(&v.view(), &human(20), &memo).expect("the erase is taken");
    assert_eq!(statement.keys(), vec![memo.clone(), summary.clone()], "the asked row and what was derived from it");
    let (_, built_on_the_same_moment) = erase_taken(&v.view(), &human(20), &memo).expect("a second erase built on the same moment");
    let owed: Vec<Name> = taken.wants.iter().filter_map(|w| if let Want::Owe { work, .. } = w { Some(work.clone()) } else { None }).collect();
    assert_eq!(owed, [w::WORK_ERASE_SWEEP, w::WORK_ERASE_CARRY], "the sweep and the carry are owed by the same commit; no purge is owed");
    v.apply(20, taken);
    assert!(v.handle.apply(Change::from_batch(built_on_the_same_moment, &stamp(Moment(20)))).is_err(), "the second is refused as stale");
    let view = v.view();
    let owner = core_scope::reader::reader_scope(id("owner"), Moment(1000), core_scope::reader::Proved::Owner { worlds: &[id("world")] });
    for gone in [&memo, &summary] {
        assert_eq!(presence(&view, gone), Some(PresenceState::ErasedSweepOwed));
        assert!(view.get(gone).is_none() && view.get(&lineage_key(gone)).is_none(), "the live row and its lineage are gone");
        assert!(read_row(&view, &owner, gone).is_none());
    }
    assert!(index::search(&view, &owner, &words_query("harbour memo summary")).is_empty(), "no index entry of a reached row is left");
    assert_eq!(count_rows(&view, &owner, &TABLE_RECORD, &Filter::default()), 1);
    assert!(read_row(&view, &owner, &other).is_some(), "a row the erase does not reach stays");
    let left = every_row(&view);
    for word in ["harbour", "summary"] {
        assert!(left.values().all(|r| !r.body.windows(word.len()).any(|w| w == word.as_bytes())), "what the commit leaves holds no content ({word})");
    }
    let progress = erase_progress(&view, &memo).expect("the erase was taken here");
    assert!(progress.purged && !progress.swept_here && !progress.complete);
    assert_eq!(progress.state, Some(Erased::Taken));
    // ERASED HERE: only after this machine's scrub, and the report names what the scrub left.
    let sweep = core_rows::store::Marker { work: w::WORK_ERASE_SWEEP, key: erase_marker_key(&memo), token: id("token") };
    let left = ["freed blocks of the file system".to_string()];
    let step = sweep_step_scrubbed(&view, &human(30), &sweep, &left).expect("the sweep's step");
    assert!(matches!(step.needs, Needs::StoreImageThrough(_)) && step.confirm_here && step.done, "it is committed after the scrub, and this machine confirms after it");
    let mut swept = Vault::new();
    swept.land(1, Batch::new(), every_row(&view).into_iter().collect());
    swept.apply(30, step.batch);
    let progress = erase_progress(&swept.view(), &memo).expect("the erase");
    assert_eq!((progress.state, progress.left, progress.complete), (Some(Erased::Here), left.to_vec(), false), "erased here is not yet erased in the vault");
    assert!(erase_taken(&view, &human(21), &memo).is_err(), "an erase is taken once");
    // The same rows as the two commits it replaces (the erase begun, then its purge).
    let (mut two, memo, _, _) = filled();
    let (_, begun) = erase_begin(&two.view(), &human(20), &memo).expect("the erase begins");
    two.apply(20, begun);
    let purged = purge(&two.view(), &human(20), &memo).expect("the purge");
    two.apply(20, purged);
    assert_eq!(every_row_unstamped(&view), every_row_unstamped(&two.view()));
}
