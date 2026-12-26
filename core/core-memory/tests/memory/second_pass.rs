//! Memory's second pass: the rows and the index kernels joined. Through a store in memory, as the
//! Gate would apply the batches (and drain the markers at `tick`).

use core_base::fingerprint::{Id, Purpose};
use core_rows::memory::Query;
use core_memory::index::{self, Embedder, VectorFill, WordCount};
use core_rows::memory::{TABLE_RECORD};
use core_memory::shapes::{KIND_CLAIM, KIND_RECORD};
use core_memory::words as w;
use core_memory::*;
use core_base::register::{Name, Register, RegisterBuilder};
use core_rows::scope::{Moment, Place, Window};
use core_scope::{ScopeValue, Sight};
use core_rows::store::{Batch, Change, DocumentForm, KindDecl, Op, RowKey, Shape, Stamp, View};
use core_store::{Snapshot, Store, WriteHandle};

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
    NewRecord {
        place,
        text: text.into(),
        fields: Default::default(),
        source: Source::Observed,
        level: 0,
        written_from: from,
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    }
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

#[test]
fn memory_claim_is_vector_indexed_stored_f16_and_purged_on_erase() {
    use index::{IndexedRow, StoredVector, TextEntry, VectorEncoding, WORK_VECTOR};

    let mut v = Vault::new();
    let subject = entity(&mut v, &human(1), whole(), "Alder");
    let kind = kind(KIND_CLAIM);
    assert!(kind.indexed.words && kind.indexed.vector && !kind.indexed.graph);
    let value = "cedar garden";
    let mut proposal = new_claim(subject, "prefers.tree", value, "act-2/1");
    proposal.source = Source::Generated;
    proposal.stake = Stake::Critical;
    let (id, row) = claim(&mut v, &agent(2), proposal);
    let key = index::encode_row_key(&row);
    let text = index::text_key(&key);
    let vector = index::vector_key(&key);
    let node = index::node_key(&Letters.space(), &key);
    let absent = |v: &Vault| {
        let view = v.view();
        assert!(list_of(&view, &row).is_none());
        assert!(view.get(&text).is_none());
        assert!(view.get(&vector).is_none());
        assert!(view.get(&node).is_none());
        assert!(!view.owes_for(&WORK_VECTOR, &key));
    };
    absent(&v);
    v.apply(&human(3), index_arrived(&v.view(), &row, &register()));
    absent(&v);

    let accepted = accept_claim(&v.view(), &kind, &human(4), subject, id).unwrap();
    v.apply(&human(4), accepted);
    let owed = |v: &Vault| {
        let view = v.view();
        let entry: TextEntry = view.get(&text).unwrap().read().unwrap();
        assert_eq!(entry.of.row, row);
        assert_eq!(entry.text, value, "the live value verified by the Gate");
        assert_eq!(entry.fingerprint, index::text_fingerprint(value));
        assert!(view.owes_for(&WORK_VECTOR, &key));
        assert!(view.get(&vector).is_none());
    };
    owed(&v);
    v.tick(5);
    let raw = v.view().get(&vector).unwrap();
    type Tagged = (u8, u8, IndexedRow, Id, Id, StoredVector);
    let (tag, version, owner, fingerprint, space, stored): Tagged =
        postcard::from_bytes(&raw.body).unwrap();
    assert_eq!((tag, version, stored.encoding()), (0, 2, VectorEncoding::F16));
    assert_eq!(owner.row, row);
    assert_eq!(fingerprint, index::text_fingerprint(value));
    assert_eq!(space, Letters.space());
    let full = Letters.embed(value).unwrap();
    assert_eq!(stored, StoredVector::encode(&full, VectorEncoding::F16));
    let prefix = index::mrl_prefix_space(space, full.len(), 3);
    for (vector, space) in [(full, space), (stored.prefix(3), prefix)] {
        let query = Query {
            vector: Some(vector),
            vector_space: Some(space),
            limit: 1,
            ..Query::default()
        };
        let hits = index::search(&v.view(), &sees(&[whole()]), &query);
        assert_eq!(hits[0].row, row);
    }

    v.apply(&human(6), archive(&v.view(), &human(6), &row).unwrap());
    absent(&v);
    v.apply(&human(7), restore(&v.view(), &row).unwrap());
    v.tick(8); // Drain WORK_INDEX_OWED through index_arrived.
    owed(&v);
    v.tick(9);
    assert!(v.view().get(&vector).is_some() && v.view().get(&node).is_some());
    erase_fully(&mut v, &row, 10);
    absent(&v);

    let stated = new_claim(subject, "prefers.flower", "daisy", "act-12/1");
    let (_, other) = claim(&mut v, &human(12), stated);
    let encoded = index::encode_row_key(&other);
    assert!(v.view().owes_for(&WORK_VECTOR, &encoded));
    v.tick(13);
    assert!(v.view().get(&index::vector_key(&encoded)).is_some());
    let gone = delete(&v.view(), &human(14), &other, DeleteCause::Asked).unwrap();
    v.apply(&human(14), gone);
    for table in [index::TABLE_TEXT, index::TABLE_VECTOR, index::TABLE_VECTOR_NODE] {
        assert!(v.view().scan(&table, b"").is_empty());
    }
}

