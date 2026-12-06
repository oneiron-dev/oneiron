//! Memory's second pass: the rows and the index kernels joined. Through a store in memory, as the
//! Gate would apply the batches (and drain the markers at `tick`).

use core_base::fingerprint::{Id, Purpose, check_purposes_distinct};
use core_rows::memory::Query;
use core_memory::index::{self, Embedder, VectorFill, WordCount};
use core_rows::memory::{TABLE_CLAIM, TABLE_RECORD};
use core_memory::shapes::{KIND_CLAIM, KIND_EDGE, KIND_RECORD, TABLE_EDGE};
use core_memory::words as w;
use core_memory::*;
use core_base::register::{Name, Register, RegisterBuilder};
use core_rows::scope::{Axis, Moment, Place, Window};
use core_scope::{ScopeValue, Sight};
use core_rows::store::{Batch, Change, DocumentForm, KindDecl, Op, RowKey, Shape, Stamp, View, words as store_words};
use core_store::{Snapshot, Store, WriteHandle};
use std::collections::BTreeSet;

const P: Purpose = Purpose::new("test.memory.second");
fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}

struct Vault {
    store: Store,
    handle: WriteHandle,
}

impl Vault {
    fn new() -> Vault {
        let (store, handle) = Store::open_in_memory();
        Vault { store, handle }
    }
    fn view(&self) -> Snapshot {
        self.store.snapshot()
    }
    fn stamp(at: Moment) -> Stamp {
        Stamp { who: id("alder"), when: at, basis: id("act"), machine: id("machine") }
    }
    fn apply(&mut self, cx: &WriteContext, batch: Batch) {
        self.handle.apply(Change::from_batch(batch, &Vault::stamp(cx.at))).expect("the batch applies");
    }
    /// The Gate's `tick` for the index: every vector filled, every owed entry made.
    fn tick(&mut self, at: u64) {
        for m in self.store.markers(&index::WORK_VECTOR) {
            let mut change = match index::vector_fill(&self.view(), &m.key, &Letters) {
                VectorFill::Filled(b) => Change::from_batch(b, &Vault::stamp(Moment(at))),
                VectorFill::NothingOwed => Change::default(),
                VectorFill::NoAnswer => continue,
            };
            change.ops.push(Op::Clear { work: m.work.clone(), key: m.key.clone(), token: m.token });
            self.handle.apply(change).expect("a fill applies");
        }
        for m in self.store.markers(&index::WORK_INDEX_OWED) {
            let row = index::decode_row_key(&m.key).expect("the marker names a row");
            let mut change = Change::from_batch(index_arrived(&self.view(), &row, &register()), &Vault::stamp(Moment(at)));
            change.ops.push(Op::Clear { work: m.work.clone(), key: m.key.clone(), token: m.token });
            self.handle.apply(change).expect("the owed entries apply");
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

fn new_record(place: Place, text: &str, from: Vec<RowKey>, origin: &str) -> NewRecord {
    NewRecord { place, text: text.into(), fields: Default::default(), source: Source::Observed, level: 0, written_from: from, origin: origin.as_bytes().to_vec() }
}
fn record(v: &mut Vault, cx: &WriteContext, place: Place, text: &str, from: Vec<RowKey>, origin: &str) -> RowKey {
    let (rid, b) = put_record(&v.view(), &kind(KIND_RECORD), cx, new_record(place, text, from, origin)).expect("the record is put");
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
fn claim(v: &mut Vault, cx: &WriteContext, new: NewClaim) -> (ClaimId, RowKey) {
    let subject = new.subject;
    let (cid, b) = state_claim(&v.view(), &kind(KIND_CLAIM), cx, new).expect("the claim is stated");
    v.apply(cx, b);
    (cid, claim_key(subject, cid))
}
fn erase_fully(v: &mut Vault, key: &RowKey, at: u64) {
    let (_, b) = erase_begin(&v.view(), &human(at), key).unwrap();
    v.apply(&human(at), b);
    let b = purge(&v.view(), &human(at + 1), key).unwrap();
    v.apply(&human(at + 1), b);
}
fn words(text: &str, limit: usize) -> Query {
    Query { words: Some(text.to_string()), limit, ..Query::default() }
}
fn index_is_empty(view: &Snapshot) -> bool {
    index::INDEX_TABLES.iter().all(|t| view.scan(t, b"").is_empty())
}
/// The counts of a table's partitions, summed from the word documents (fourth pass: no shared count row).
fn counts(view: &Snapshot, table: &Name) -> Vec<WordCount> {
    index::counts_in(view, &std::collections::BTreeSet::from([table.clone()]))
}
fn list_of(view: &Snapshot, key: &RowKey) -> Option<index::RowEntries> {
    view.get(&RowKey::new(index::TABLE_ROW, index::encode_row_key(key)))?.read()
}

// ---------------------------------------------------------------------------------------------
// Item 1: narrow before any count, exactly
// ---------------------------------------------------------------------------------------------

/// A vault of visible rows in `a`, a source in `b`, and (when `derived`) a row in `a` derived from
/// the source whose words match the query best.
fn search_vault(derived: bool) -> Vault {
    let mut v = Vault::new();
    let (a, b) = (project("a"), project("b"));
    record(&mut v, &human(10), a, "the river runs north past the mill", vec![], "act-10/1");
    record(&mut v, &human(11), a, "river mill road", vec![], "act-11/1");
    record(&mut v, &human(12), a, "a quiet road by the mill", vec![], "act-12/1");
    let s = record(&mut v, &human(13), b, "notes from the mill in b", vec![], "act-13/1");
    if derived {
        record(&mut v, &agent(20), a, "river river mill north mill", vec![s], "act-20/1");
    }
    v.tick(30);
    v
}

#[test]
fn item_1_a_derived_row_whose_source_the_reader_may_not_see_adds_nothing_to_any_hit_count_or_score() {
    let (with, without) = (search_vault(true), search_vault(false));
    let (a, b) = (project("a"), project("b"));
    let query = Query { words: Some("river mill north".into()), vector: Letters.embed("river mill"), limit: 10, ..Query::default() };
    // The source in b is hidden by place; or by window (b only from 15 on: the source was written at 13).
    for scope in [sees(&[a]), reader(vec![sight(a, None, None), sight(b, Some(15), None)])] {
        let hits = index::search(&with.view(), &scope, &query);
        assert_eq!(hits, index::search(&without.view(), &scope, &query), "same hits, same scores, bit for bit");
        assert_eq!(plain_search(&with.view(), &scope, &query), plain_search(&without.view(), &scope, &query));
        for limit in [1, 2] {
            let cut = Query { limit, ..query.clone() };
            let found = plain_search(&with.view(), &scope, &cut);
            assert_eq!(found.len(), limit, "a hidden row takes no slot of the cut");
            assert_eq!(found, plain_search(&without.view(), &scope, &cut));
        }
    }
    // The test can tell: a reader who sees the source finds the derived row first, and every score moves.
    let both = sees(&[a, b]);
    let seen = index::search(&with.view(), &both, &query);
    assert_ne!(seen, index::search(&without.view(), &both, &query));
    let derived = record_key(record_id(&KIND_RECORD, b"act-20/1"));
    assert_eq!(plain_search(&with.view(), &both, &words("river", 1))[0].hit.row, derived);
}

// ---------------------------------------------------------------------------------------------
// Every index entry admits a reader only where the scoped read shows the row
// ---------------------------------------------------------------------------------------------

#[test]
fn every_index_entry_admits_a_reader_only_where_the_read_shows_the_row() {
    let mut v = Vault::new();
    let (a, b) = (project("a"), project("b"));
    let r = record(&mut v, &human(10), a, "a plain record", vec![], "act-10/1");
    let s = record(&mut v, &human(11), b, "a source in b", vec![], "act-11/1");
    record(&mut v, &agent(12), a, "derived from b", vec![s.clone()], "act-12/1");
    let e = entity(&mut v, &human(13), whole(), "Alder");
    let (c1, _) = claim(&mut v, &human(14), new_claim(e, "test.lives_in", "Kyoto", "act-14/1"));
    // Closed at 50: the old claim is stamped again, and so are its entries.
    let (_, sup) = supersede_claim(&v.view(), &kind(KIND_CLAIM), &human(50), c1, new_claim(e, "test.lives_in", "Osaka", "act-50/1")).unwrap();
    v.apply(&human(50), sup);
    let (c3, _) = claim(&mut v, &human(15), new_claim(e, "test.age", "forty", "act-15/1"));
    let wd = withdraw_claim(&v.view(), &human(55), e, c3).unwrap();
    v.apply(&human(55), wd);
    // An edit of Alder's document from b's words: the entity's entry carries the edit and its source.
    let edit = DocumentChange { offset: 0, remove: 0, insert: "notes".into(), source: Source::UserStated, written_from: vec![s.clone()] };
    let x = edit_document(&v.view(), &note_kind(), &human(16), e, edit).unwrap();
    v.apply(&human(16), x);
    let f = entity(&mut v, &human(17), whole(), "Birch");
    let edge = NewEdge { from: e, to: f, relation: Name::new("test.knows"), weight: 1.0, place: a, level: 0, written_from: vec![] };
    let x = put_edge(&v.view(), &kind(KIND_EDGE), &human(18), edge).unwrap();
    v.apply(&human(18), x);
    let archived = record(&mut v, &human(19), a, "archived words", vec![], "act-19/1");
    let x = archive(&v.view(), &human(60), &archived).unwrap();
    v.apply(&human(60), x);
    let restored = record(&mut v, &human(20), a, "restored words", vec![], "act-20/1");
    let x = archive(&v.view(), &human(61), &restored).unwrap();
    v.apply(&human(61), x);
    let x = restore(&v.view(), &restored).unwrap();
    v.apply(&human(62), x);
    let erasing = record(&mut v, &human(21), a, "being erased", vec![], "act-21/1");
    let (_, x) = erase_begin(&v.view(), &human(63), &erasing).unwrap();
    v.apply(&human(63), x);
    let red = record(&mut v, &human(22), a, "call 555-0100", vec![], "act-22/1");
    let sealed = record(&mut v, &agent(23), a, "the number is 555-0100", vec![red.clone()], "act-23/1");
    let x = redact(&v.view(), &kind(KIND_RECORD), &human(64), &red, "call [redacted]".into()).unwrap();
    v.apply(&human(64), x);
    v.tick(70);

    let view = v.view();
    for gone in [&archived, &erasing, &sealed] {
        assert!(list_of(&view, gone).is_none(), "an archived, erasing or sealed row holds no entry");
    }
    assert!(list_of(&view, &restored).is_some() && list_of(&view, &r).is_some(), "a restored row's entries were owed and made");
    let readers = [
        sees(&[whole()]),
        sees(&[a]),
        sees(&[b]),
        reader(vec![sight(whole(), Some(30), None)]),
        reader(vec![sight(whole(), None, Some(30))]),
        reader(vec![sight(whole(), Some(15), Some(52))]),
        reader(vec![sight(a, None, None), sight(b, Some(12), None)]),
    ];
    let mut checked = 0;
    for table in [TABLE_RECORD, TABLE_CLAIM, TABLE_ENTITY, TABLE_EDGE] {
        for (k, _) in view.scan(&table, b"") {
            let key = RowKey::new(table.clone(), k);
            let list = list_of(&view, &key);
            for scope in &readers {
                let read = read_row(&view, scope, &key).is_some();
                let indexed = list.as_ref().is_some_and(|l| l.of.admitted(scope));
                assert!(!indexed || read, "{table}: an entry admits a reader the read does not");
                if table != TABLE_ENTITY && list.is_some() {
                    assert_eq!(indexed, read, "{table}: the entry and the read differ");
                }
                checked += 1;
            }
        }
    }
    assert!(checked > 50);
    // The entity whose document holds words of the source in b (written at 11) is found by no word,
    // its label included, by a reader who sees it but not that source (TRIAL[memory-17]).
    let after_the_source = reader(vec![sight(whole(), Some(13), None)]);
    assert!(read_row(&view, &after_the_source, &entity_key(e)).is_some());
    assert!(plain_search(&view, &after_the_source, &words("alder", 5)).is_empty());
    assert_eq!(plain_search(&view, &sees(&[whole()]), &words("alder notes", 5))[0].hit.row, entity_key(e));
}

// ---------------------------------------------------------------------------------------------
// Item 2: one upkeep for a whole batch (the tests that failed before)
// ---------------------------------------------------------------------------------------------

#[test]
fn memory_index_1_a_delete_that_takes_two_rows_of_one_partition_out_counts_both() {
    let mut v = Vault::new();
    let e = entity(&mut v, &human(1), whole(), "Alder");
    let f = entity(&mut v, &human(2), whole(), "Birch");
    claim(&mut v, &human(3), new_claim(e, "test.lives_in", "Kyoto", "act-3/1"));
    claim(&mut v, &human(4), new_claim(e, "test.age", "forty", "act-4/1"));
    claim(&mut v, &human(5), new_claim(f, "test.lives_in", "Nara", "act-5/1"));
    assert_eq!(counts(&v.view(), &TABLE_CLAIM)[0].documents, 3);
    // One batch takes Alder and both of her claims out: both claims count.
    let b = delete(&v.view(), &human(6), &entity_key(e), DeleteCause::Asked).unwrap();
    v.apply(&human(6), b);
    let left = counts(&v.view(), &TABLE_CLAIM);
    assert_eq!((left.len(), left[0].documents), (1, 1), "two joined per-row removals counted one row of two");
}

#[test]
fn memory_index_1_a_purge_of_a_source_and_two_rows_derived_from_it_leaves_no_index_row() {
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "the source", vec![], "act-10/1");
    record(&mut v, &agent(11), whole(), "first summary", vec![r.clone()], "act-11/1");
    record(&mut v, &agent(12), whole(), "second summary", vec![r.clone()], "act-12/1");
    v.tick(13);
    let derived = counts(&v.view(), &TABLE_RECORD).into_iter().find(|c| !c.sources.is_empty()).unwrap();
    assert_eq!(derived.documents, 2, "the two derived rows share a partition");
    erase_fully(&mut v, &r, 20);
    assert!(index_is_empty(&v.view()), "every entry and every count is gone (ME-8)");
}

#[test]
fn memory_index_1_a_redaction_that_seals_two_derived_rows_counts_both_out() {
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "call 555-0100", vec![], "act-10/1");
    record(&mut v, &agent(11), whole(), "the number", vec![r.clone()], "act-11/1");
    record(&mut v, &agent(12), whole(), "a number again", vec![r.clone()], "act-12/1");
    let b = redact(&v.view(), &kind(KIND_RECORD), &human(13), &r, "call [redacted]".into()).unwrap();
    v.apply(&human(13), b);
    let left = counts(&v.view(), &TABLE_RECORD);
    assert_eq!((left.len(), left[0].documents, left[0].sources.len()), (1, 1, 0), "only the redacted row is counted");
}

// ---------------------------------------------------------------------------------------------
// Item 3: one list per sort
// ---------------------------------------------------------------------------------------------

#[test]
fn kinds_words_purposes_and_work_hold_the_whole_crate() {
    let ks = kinds();
    let names: BTreeSet<Name> = ks.iter().map(|k| k.name.clone()).collect();
    assert_eq!(names.len(), ks.len(), "each kind once");
    assert!(index::index_kinds().iter().all(|k| names.contains(&k.name)), "the index's kinds are in kinds()");
    let ps = purposes();
    let labelled: Vec<(&str, Purpose)> = ps.iter().map(|p| ("memory", *p)).collect();
    check_purposes_distinct(&labelled).expect("each purpose once");
    assert!(index::INDEX_PURPOSES.iter().all(|p| ps.contains(p)) && ps.contains(&EntityId::PURPOSE));
    let ws = core_memory::words();
    assert_eq!(ws.iter().collect::<BTreeSet<_>>().len(), ws.len());
    assert!(ws.contains(&w::ID_FROM_CONTENT));
    let work = w::work();
    assert!(work.contains(&index::WORK_VECTOR) && work.contains(&index::WORK_INDEX_OWED) && work.contains(&w::WORK_ERASE_PURGE));
}

// ---------------------------------------------------------------------------------------------
// Item 4: for Replica
// ---------------------------------------------------------------------------------------------

#[test]
fn mark_key_of_names_the_key_where_a_rows_mark_stands() {
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "x", vec![], "act-10/1");
    let b = archive(&v.view(), &human(11), &r).unwrap();
    v.apply(&human(11), b);
    assert!(v.view().get(&archive_key_of(&r)).is_some());
    let b = delete(&v.view(), &human(12), &r, DeleteCause::Asked).unwrap();
    v.apply(&human(12), b);
    let stored: Mark = v.view().get(&mark_key_of(&r)).unwrap().read().unwrap();
    assert_eq!(Some(stored), mark_of(&v.view(), &r));
}

#[test]
fn index_arrived_makes_a_stored_rows_entries_from_its_key_alone() {
    let mut a = Vault::new();
    let (pa, pb) = (project("a"), project("b"));
    let s = record(&mut a, &human(10), pb, "the source in b", vec![], "act-10/1");
    let d = record(&mut a, &agent(11), pa, "river words derived", vec![s.clone()], "act-11/1");
    let e = entity(&mut a, &human(12), pa, "Alder");
    let edit = DocumentChange { offset: 0, remove: 0, insert: "river notes".into(), source: Source::UserStated, written_from: vec![] };
    let x = edit_document(&a.view(), &note_kind(), &human(13), e, edit).unwrap();
    a.apply(&human(13), x);

    // Machine B takes the rows in as Replica lands them (stamped, no index entries), then drains
    // the markers with `index_arrived`.
    let mut b = Vault::new();
    let view = a.view();
    let mut ops = Vec::new();
    for table in [TABLE_RECORD, TABLE_ENTITY, core_memory::shapes::TABLE_DOCUMENT, core_memory::shapes::TABLE_LINEAGE] {
        for (k, row) in view.scan(&table, b"") {
            ops.push(Op::Put { key: RowKey::new(table.clone(), k), row });
        }
    }
    b.handle.apply(Change { expects: Vec::new(), ops }).unwrap();
    assert!(index_is_empty(&b.view()), "arrived without entries");
    let edit_key = b.view().scan(&core_memory::shapes::TABLE_DOCUMENT, b"").pop().map(|(k, _)| RowKey::new(core_memory::shapes::TABLE_DOCUMENT, k)).unwrap();
    for key in [&s, &d, &edit_key] {
        let batch = index_arrived(&b.view(), key, &register());
        b.handle.apply(Change::from_batch(batch, &Vault::stamp(Moment(20)))).unwrap();
    }
    let both = sees(&[pa, pb]);
    let found: BTreeSet<RowKey> = plain_search(&b.view(), &both, &words("river", 10)).into_iter().map(|f| f.hit.row).collect();
    assert_eq!(found, BTreeSet::from([d.clone(), entity_key(e)]), "the derived record, and the entity through its edit");
    assert!(plain_search(&b.view(), &sees(&[pa]), &words("derived", 10)).is_empty(), "it carries its source's marks");
    // A row that arrived after its source was erased here is sealed, and gets no entry.
    let mut c = Vault::new();
    let s2 = record(&mut c, &human(30), whole(), "a source", vec![], "act-30/1");
    let mark = SourceMark::Seen { place: whole(), written: Moment(30), level: 0 };
    let lineage = Lineage { written_from: BTreeSet::from([s2.clone()]), sources: [(s2.clone(), mark)].into(), ..Lineage::default() };
    erase_fully(&mut c, &s2, 31);
    let late_key = record_key(record_id(&KIND_RECORD, b"act-40/1"));
    let landed = seal_arrival(&c.view(), &lineage);
    assert!(landed.sealed.is_some());
    let body = RecordBody { text: "late words".into(), fields: Default::default(), writer: agent(40).writer, source: Source::Inferred, level: 0 };
    let batch = Batch::new()
        .put(core_memory::stored::draft(late_key.clone(), KIND_RECORD, whole(), &body))
        .put(core_memory::stored::draft(lineage_key(&late_key), core_rows::memory::KIND_LINEAGE, whole(), &landed));
    c.apply(&agent(40), batch);
    let batch = index_arrived(&c.view(), &late_key, &register());
    assert!(batch.is_empty() && list_of(&c.view(), &late_key).is_none());
}

#[test]
fn a_late_vector_of_an_erased_row_is_refused_like_the_row() {
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "river stones", vec![], "act-10/1");
    v.tick(11);
    let vector = index::vector_key(&index::encode_row_key(&r));
    assert!(v.view().get(&vector).is_some() && admit_way_in(&v.view(), &vector, WayIn::Arrival).is_ok());
    erase_fully(&mut v, &r, 20);
    assert!(v.view().get(&vector).is_none(), "the purge took it out (ME-8)");
    assert_eq!(admit_way_in(&v.view(), &vector, WayIn::Arrival).unwrap_err().word, w::ROW_ERASED, "a copy from another machine is refused");
}

