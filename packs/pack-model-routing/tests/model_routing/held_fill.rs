//! A member’s call can wait for the owner to approve a one-way send.
use super::fillers::*;
use core_gate::types::{CallAnswer, ReceiptEnd};
use pack_model_routing::forms::{AttemptAnswered, SlotAnswer};
use pack_model_routing::{verbs, words};
use proofs_host::refused;

fn limited_then_serves(n: u64, at: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    if n == 0 { rate_limited(n, at) } else { serves(n, at) }
}

// A concurrent owner call can cool the offer before approval. The waiting
// member must still receive the answer of the fill that approval sent.
#[test]
fn an_offer_that_began_to_rest_while_an_attempts_fill_was_held_does_not_lose_the_answer_of_the_request_the_yes_sent() {
    let mut vault =
        vault_with(&[Offered { asks_first: true, keeps_answer: true, ..offered("filler-b", limited_then_serves) }]);
    let member = vault.let_in("member-a", Some(home()));
    let asked = attempt_at("filler-b");
    let held = vault.call_as(&member.key, verbs::ATTEMPT_FREE, &asked, home());
    let CallAnswer::Held { receipt: waiting, .. } = held else {
        panic!("the attempt waits on its filler's held entry: {held:?}")
    };
    let limited: AttemptAnswered = vault.owner(verbs::ATTEMPT_FREE, &asked, home());
    assert!(matches!(limited.answer, SlotAnswer::Failed(_)), "the Owner's attempt was rate limited: {limited:?}");
    let resting = refused(vault.owner_answer(verbs::ATTEMPT_FREE, &asked, home()));
    assert_eq!(resting.word, words::OFFER_COOLING, "the offer rests now: {resting}");
    let receipts = vault.confirm_the_one_open_ask();
    assert_eq!(
        receipts.iter().filter(|receipt| receipt.call == waiting.call && receipt.end == ReceiptEnd::Applied).count(),
        1,
        "the attempt that waited read its answer and is done: {receipts:?}"
    );
    assert_eq!(requests_at(&mut vault, "filler-b"), 2, "the Owner's request and the one the yes sent");
}

#[test]
fn walk_honors_nobody_waits_when_a_filler_would_hold_and_waits_when_false() {
    let offer = Offered { asks_first: true, ..offered("filler-b", serves) };
    let mut vault = vault_with(&[offer]);
    let _: pack_model_routing::forms::RowsChanged = vault.owner(verbs::HERE_REPORT, &(), home());
    let member = vault.let_in("member-a", Some(home()));

    let mut no_wait = chat();
    no_wait.nobody_waits = true;
    let call = vault.call_as(&member.key, verbs::GENERATE_UNKEPT, &no_wait, home());
    let refused_call = refused(call);
    assert_eq!(refused_call.word, pack_model_routing::forms::FailureClass::RouteRefused.word());
    assert!(vault.open_asks().is_empty(), "nobody_waits: true must leave no open ask");
    assert_eq!(requests_at(&mut vault, "filler-b"), 0, "nothing sent when caller does not wait");

    let held = vault.call_as(&member.key, verbs::GENERATE_UNKEPT, &chat(), home());
    let CallAnswer::Held { receipt: waiting, .. } = held else {
        panic!("nobody_waits: false must wait on the held filler: {held:?}");
    };
    let receipts = vault.confirm_the_one_open_ask();
    assert_eq!(
        receipts.iter().filter(|r| r.call == waiting.call && r.end == ReceiptEnd::Applied).count(),
        1,
        "awaited walk finishes after confirmation: {receipts:?}"
    );
    assert_eq!(requests_at(&mut vault, "filler-b"), 1);
}