#[test]
fn memory_claim_is_vector_indexed_stored_f16_and_purged_on_erase() {
    use index::{IndexedRow, StoredVector, TextEntry, VectorEncoding, WORK_VECTOR};

    let mut v = Vault::new();
    let subject = entity(&mut v, &human(1), whole(), "Alder");
    let kind = kind(KIND_CLAIM);
    assert!(kind.indexed.words && kind.indexed.vector && !kind.indexed.graph);
    let value = "cedar garden";
    let mut proposal = new_claim(subject, "prefers.tree", value, "act-2/1");
    proposal.source = Source::Generated;
    proposal.stake = Stake::Critical;
    let (id, row) = claim(&mut v, &agent(2), proposal);
    let key = index::encode_row_key(&row);
    let text = index::text_key(&key);
    let vector = index::vector_key(&key);
    let node = index::node_key(&Letters.space(), &key);
    let absent = |v: &Vault| {
        let view = v.view();
        assert!(list_of(&view, &row).is_none());
        assert!(view.get(&text).is_none());
        assert!(view.get(&vector).is_none());
        assert!(view.get(&node).is_none());
        assert!(!view.owes_for(&WORK_VECTOR, &key));
    };
    absent(&v);
    v.apply(&human(3), index_arrived(&v.view(), &row, &register()));
    absent(&v);

    let accepted = accept_claim(&v.view(), &kind, &human(4), subject, id).unwrap();
    v.apply(&human(4), accepted);
    let owed = |v: &Vault| {
        let view = v.view();
        let entry: TextEntry = view.get(&text).unwrap().read().unwrap();
        assert_eq!(entry.of.row, row);
        assert_eq!(entry.text, value, "the live value verified by the Gate");
        assert_eq!(entry.fingerprint, index::text_fingerprint(value));
        assert!(view.owes_for(&WORK_VECTOR, &key));
        assert!(view.get(&vector).is_none());
    };
    owed(&v);
    v.tick(5);
    let raw = v.view().get(&vector).unwrap();
    type Tagged = (u8, u8, IndexedRow, Id, Id, StoredVector);
    let (tag, version, owner, fingerprint, space, stored): Tagged =
        postcard::from_bytes(&raw.body).unwrap();
    assert_eq!((tag, version, stored.encoding()), (0, 2, VectorEncoding::F16));
    assert_eq!(owner.row, row);
    assert_eq!(fingerprint, index::text_fingerprint(value));
    assert_eq!(space, Letters.space());
    let full = Letters.embed(value).unwrap();
    assert_eq!(stored, StoredVector::encode(&full, VectorEncoding::F16));
    let prefix = index::mrl_prefix_space(space, full.len(), 3);
    for (vector, space) in [(full, space), (stored.prefix(3), prefix)] {
        let query = Query {
            vector: Some(vector),
            vector_space: Some(space),
            limit: 1,
            ..Query::default()
        };
        let hits = index::search(&v.view(), &sees(&[whole()]), &query);
        assert_eq!(hits[0].row, row);
    }

    v.apply(&human(6), archive(&v.view(), &human(6), &row).unwrap());
    absent(&v);
    v.apply(&human(7), restore(&v.view(), &row).unwrap());
    v.tick(8); // Drain WORK_INDEX_OWED through index_arrived.
    owed(&v);
    v.tick(9);
    assert!(v.view().get(&vector).is_some() && v.view().get(&node).is_some());
    erase_fully(&mut v, &row, 10);
    absent(&v);

    let stated = new_claim(subject, "prefers.flower", "daisy", "act-12/1");
    let (_, other) = claim(&mut v, &human(12), stated);
    let encoded = index::encode_row_key(&other);
    assert!(v.view().owes_for(&WORK_VECTOR, &encoded));
    v.tick(13);
    assert!(v.view().get(&index::vector_key(&encoded)).is_some());
    let gone = delete(&v.view(), &human(14), &other, DeleteCause::Asked).unwrap();
    v.apply(&human(14), gone);
    for table in [index::TABLE_TEXT, index::TABLE_VECTOR, index::TABLE_VECTOR_NODE] {
        assert!(v.view().scan(&table, b"").is_empty());
    }
}

// ---------------------------------------------------------------------------------------------
// Item 2: one upkeep for a whole batch (the tests that failed before)
// ---------------------------------------------------------------------------------------------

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
    let reached = core_memory::contact::contacts_for_address(&v.view(), "address-of-the-bank");
    assert_eq!(reached, vec![c]);
}