#[test]
fn an_archive_takes_the_entries_out_and_a_restore_owes_them_again() {
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "river stones", vec![], "act-10/1");
    record(&mut v, &human(11), whole(), "river mud", vec![], "act-11/1");
    let all = sees(&[whole()]);
    let before = index::search(&v.view(), &all, &words("river", 10));
    let b = archive(&v.view(), &human(12), &r).unwrap();
    v.apply(&human(12), b);
    assert!(list_of(&v.view(), &r).is_none());
    assert_eq!(index::search(&v.view(), &all, &words("river", 10)).len(), 1, "an archived row counts nowhere");
    let b = restore(&v.view(), &r).unwrap();
    v.apply(&human(13), b);
    assert_eq!(v.store.markers(&index::WORK_INDEX_OWED).len(), 1, "the restore owes the entries");
    v.tick(14);
    assert_eq!(index::search(&v.view(), &all, &words("river", 10)), before);
    assert!(v.store.markers(&index::WORK_INDEX_OWED).is_empty());
}

/// ME24: a completion is added to the erase's case and never written over another machine's: of two built on
/// one moment the second is refused and made again on the case as it stands.
#[test]
fn memory_10_two_confirmations_built_on_one_moment_never_write_over_each_other() {
    let mut v = Vault::new();
    let (m1, m2, m3) = (id("m1"), id("m2"), id("m3"));
    let held = BTreeSet::from([m1, m2, m3]);
    let r = record(&mut v, &human(10), whole(), "x", vec![], "act-10/1");
    erase_fully(&mut v, &r, 20);
    let b = sweep_done(&v.view(), &human(22), &r).unwrap();
    v.apply(&human(22), b);
    let view = v.view();
    let first = confirm_erase(&view, &human(23), &r, m1, &held).unwrap();
    let second = confirm_erase(&view, &human(23), &r, m2, &held).unwrap();
    v.apply(&human(23), first);
    let refused = v.handle.apply(Change::from_batch(second, &Vault::stamp(Moment(23))));
    assert_eq!(refused.unwrap_err().word, store_words::STALE, "the second is refused, not written over the first");
    let again = confirm_erase(&v.view(), &human(24), &r, m2, &held).unwrap();
    v.apply(&human(24), again);
    let (stage, case) = erase_case(&v.view(), &r).unwrap();
    assert_eq!((stage, case.confirmed), (PresenceState::ErasedCompleteOnMachine, BTreeSet::from([m1, m2])));
}

