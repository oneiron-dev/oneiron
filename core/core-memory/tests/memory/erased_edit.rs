use super::fixture::{
    Vault, everyone, human, indexed_page_kind, page, record, record_kind, register,
};
use core_memory::shapes::TABLE_DOCUMENT;
use core_memory::*;
use core_rows::scope::Moment;
use core_rows::store::{RowKey, View, Want};

fn note_with_an_edit_from(v: &mut Vault, source: &RowKey) -> (EntityId, RowKey) {
    let note = page("act-2/note", Some("the heron stands"), vec![]);
    let kind = indexed_page_kind();
    let (entity, batch) = put_entity_with_document(&v.view(), &|_| true, &kind, &human(20), note).unwrap();
    v.apply(&human(20), batch);
    let change = DocumentChange {
        offset: 16,
        remove: 0,
        insert: " zebra-quartz".into(),
        source: Source::UserStated,
        written_from: vec![source.clone()],
    };
    let batch = edit_document(&v.view(), &kind, &human(30), entity, change).unwrap();
    v.apply(&human(30), batch);
    let edit = v.view().scan(&TABLE_DOCUMENT, &entity.0.to_stored()).into_iter().map(|(key, _)| RowKey::new(TABLE_DOCUMENT, key)).next_back().expect("the edit's row");
    (entity, edit)
}

fn found(v: &Vault, word: &str) -> Vec<RowKey> {
    v.word_rows(&everyone(), word, None, 5)
}

/// True when a stored row of one of the index's tables holds the bytes.
fn index_holds(v: &Vault, bytes: &[u8]) -> bool {
    let view = v.view();
    view.raw_rows().any(|(key, row)| key.table.is_under(&index::INDEX_PREFIX) && row.body.windows(bytes.len()).any(|window| window == bytes))
}

fn assert_the_entry_was_built_again(v: &Vault, entity: EntityId) {
    assert_eq!(document_text(&v.view(), entity), "the heron stands", "the document reads without the erased edit");
    assert!(found(v, "zebra-quartz").is_empty(), "no search finds the entity by a word of the erased edit");
    assert!(!index_holds(v, b"zebra-quartz"), "no row of the index keeps a word of the erased edit");
    assert_eq!(found(v, "heron"), [entity_key(entity)], "the entity is still found by the words that stand");
}

/// The same promise on a machine the erase ARRIVES at: the edit goes here, and the entity's entry is built again in
/// the commit that takes the mark in.
#[test]
fn an_erase_of_one_edit_that_arrives_builds_the_entitys_index_entry_again() {
    let mut v = Vault::new();
    let source = record(&mut v, 10, "a sighting", "act-1/1");
    let (entity, _) = note_with_an_edit_from(&mut v, &source);
    let (key, row) = super::asked_key::arriving_erase(&source, Moment(40));
    let arrived = erase_arrived(&v.view(), &key, &row, MarkLanding::InBatch).unwrap();
    v.apply(&human(40), arrived.batch);
    assert_the_entry_was_built_again(&v, entity);
}

/// The twin for a SEAL (ME-13, "sealed or withdrawn in the commit that redacts or drops"): an edit written from a
/// record that is redacted, or dropped by retention, is sealed, and its words leave its entity's index entry in
/// that commit: the index holds only what its readers are shown. This holds for the commit of the seal: a LATER
/// write of the entity indexes it again with every edit that reads, the sealed one included, in an entry that
/// carries an unknown source and admits no one (`entity_sources`), so no search finds it while the edit is sealed.
#[test]
fn a_sealed_edit_takes_its_words_out_of_its_entitys_index_entry() {
    for by_retention in [false, true] {
        let mut v = Vault::new();
        let source = record(&mut v, 10, "a sighting", "act-1/1");
        let (_, edit) = note_with_an_edit_from(&mut v, &source);
        let batch = if by_retention { drop_by_retention(&v.view(), &human(40), &source) } else { redact(&v.view(), &record_kind(), &human(40), &source, "taken back".into()) };
        v.apply(&human(40), batch.expect("the source is redacted or dropped"));
        assert_eq!(presence(&v.view(), &edit), Some(PresenceState::Sealed), "the edit is sealed and stays");
        assert!(found(&v, "zebra-quartz").is_empty() && found(&v, "heron").is_empty(), "the entity is found by no word while an edit of its document is sealed");
        assert!(!index_holds(&v, b"zebra-quartz"), "no row of the index keeps a word of the sealed edit (by retention: {by_retention})");
    }
}

#[test]
fn an_entity_whose_sealed_edit_goes_is_owed_its_index_entry_and_is_found_again() {
    let kinds = register(kinds().into_iter().chain([indexed_page_kind()]).collect());
    for by_erase in [true, false] {
        let mut v = Vault::new();
        let source = record(&mut v, 10, "a sighting", "act-1/1");
        let (entity, edit) = note_with_an_edit_from(&mut v, &source);
        let redacted = redact(&v.view(), &record_kind(), &human(40), &source, "taken back".into()).expect("the source is redacted");
        v.apply(&human(40), redacted);
        assert!(presence(&v.view(), &edit) == Some(PresenceState::Sealed) && found(&v, "heron").is_empty(), "the edit is sealed and its entity is out of the index");

        let gone = if by_erase { erase_taken_with(&v.view(), &kinds, &human(50), &source).expect("the erase").1 } else { delete_with(&v.view(), &kinds, &human(50), &edit, DeleteCause::Asked).expect("the delete").1 };
        let owed = Want::Owe { work: index::WORK_INDEX_OWED, key: index::encode_row_key(&entity_key(entity)) };
        assert!(gone.wants.contains(&owed), "the commit that takes the sealed edit owes its entity's entry (by an erase: {by_erase})");
        v.apply(&human(50), gone);
        // The tick drains the marker with the kinds in force.
        let built = index_arrived(&v.view(), &entity_key(entity), &kinds);
        v.apply(&human(51), built);
        assert_the_entry_was_built_again(&v, entity);
    }
}
