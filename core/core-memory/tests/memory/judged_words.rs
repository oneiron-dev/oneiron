use super::fixture::{Vault, fact_kind, human, new_claim, page, page_kind};
use core_memory::words as w;
use core_memory::*;
use core_rows::store::{RowKey, View};

fn outcome(subject: EntityId, origin: &str) -> NewClaim {
    new_claim(subject, "test.outcome", "a word", origin)
}

#[test]
fn a_deleted_entity_and_a_taken_claim_id_are_told_only_to_a_reader_who_could_see_the_row() {
    let mut v = Vault::new();
    let gone = v.open_page(10, page("act-1/gone", None, vec![]));
    let meeting = v.open_page(11, page("act-1/meeting", None, vec![]));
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