// ---------------------------------------------------------------------------------------------
// Item 6: ME-7 against DESIGN.md 3.5, the reading built (the other is tested in the crate)
// ---------------------------------------------------------------------------------------------

#[test]
fn memory_9_built_a_row_derived_before_the_erase_is_erased_with_its_source() {
    assert_eq!(DERIVED_ON_ERASE, DerivedOnErase::ErasedWithSource);
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "the source", vec![], "act-10/1");
    let d = record(&mut v, &agent(11), whole(), "a summary of it", vec![r.clone()], "act-11/1");
    let statement = erase_statement(&v.view(), &r);
    assert!(statement.reach.iter().any(|x| x.key == d && x.why == Reach::DerivedFrom(r.clone())));
    erase_fully(&mut v, &r, 20);
    assert!(v.view().get(&d).is_none());
    assert!(matches!(mark_of(&v.view(), &d), Some(Mark::Erased { .. })));
}

// ---------------------------------------------------------------------------------------------
// Item 7: what an id may be made from
// ---------------------------------------------------------------------------------------------

#[test]
fn an_id_made_from_the_rows_own_content_is_refused() {
    let mut v = Vault::new();
    let text = "the minutes of the meeting";
    let hash = core_base::fingerprint::file_hash(text.as_bytes());
    let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    let refused = |origin: Vec<u8>| {
        let new = NewRecord { origin, ..new_record(whole(), text, vec![], "") };
        put_record(&v.view(), &kind(KIND_RECORD), &human(10), new).map(|_| ()).unwrap_err().word
    };
    assert_eq!(refused(text.as_bytes().to_vec()), w::ID_FROM_CONTENT, "the content itself");
    assert_eq!(refused(format!("mail:{text}").into_bytes()), w::ID_FROM_CONTENT, "the content inside the origin");
    assert_eq!(refused(hash.to_vec()), w::ID_FROM_CONTENT, "its hash");
    assert_eq!(refused(format!("sha:{hex}").into_bytes()), w::ID_FROM_CONTENT, "its hash as text");
    record(&mut v, &human(10), whole(), text, vec![], "act-10/1");

    let e = entity(&mut v, &human(11), whole(), "Alder");
    let held = state_claim(&v.view(), &kind(KIND_CLAIM), &human(12), new_claim(e, "test.address", "address-at-home", "address-at-home"));
    assert_eq!(held.unwrap_err().word, w::ID_FROM_CONTENT, "a claim's value");
    assert!(state_claim(&v.view(), &kind(KIND_CLAIM), &human(12), new_claim(e, "test.ok", "yes", "act-12/yes")).is_ok(), "short content inside an origin passes");
    for id in [entity_id(&note_kind().name, b"Birch"), EntityId::of(&[b"Birch"])] {
        let made = put_entity(&v.view(), &note_kind(), &human(13), id, whole(), &EntityBody::new(note_kind().name, "Birch"), &[]);
        assert_eq!(made.unwrap_err().word, w::ID_FROM_CONTENT, "an entity's label");
    }
    // A contact is keyed by the person and the address (ARCH-0002); its address claim by the
    // contact's id, so neither id holds its own row's content (TRIAL[memory-16]).
    let new = NewContact { place: whole(), label: "the desk of the bank".into(), address: "address-of-the-bank".into(), source: Source::UserStated, level: 0, origin: b"alder|address-of-the-bank".to_vec() };
    let (c, b) = add_contact(&v.view(), &kind(KIND_CONTACT), &kind(KIND_CLAIM), &human(14), new).unwrap();
    v.apply(&human(14), b);
    let address = core_memory::contact::address_claim(&v.view(), c, b"alder|address-of-the-bank").unwrap();
    assert_eq!(address.value, "address-of-the-bank");
}
