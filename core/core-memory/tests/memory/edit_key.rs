//! The key of a new edit of a document after one edit was erased (the core audit of 2 Dec 2026, memory findings 5
//! and 8): its number is past every number that stands and past every key of its writer that carries a mark.

use super::body_moves::{Vault, human, id, page, page_kind};
use core_memory::shapes::TABLE_DOCUMENT;
use core_memory::*;
use core_rows::store::{Change, RowKey, Stamp, View};

fn edit(v: &mut Vault, at: u64, entity: EntityId, insert: &str) -> Result<RowKey, String> {
    let change = DocumentChange { offset: 0, remove: 0, insert: insert.into(), source: Source::UserStated, written_from: vec![] };
    let before: Vec<Vec<u8>> = v.view().scan(&TABLE_DOCUMENT, &entity.0.to_stored()).into_iter().map(|(key, _)| key).collect();
    let batch = edit_document(&v.view(), &page_kind(), &human(at), entity, change).map_err(|refusal| refusal.word.to_string())?;
    let stamp = Stamp { who: human(at).writer.id, when: human(at).at, basis: id("act"), machine: id("machine") };
    v.handle.apply(Change::from_batch(batch, &stamp)).map_err(|e| format!("{e:?}"))?;
    let new = v.view().scan(&TABLE_DOCUMENT, &entity.0.to_stored()).into_iter().map(|(key, _)| key).find(|key| !before.contains(key)).expect("a new edit row");
    Ok(RowKey::new(TABLE_DOCUMENT, new))
}
fn note(v: &mut Vault) -> EntityId {
    let (entity, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &page_kind(), &human(10), page("act-1/note", None, vec![])).expect("the note");
    v.apply(&human(10), batch);
    entity
}
fn erase(v: &mut Vault, at: u64, key: &RowKey) {
    let (_, batch) = erase_taken(&v.view(), &human(at), key).expect("the erase");
    v.apply(&human(at), batch);
}

/// ME-4 ("a deleted row is never made again") and "an erase mark absorbs every other state" for an edit's key.
#[test]
fn an_edit_after_an_erased_edit_gets_a_new_key_and_goes_with_its_entity() {
    // Edits 0, 1, 2; edit 1 erased: the next edit must commit (today: its key is the standing edit 2's, refused stale).
    let mut v = Vault::new();
    let entity = note(&mut v);
    let keys: Vec<RowKey> = (0..3).map(|n| edit(&mut v, 20 + n, entity, "words ").expect("an edit")).collect();
    erase(&mut v, 30, &keys[1]);
    assert!(edit(&mut v, 40, entity, "late ").is_ok(), "the document is not frozen by the erase of one edit");
    assert_eq!(document_text(&v.view(), entity), "late words words ", "and the new edit is the last one applied");

    // Edits 0, 1; edit 1 erased: the next edit must not take the erased key, and must go with its entity's erase.
    let mut v = Vault::new();
    let entity = note(&mut v);
    let keys: Vec<RowKey> = (0..2).map(|n| edit(&mut v, 20 + n, entity, "words ").expect("an edit")).collect();
    erase(&mut v, 30, &keys[1]);
    let late = edit(&mut v, 40, entity, "late-words ").expect("the next edit");
    assert_ne!(late, keys[1], "a new edit is not written under the key of an erased edit");
    erase(&mut v, 50, &entity_key(entity));
    assert!(v.view().scan(&TABLE_DOCUMENT, &entity.0.to_stored()).is_empty(), "no edit outlives the erase of its entity");

    // The twin, a DELETE of the last edit: its key is not used again either (a deleted row is never made again).
    let mut v = Vault::new();
    let entity = note(&mut v);
    let keys: Vec<RowKey> = (0..2).map(|n| edit(&mut v, 20 + n, entity, "words ").expect("an edit")).collect();
    let batch = delete(&v.view(), &human(30), &keys[1], DeleteCause::Asked).expect("the delete");
    v.apply(&human(30), batch);
    let late = edit(&mut v, 40, entity, "late-words ").expect("the next edit");
    assert_ne!(late, keys[1], "a new edit is not written under the key of a deleted edit");
    assert_eq!(keys::document_key_parts(&late).map(|(_, number, _)| number), Some(2));
}

/// What stays as it was: a document no edit ever left numbers its edits 0, 1, 2 in the order they were written,
/// whoever wrote them, so no key stored before this rule differs from the key the rule gives.
#[test]
fn the_edits_of_a_document_no_edit_ever_left_are_numbered_as_before() {
    let mut v = Vault::new();
    let entity = note(&mut v);
    let numbers: Vec<Option<u64>> = (0..3).map(|n| edit(&mut v, 20 + n, entity, "words ").expect("an edit")).map(|key| keys::document_key_parts(&key).map(|(_, number, _)| number)).collect();
    assert_eq!(numbers, [Some(0), Some(1), Some(2)]);
}

/// One person on two machines, apart (the audit's memory finding 8): each machine numbers its next edit alike and the
/// writer is one, so both write ONE key, and when the machines meet one edit is lost. Not mended in Memory: the key
/// needs a part no second machine uses.
#[test]
#[ignore = "an edit's key needs the machine's id, which the write context does not carry: the Gate's body hands it in first (core audit of 2 Dec 2026, memory finding 8)"]
fn two_edits_by_one_person_on_two_machines_get_two_keys() {
    let (mut a, mut b) = (Vault::new(), Vault::new());
    let (on_a, on_b) = (note(&mut a), note(&mut b));
    assert_eq!(on_a, on_b, "one entity, held by both machines");
    let (first, second) = (edit(&mut a, 20, on_a, "aaa ").expect("the edit on one machine"), edit(&mut b, 21, on_b, "bbb ").expect("the edit on the other"));
    assert_ne!(first, second, "two keys, so both edits stand when the machines meet");
}
