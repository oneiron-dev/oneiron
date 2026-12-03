//! Need C-7 (commitments: a promise whose moves are newer claims): a body supersedes a believed claim it may
//! reach, by the old claim's key, with a newer claim of the same kind and subject. The new claim names the old;
//! the old reads as superseded and stays as history. A claim the reader is not shown, one of another kind and
//! one about another subject answer the one word and change nothing.

use super::body_moves::{Vault, human, page, page_kind, whole};
use core_base::register::Name;
use core_memory::words as w;
use core_memory::*;
use core_rows::scope::{Moment, Window};
use core_rows::store::{KindDecl, RowKey, Shape, View};

fn promise_kind() -> KindDecl {
    KindDecl::new(Name::new("test.promise"), core_rows::memory::TABLE_CLAIM, Shape::Claim)
}
fn other_kind() -> KindDecl {
    KindDecl::new(Name::new("test.other"), core_rows::memory::TABLE_CLAIM, Shape::Claim)
}
fn promise(subject: EntityId, value: &str, origin: &str) -> NewClaim {
    NewClaim { subject, predicate: Name::new("test.promises"), value: value.into(), holds: Window::ALWAYS, place: whole(), source: Source::UserStated, stake: Stake::Ordinary, level: 0, written_from: vec![], origin: origin.as_bytes().to_vec() }
}
fn body_of(v: &Vault, key: &RowKey) -> ClaimBody {
    v.view().get(key).and_then(|row| row.body::<ClaimBody>()).expect("the claim reads")
}
fn topic(v: &mut Vault, origin: &str) -> EntityId {
    let (topic, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &page_kind(), &human(10), page(origin, None, vec![])).expect("the topic");
    v.apply(&human(10), batch);
    topic
}

#[test]
fn a_body_supersedes_a_claim_it_is_shown_and_the_new_names_the_old_which_reads_as_superseded() {
    let mut v = Vault::new();
    let (subject, elsewhere) = (topic(&mut v, "act-1/topic"), topic(&mut v, "act-1/elsewhere"));
    let (old, batch) = state_claim(&v.view(), &promise_kind(), &human(20), promise(subject, "by Friday", "act-2/promise")).expect("stated");
    v.apply(&human(20), batch);
    let old_key = claim_key(subject, old);
    let (all, none) = (|_: &RowKey| true, |_: &RowKey| false);
    let refused = |r: Result<(ClaimId, core_rows::store::Batch), core_base::register::Refusal>| r.expect_err("the supersede is refused").word;
    let newer = || promise(subject, "by Monday", "act-3/promise");
    assert_eq!(refused(supersede_claim_shown(&v.view(), &none, &promise_kind(), &human(30), &old_key, newer())), w::NOT_SHOWN, "a claim the reader is not shown");
    assert_eq!(refused(supersede_claim_shown(&v.view(), &all, &other_kind(), &human(30), &old_key, newer())), w::NOT_SHOWN, "a claim of another kind: the same word");
    assert_eq!(refused(supersede_claim_shown(&v.view(), &all, &promise_kind(), &human(30), &old_key, promise(elsewhere, "by Monday", "act-3/promise"))), w::NOT_SHOWN, "a new claim about another subject: the same word");
    assert_eq!(body_of(&v, &old_key).belief, BeliefState::Believed, "no refusal changed it");

    let (new, batch) = supersede_claim_shown(&v.view(), &all, &promise_kind(), &human(30), &old_key, newer()).expect("superseded");
    v.apply(&human(30), batch);
    let (old_body, new_body) = (body_of(&v, &old_key), body_of(&v, &claim_key(subject, new)));
    assert_eq!((new_body.supersedes, new_body.value.as_str()), (Some(old), "by Monday"), "the new claim names the old");
    assert_eq!((old_body.belief, old_body.replaced_by, old_body.value.as_str()), (BeliefState::Replaced, Some(new), "by Friday"), "the old reads as superseded, its words kept");
    assert!(old_body.believed_at(Moment(25)) && !old_body.believed_at(Moment(30)), "kept as history");
}
