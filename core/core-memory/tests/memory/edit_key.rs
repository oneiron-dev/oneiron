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
