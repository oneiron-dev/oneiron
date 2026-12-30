//! A filler that asks a person first: the attempt WAITS on its held fill and the walk waits on the attempt, so the
//! Owner's yes has an act to hand the answer to, and no ask stands for a fill nobody waits for.
//!
//! THE POLICY OF EVERY DOOR HERE: the DEFAULT asking policy, for a MEMBER who calls. The caller's own verb is
//! reversible work and is not held for itself; only the filler's entry, a one-way send, asks (the Owner's own call
//! is not asked about at all: his fill runs at once). A caller that is itself held first (a pack's job under the
//! default policy) may now wait on a held act below it (the Gate's held acts in depth). An attempt makes no
//! nested call of its own.

use super::fillers::*;
use core_gate::types::{CallAnswer, ReceiptEnd};
use pack_model_routing::forms::{AttemptAnswered, AttemptAsked, CallKind, SlotAnswer};
use pack_model_routing::{verbs, words};
use proofs_host::{refused};

fn limited_then_serves(n: u64, at: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    if n == 0 { rate_limited(n, at) } else { serves(n, at) }
}

// Under the default asking policy, for a member who calls. An attempt that waited asks the core for its fill before
// the rows decide (`CoreCalls::fill_outcome`): the offer began to rest DURING the hold (the Owner's own attempt,
// which nobody is asked about, was rate limited), and the member's attempt still reads the answer of the request
// the yes sent.
#[test]
fn an_offer_that_began_to_rest_while_an_attempts_fill_was_held_does_not_lose_the_answer_of_the_request_the_yes_sent() {
    let mut vault = vault_with(&[Offered { asks_first: true, ..offered("filler-b", limited_then_serves) }]);
    let member = vault.let_in("member-a", Some(home()));
    let asked = AttemptAsked { offer: offer_of("filler-b"), kind: CallKind::Generate, call: chat(), ends_when_held: false };
    let held = vault.call_as(&member.key, verbs::ATTEMPT_FREE, &asked, home());
    let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("the attempt waits on its filler's held entry: {held:?}") };
    let limited: AttemptAnswered = vault.owner(verbs::ATTEMPT_FREE, &asked, home());
    assert!(matches!(limited.answer, SlotAnswer::Failed(_)), "the Owner's attempt was rate limited: {limited:?}");
    let resting = refused(vault.owner_answer(verbs::ATTEMPT_FREE, &asked, home()));
    assert_eq!(resting.word, words::OFFER_COOLING, "the offer rests now: {resting}");
    let receipts = vault.confirm_the_one_open_ask();
    assert_eq!(receipts.iter().filter(|receipt| receipt.call == waiting.call && receipt.end == ReceiptEnd::Applied).count(), 1, "the attempt that waited read its answer and is done: {receipts:?}");
    assert_eq!(requests_at(&mut vault, "filler-b"), 2, "the Owner's request and the one the yes sent");
}

#[test]
fn walk_honors_nobody_waits_when_a_filler_would_hold_and_waits_when_false() {
    let offer = Offered {
        asks_first: true,
        asks_and_keeps_no_answer: true,
        ..offered("filler-b", serves)
    };
    let mut vault = vault_with(&[offer]);
    let _: pack_model_routing::forms::RowsChanged = vault.owner(verbs::HERE_REPORT, &(), home());
    let member = vault.let_in("member-a", Some(home()));

    let mut no_wait = chat();
    no_wait.nobody_waits = true;
    let call = vault.call_as(&member.key, verbs::GENERATE_UNKEPT, &no_wait, home());
    let refused_call = refused(call);
    assert_eq!(
        refused_call.word,
        pack_model_routing::forms::FailureClass::RouteRefused.word()
    );
    assert!(vault.open_asks().is_empty(), "nobody_waits: true must leave no open ask");
    assert_eq!(requests_at(&mut vault, "filler-b"), 0, "nothing sent when caller does not wait");

    let mut waits = chat();
    waits.nobody_waits = false;
    let held = vault.call_as(&member.key, verbs::GENERATE_UNKEPT, &waits, home());
    let CallAnswer::Held { receipt: waiting, .. } = held else {
        panic!("nobody_waits: false must wait on the held filler: {held:?}");
    };
    let receipts = vault.confirm_the_one_open_ask();
    assert_eq!(
        receipts
            .iter()
            .filter(|r| r.call == waiting.call && r.end == ReceiptEnd::Applied)
            .count(),
        1,
        "awaited walk finishes after confirmation: {receipts:?}"
    );
    assert_eq!(requests_at(&mut vault, "filler-b"), 1);
}
