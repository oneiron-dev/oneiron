//! A word that tells a row stood at a key is told only to a reader who could have seen that row: at an entity's key
//! a delete closed (`memory.row_deleted`), as for an erase, and at a claim's id taken by a row the act is not given
//! (`memory.id_taken`), as at an entity's. Every other reader hears the one word `memory.not_shown`.

use super::body_moves::{Vault, human, page, page_kind};
use core_base::register::Name;
use core_memory::words as w;
use core_memory::*;
use core_rows::scope::Window;
use core_rows::store::{KindDecl, RowKey, Shape, View};

fn fact_kind() -> KindDecl {
    KindDecl::new(Name::new("test.fact"), core_rows::memory::TABLE_CLAIM, Shape::Claim)
}
fn outcome(subject: EntityId, origin: &str) -> NewClaim {
    NewClaim { subject, predicate: Name::new("test.outcome"), value: "a word".into(), holds: Window::ALWAYS, place: super::body_moves::whole(), source: Source::UserStated, stake: Stake::Ordinary, level: 0, written_from: vec![], origin: origin.as_bytes().to_vec() }
}

/// The door: a deleted entity's key answers `memory.row_deleted` only where the door's judgement could see the row;
/// a claim's id taken by an archived claim answers `memory.id_taken` only there; else both answer `memory.not_shown`.
#[test]
fn a_deleted_entity_and_a_taken_claim_id_are_told_only_to_a_reader_who_could_see_the_row() {
    let mut v = Vault::new();
    let all = |_: &RowKey| true;
    let (gone, batch) = put_entity_with_document(&v.view(), &all, &page_kind(), &human(10), page("act-1/gone", None, vec![])).expect("an entity");
    v.apply(&human(10), batch);
    let (meeting, batch) = put_entity_with_document(&v.view(), &all, &page_kind(), &human(11), page("act-1/meeting", None, vec![])).expect("the meeting");
    v.apply(&human(11), batch);
    let given = v.view();
    let (claim, batch) = state_claim(&v.view(), &fact_kind(), &human(20), outcome(meeting, "hearing/outcome")).expect("a claim");
    v.apply(&human(20), batch);
    let batch = archive(&v.view(), &human(21), &claim_key(meeting, claim)).expect("the claim is archived");
    v.apply(&human(21), batch);
    let batch = delete(&v.view(), &human(22), &entity_key(gone), DeleteCause::Asked).expect("the entity is deleted");
    v.apply(&human(22), batch);
    let vault = v.view();
    let shown = |key: &RowKey| given.get(key).is_some() && vault.get(key).is_some();
    let none = |_: &RowKey| false;

    let again = || page("act-1/gone", None, vec![]);
    let entity_word = |seen: bool| put_entity_with_claims_admitted(&vault, SideRows(&vault), &shown, &|_, _| seen, &none, &page_kind(), &human(30), again(), vec![]).expect_err("the key is closed").word;
    assert_eq!(entity_word(true), w::ROW_DELETED, "a reader who could see the deleted entity");
    assert_eq!(entity_word(false), w::NOT_SHOWN, "a reader who could not");

    let claim_word = |seen: bool| state_claim_from_shown_for(&given, SideRows(&vault), &shown, &|_, _| seen, &none, &fact_kind(), &human(31), outcome(meeting, "hearing/outcome")).expect_err("the id is taken").word;
    assert_eq!(claim_word(true), w::ID_TAKEN, "a reader who could see the archived claim");
    assert_eq!(claim_word(false), w::NOT_SHOWN, "a reader who could not");
}
