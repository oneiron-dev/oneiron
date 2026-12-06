//! The erase of ONE edit of an entity's document (the core audit of 2 Dec 2026, memory finding 4): the entity stays,
//! and its index entry is built again in the commit of the erase, from the document as it reads without the edit.

use super::body_moves::{Vault, everyone, human, id, page, page_kind, record, record_kind, whole};
use super::erased_with::register;
use core_memory::shapes::{KIND_ERASE_MARK, TABLE_DOCUMENT};
use core_memory::*;
use core_rows::memory::Query;
use core_rows::scope::Moment;
use core_rows::store::{KindDecl, Row, RowKey, Stamp, View, Want};

/// A pack's kind of entity with a text document, indexed by its words and by a vector (which keeps the whole text).
fn note_kind() -> KindDecl {
    let mut kind = page_kind();
    kind.indexed.vector = true;
    kind
}

/// An entity whose document reads "the heron stands zebra-quartz": the last word by an edit written from `source`.
fn note_with_an_edit_from(v: &mut Vault, source: &RowKey) -> (EntityId, RowKey) {
    let (entity, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &note_kind(), &human(20), page("act-2/note", Some("the heron stands"), vec![])).expect("the note");
    v.apply(&human(20), batch);
    let change = DocumentChange { offset: 16, remove: 0, insert: " zebra-quartz".into(), source: Source::UserStated, written_from: vec![source.clone()] };
    let batch = edit_document(&v.view(), &note_kind(), &human(30), entity, change).expect("the edit");
    v.apply(&human(30), batch);
    let edit = v.view().scan(&TABLE_DOCUMENT, &entity.0.to_stored()).into_iter().map(|(key, _)| RowKey::new(TABLE_DOCUMENT, key)).next_back().expect("the edit's row");
    (entity, edit)
}

