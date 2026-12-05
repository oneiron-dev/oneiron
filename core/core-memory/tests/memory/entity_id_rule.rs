//! Need SLATE-CR-6: the id of an entity from its kind and its origin is ONE pure function of the contract
//! (`core_rows::memory::entity_id`, named again by `core_pack_api::rows`), the one Memory's put uses, so a pack
//! finds an entity by its origin without spelling the rule again.

use super::body_moves::{Vault, human, page, page_kind};
use core_memory::*;
use core_rows::store::RowKey;

/// The door: the id Memory's put of an entity answers is the contract's `entity_id` of the same kind and origin, and
/// the entity stands at that id's key; another origin gives another id.
#[test]
fn memorys_put_of_an_entity_and_the_contracts_entity_id_give_the_one_id() {
    let mut v = Vault::new();
    let (put, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &page_kind(), &human(10), page("act-1/page", None, vec![])).expect("the page");
    v.apply(&human(10), batch);
    let found = core_rows::memory::entity_id(&page_kind().name, b"act-1/page");
    assert_eq!(put, found, "the put and the contract's function agree");
    assert!(core_rows::memory::read_entity(&v.view(), &found).is_some(), "the entity stands at the id the function gives");
    assert_ne!(core_rows::memory::entity_id(&page_kind().name, b"act-2/page"), found, "another origin is another entity");
}
