//! A body's move at an id where a row stands that the act's view does not give (needs TAKEN-ID-NOT-GIVEN and
//! P2-ENTITY-WITHHELD, one root): Memory's move answers a word of its own before anything is drafted, so the body
//! can choose another id or none, and the commit never meets a batch that expected the key absent.

use super::body_moves::{Vault, everyone, human, page, page_kind, whole};
use core_base::register::{Name, Refusal};
use core_memory::narrowed::ScopedMemory;
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::MemoryCalls;
use core_rows::scope::{ReaderScope, Window};
use core_rows::store::{KindDecl, RowKey, Shape, View};

fn fact_kind() -> KindDecl {
    KindDecl::new(Name::new("test.fact"), core_rows::memory::TABLE_CLAIM, Shape::Claim)
}
fn outcome(subject: EntityId, value: &str, origin: &str) -> NewClaim {
    NewClaim { subject, predicate: Name::new("test.outcome"), value: value.into(), holds: Window::ALWAYS, place: whole(), source: Source::UserStated, stake: Stake::Ordinary, level: 0, written_from: vec![], origin: origin.as_bytes().to_vec() }
}
fn taken(refused: Refusal) -> Refusal {
    assert_eq!(refused.word, w::ID_TAKEN, "{}", refused.why);
    assert!(!refused.why.contains("a member's word") && !refused.why.contains("test."), "the word tells nothing of the row: {}", refused.why);
    refused
}

/// The door: a member's claim stands archived at the id a hearing states its outcome at. Through the pack's door, and
/// through a body's view that does not give the archived row beside the whole view (the Gate's door), the hearing's
/// move answers `memory.id_taken` and drafts nothing; at another id the same move is made. An entity whose id is
/// taken by an archived entity answers the same word, and a reader who could not see that entity the one word.
#[test]
fn a_move_at_an_id_taken_by_a_row_the_act_is_not_given_answers_its_own_word() {
    let mut v = Vault::new();
    let all = |_: &RowKey| true;
    let (meeting, batch) = put_entity_with_document(&v.view(), &all, &page_kind(), &human(10), page("act-1/meeting", None, vec![])).expect("the meeting");
    v.apply(&human(10), batch);
    let given = v.view();
    let (person, batch) = put_entity_with_document(&v.view(), &all, &page_kind(), &human(11), page("act-1/person", None, vec![])).expect("the person");
    v.apply(&human(11), batch);
    let (claim, batch) = state_claim(&v.view(), &fact_kind(), &human(20), outcome(meeting, "a member's word", "hearing/outcome")).expect("the member's claim");
    v.apply(&human(20), batch);
    let batch = archive(&v.view(), &human(21), &claim_key(meeting, claim)).expect("the claim is archived");
    v.apply(&human(21), batch);
    let batch = archive(&v.view(), &human(22), &entity_key(person)).expect("the person is archived");
    v.apply(&human(22), batch);
    let vault = v.view();

    let door = ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(everyone()), SideRows(&vault), Name::new("test"));
    taken(door.state_claim(&vault, &fact_kind(), &human(30), outcome(meeting, "the hearing's word", "hearing/outcome")).expect_err("the id is taken"));
    // The Gate's door: the body's view gives neither archived row; the side rows are the whole view.
    let shown = |key: &RowKey| given.get(key).is_some();
    let gate_view = |new: NewClaim| state_claim_from_shown_admitted(&given, SideRows(&vault), &shown, &|_: &RowKey| false, &fact_kind(), &human(30), new);
    taken(gate_view(outcome(meeting, "the hearing's word", "hearing/outcome")).expect_err("the id is taken"));
    let (_, batch) = gate_view(outcome(meeting, "the hearing's word", "hearing/outcome-2")).expect("another id is free");
    v.apply(&human(30), batch);

    let again = page("act-1/person", None, vec![]);
    taken(put_entity_with_claims_over(&given, SideRows(&vault), &shown, &page_kind(), &human(31), again.clone(), vec![]).expect_err("the entity's id is taken"));
    taken(door.put_entity_with_claims(&vault, &page_kind(), &human(31), again.clone(), vec![]).expect_err("through the pack's door too"));
    // Judged as the erase's word: a reader who could not see the row is answered the one word of a row that cannot
    // be made, as for an erased row it could not see.
    let unseen = put_entity_with_claims_admitted(&given, SideRows(&vault), &shown, &|_, _| false, &|_: &RowKey| false, &page_kind(), &human(31), again, vec![]);
    assert_eq!(unseen.expect_err("the id is taken").word, w::NOT_SHOWN);
}
