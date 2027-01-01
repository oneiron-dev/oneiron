use super::fixture::{
    Letters, Vault, agent, claim, entity, erase_fully, human, kind, memory_kinds, new_claim,
    new_record, note_kind, record_at as record, sees, whole,
};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_memory::index::{self, Embedder, WordCount};
use core_memory::shapes::{KIND_CLAIM, KIND_RECORD};
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::{Query, TABLE_RECORD};
use core_rows::store::{RowKey, View};
use core_store::Snapshot;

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
    v.apply(&human(3), index_arrived(&v.view(), &row, &memory_kinds()));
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