fn found(v: &Vault, word: &str) -> Vec<RowKey> {
    plain_search(&v.view(), &everyone(), &Query { words: Some(word.into()), limit: 5, ..Query::default() }).into_iter().map(|f| f.hit.row).collect()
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

/// ME-8, "the erase removes the row from every index in the same transaction as the purge", for an edit: its words
/// are in its ENTITY's entry (the postings, and the whole text beside the vector).
#[test]
fn an_erase_of_one_edit_builds_the_entitys_index_entry_again() {
    let kinds = register(kinds().into_iter().chain([note_kind()]).collect());
    // By lineage: the erase of the record the edit was written from reaches the edit.
    let mut v = Vault::new();
    let source = record(&mut v, 10, "a sighting", "act-1/1");
    let (entity, edit) = note_with_an_edit_from(&mut v, &source);
    assert!(found(&v, "zebra-quartz") == [entity_key(entity)] && index_holds(&v, b"zebra-quartz"));
    let (statement, batch) = erase_taken_with(&v.view(), &kinds, &human(40), &source).expect("the erase");
    assert!(statement.keys().contains(&edit) && !statement.keys().contains(&entity_key(entity)), "the erase reaches the edit and not its entity");
    v.apply(&human(40), batch);
    assert_the_entry_was_built_again(&v, entity);

    // By its own key, in the two commits of an erase begun and purged.
    let mut v = Vault::new();
    let source = record(&mut v, 10, "a sighting", "act-1/1");
    let (entity, edit) = note_with_an_edit_from(&mut v, &source);
    let (_, begun) = erase_begin(&v.view(), &human(40), &edit).expect("the erase begins");
    v.apply(&human(40), begun);
    assert!(found(&v, "zebra-quartz").is_empty() && !index_holds(&v, b"zebra-quartz"), "the first commit already takes the emptied edit's words out of the index");
    let purged = purge(&v.view(), &human(41), &edit).expect("the purge");
    v.apply(&human(41), purged);
    assert_the_entry_was_built_again(&v, entity);

    // The twin: a DELETE of the edit by its key. The index holds only rows that are shown.
    let mut v = Vault::new();
    let source = record(&mut v, 10, "a sighting", "act-1/1");
    let (entity, edit) = note_with_an_edit_from(&mut v, &source);
    let (_, deleted) = delete_with(&v.view(), &kinds, &human(40), &edit, DeleteCause::Asked).expect("the delete");
    v.apply(&human(40), deleted);
    assert_the_entry_was_built_again(&v, entity);
}

/// The same promise on a machine the erase ARRIVES at: the edit goes here, and the entity's entry is built again in
/// the commit that takes the mark in.
#[test]
fn an_erase_of_one_edit_that_arrives_builds_the_entitys_index_entry_again() {
    let mut v = Vault::new();
    let source = record(&mut v, 10, "a sighting", "act-1/1");
    let (entity, _) = note_with_an_edit_from(&mut v, &source);
    let mark = Mark::Erased { at: Moment(40), case: source.clone(), stage: PresenceState::ErasedSweepOwed, detail: Some(EraseCase { reach: vec![source.clone()], ..EraseCase::default() }), kind: None };
    let sender = Stamp { who: id("a"), when: Moment(40), basis: id("a-act"), machine: id("a") };
    let row = Row { kind: KIND_ERASE_MARK, place: whole(), stamp: sender, body: core_memory::stored::bytes(&mark), readers: None };
    let arrived = erase_arrived(&v.view(), &mark_key_of(&source), &row, MarkLanding::InBatch).expect("the erase arrives");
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

/// The promise "an entity that is shown is found by the words that stand" after a seal and then an erase (the second
/// reading of 2 Dec 2026, MED 1): the seal of an edit took the entity's entry out; when the sealed edit goes (the
/// erase of its source reaches it, or a delete by its key), the commit owes the entity's entry and the tick builds
/// it. Before the mend nothing was owed, and the entity was found by no word until someone wrote it again.
#[test]
fn an_entity_whose_sealed_edit_goes_is_owed_its_index_entry_and_is_found_again() {
    let kinds = register(kinds().into_iter().chain([note_kind()]).collect());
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

/// The same promise where TWO edits are sealed: while one sealed edit stays, the entity stays out of the index as
/// that seal left it, and no row of the index holds a word of it; the entry is owed when the last sealed edit goes.
#[test]
fn an_entity_is_owed_its_index_entry_only_when_no_sealed_edit_of_its_document_stays() {
    let kinds = register(kinds().into_iter().chain([note_kind()]).collect());
    let mut v = Vault::new();
    let (first, second) = (record(&mut v, 10, "a sighting", "act-1/1"), record(&mut v, 11, "a second sighting", "act-1/2"));
    let (entity, first_edit) = note_with_an_edit_from(&mut v, &first);
    let change = DocumentChange { offset: 29, remove: 0, insert: " opal-finch".into(), source: Source::UserStated, written_from: vec![second.clone()] };
    let edited = edit_document(&v.view(), &note_kind(), &human(31), entity, change).expect("the second edit");
    v.apply(&human(31), edited);
    for (at, source) in [(40, &first), (41, &second)] {
        let redacted = redact(&v.view(), &record_kind(), &human(at), source, "taken back".into()).expect("the source is redacted");
        v.apply(&human(at), redacted);
    }
    let owed = Want::Owe { work: index::WORK_INDEX_OWED, key: index::encode_row_key(&entity_key(entity)) };

    let (_, one_gone) = delete_with(&v.view(), &kinds, &human(50), &first_edit, DeleteCause::Asked).expect("the first sealed edit is deleted");
    assert!(!one_gone.wants.contains(&owed), "nothing is owed while the other sealed edit stays");
    v.apply(&human(50), one_gone);
    assert!(found(&v, "heron").is_empty() && !index_holds(&v, b"opal-finch"), "the entity stays out, and the index holds no word of the edit that is still sealed");

    let (_, both_gone) = erase_taken_with(&v.view(), &kinds, &human(60), &second).expect("the erase of the second source reaches the second edit");
    assert!(both_gone.wants.contains(&owed), "the commit that takes the last sealed edit owes the entry");
    v.apply(&human(60), both_gone);
    let built = index_arrived(&v.view(), &entity_key(entity), &kinds);
    v.apply(&human(61), built);
    assert_eq!(found(&v, "heron"), [entity_key(entity)], "the entity is found again by the words that stand");
    assert!(!index_holds(&v, b"opal-finch") && !index_holds(&v, b"zebra-quartz"), "and by no word of an edit that went");
}

/// The same promise on a machine the erase or the delete ARRIVES at (the second reading of the second fan-out run,
/// MED 3): an edit is sealed here, then the erase mark of its source arrives, or the delete mark of the edit. The
/// commit that takes the mark in owes the entity's entry, and the tick's move builds it: the entity is found again
/// by the words that stand, and by no word of the edit that went.
#[test]
fn an_arriving_erase_or_delete_of_a_sealed_edit_owes_its_entitys_index_entry_and_the_entity_is_found_again() {
    let kinds = register(kinds().into_iter().chain([note_kind()]).collect());
    for by_erase in [true, false] {
        let mut v = Vault::new();
        let source = record(&mut v, 10, "a sighting", "act-1/1");
        let (entity, edit) = note_with_an_edit_from(&mut v, &source);
        let redacted = redact(&v.view(), &record_kind(), &human(40), &source, "taken back".into()).expect("the source is redacted");
        v.apply(&human(40), redacted);
        assert!(presence(&v.view(), &edit) == Some(PresenceState::Sealed) && found(&v, "heron").is_empty(), "the edit is sealed and its entity is out of the index");

        let sender = Stamp { who: id("a"), when: Moment(50), basis: id("a-act"), machine: id("a") };
        let arriving = |kind, mark: &Mark| Row { kind, place: whole(), stamp: sender, body: core_memory::stored::bytes(mark), readers: None };
        let arrived = if by_erase {
            let mark = Mark::Erased { at: Moment(50), case: source.clone(), stage: PresenceState::ErasedSweepOwed, detail: Some(EraseCase { reach: vec![source.clone()], ..EraseCase::default() }), kind: None };
            erase_arrived_with(&v.view(), &kinds, &mark_key_of(&source), &arriving(KIND_ERASE_MARK, &mark), MarkLanding::InBatch).expect("the erase of the source arrives")
        } else {
            let mark = Mark::Deleted { at: Moment(50), by_retention: false, parts: Vec::new(), kind: None };
            delete_arrived_with(&v.view(), &kinds, &mark_key_of(&edit), &arriving(core_memory::shapes::KIND_DELETE_MARK, &mark), MarkLanding::InBatch).expect("the delete of the edit arrives")
        };
        assert!(arrived.reach.iter().any(|reached| reached.key == edit), "the arriving mark reaches the sealed edit here (by an erase: {by_erase})");
        let owed = Want::Owe { work: index::WORK_INDEX_OWED, key: index::encode_row_key(&entity_key(entity)) };
        assert!(arrived.batch.wants.contains(&owed), "the commit that takes the mark in owes the entity's entry (by an erase: {by_erase})");
        v.apply(&human(50), arrived.batch);
        let built = index_arrived(&v.view(), &entity_key(entity), &kinds);
        v.apply(&human(51), built);
        assert_the_entry_was_built_again(&v, entity);
    }
}
