//! Need CASE-INDEX-STRIKE: a move of Memory's answers ONE step at each key. A claim indexed by words, withdrawn,
//! is indexed again at the same keys; its batch held a delete and a put at each of them, which the Gate reads as a
//! step beside the move and refuses. The Store keeps the later step, so the one step left lands the same rows.

use super::body_moves::{Vault, human, page_kind, whole};
use core_base::register::Name;
use core_memory::index::{TABLE_DOCUMENT, TABLE_POSTING};
use core_memory::shapes::KIND_CLAIM;
use core_memory::*;
use core_rows::scope::Window;
use core_rows::store::{Batch, KindDecl, RowKey, View, Want};
use std::collections::BTreeSet;

fn claim_kind() -> KindDecl {
    kinds().into_iter().find(|k| k.name == KIND_CLAIM).expect("Memory's claim kind, indexed by words")
}
/// The keys a batch steps at more than once.
fn twice(batch: &Batch) -> Vec<RowKey> {
    let mut seen = BTreeSet::new();
    batch.wants.iter().filter_map(|want| match want {
        Want::Put(d) => Some(d.key.clone()),
        Want::Delete(key) => Some(key.clone()),
        Want::Owe { .. } => None,
    }).filter(|key| !seen.insert(key.clone())).collect()
}
fn index_rows(v: &Vault) -> BTreeSet<RowKey> {
    [TABLE_POSTING, TABLE_DOCUMENT].into_iter().flat_map(|table| v.view().scan(&table, b"").into_iter().map(move |(key, _)| RowKey::new(table.clone(), key))).collect()
}

/// The door: the withdraw of a live claim indexed by words, and a page put again with the same words, each answer a
/// batch with one step at each key; the claim's postings and word document stand after the withdraw as before it.
#[test]
fn a_row_indexed_again_answers_one_step_at_each_key_and_keeps_its_entries() {
    let mut v = Vault::new();
    let subject = entity_id(&page_kind().name, b"act-1/p");
    let page_put = |v: &Vault, at: u64| put_entity(&v.view(), &page_kind(), &human(at), subject, whole(), &EntityBody::new(page_kind().name, "a case of drift"), &[]).expect("the page");
    v.apply(&human(1), page_put(&v, 1));
    let new = NewClaim { subject, predicate: Name::new("test.case"), value: "a long reply drifts into the model's own voice".into(), holds: Window::ALWAYS, place: whole(), source: Source::UserStated, stake: Stake::Ordinary, level: 0, written_from: vec![], origin: b"act-2/c".to_vec() };
    let (id, stated) = state_claim(&v.view(), &claim_kind(), &human(2), new).expect("the claim");
    v.apply(&human(2), stated);
    let before = index_rows(&v);
    assert!(before.iter().any(|key| key.table == TABLE_POSTING), "the claim is indexed by its words");

    let withdrawn = withdraw_claim(&v.view(), &human(3), subject, id).expect("the withdraw");
    assert_eq!(twice(&withdrawn), Vec::<RowKey>::new(), "one step at each key");
    v.apply(&human(3), withdrawn);
    assert_eq!(index_rows(&v), before, "the claim's entries stand, indexed again");

    assert_eq!(twice(&page_put(&v, 4)), Vec::<RowKey>::new(), "the page put again: one step at each key");
}
