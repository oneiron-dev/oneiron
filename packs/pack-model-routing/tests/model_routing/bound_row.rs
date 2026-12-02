//! The row the fill of a walk's rung is bound to. The place's fill turn ONLY where the call named that row
//! (`ActInput::binds`: a caller that is held first, so that one yes carries the walk's fills); the offer's own row
//! everywhere else. The offer's row travels: a change of it on another machine ends a fill held here at the yes.

use super::fillers::*;
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::decls::grant::{Holder, Reach};
use pack_model_routing::forms::{CallAnswered, CallKind, FailureClass, OfferRow, PaidBy, PassedOver, Provider, RowsChanged, Unable};
use pack_model_routing::{kinds, verbs, words};

fn asks_first(pack: &'static str) -> Offered {
    Offered { asks_first: true, ..offered(pack, serves) }
}

fn offer_row(pack: &str, wire_model: &str, outside_agent: bool) -> OfferRow {
    OfferRow { name: offer_of(pack), model: format!("family/{pack}"), provider: pack.to_string(), wire_model: wire_model.to_string(), kinds: vec![CallKind::Generate], paid: PaidBy::Free, outside_agent }
}

/// A second machine of the vault and a person who keeps the catalogue: let in on the first machine as a steward
/// of the world, and carried over to the second by an exchange.
fn second_machine_and_keeper(vault: &mut proofs_host::Vault) -> (proofs_host::Vault, proofs_host::LetIn) {
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    let keeper = vault.let_in("keeper-a", None);
    vault.give(Holder::person(keeper.person), Some(core_pack_api::decls::grant::roles::STEWARD), &[], Reach::At(home()));
    vault.exchange_with(&mut second);
    (second, keeper)
}

/// The offer's row put ON THE SECOND MACHINE by the keeper; then the two machines exchange.
fn put_on_the_second(vault: &mut proofs_host::Vault, second: &mut proofs_host::Vault, keeper: &proofs_host::LetIn, row: &OfferRow) {
    let _ = proofs_host::done(second.call_as(&keeper.key, verbs::OFFER_PUT, row, home()), &verbs::OFFER_PUT);
    vault.exchange_with(second);
    vault.exchange_with(second);
}

// Two machines of one vault, under the default asking policy, for a member whose call names no row. The rung's fill
// is held on the first machine; on the SECOND the Owner marks the offer as an outside agent, or changes it; the two
// exchange. The fill is bound to the offer's row, which travelled: the Owner's yes on the first machine sends NO
// request, and after a change the call ends `model.offer_changed`, never with the word of a request that may have left.
#[test]
fn an_offer_marked_or_changed_on_another_machine_while_a_rungs_fill_is_held_here_ends_the_fill_at_the_yes_with_no_request() {
    for change in ["marked", "changed"] {
        let mut vault = vault_with(&[asks_first("filler-a")]);
        let (mut second, keeper) = second_machine_and_keeper(&mut vault);
        let member = vault.let_in("member-a", Some(home()));
        let held = vault.call_as(&member.key, verbs::GENERATE, &chat(), home());
        let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("{change}: the call waits on its rung's held fill: {held:?}") };
        let row = if change == "marked" { offer_row("filler-a", &model_of("filler-a"), true) } else { offer_row("filler-a", "another-wire-model", false) };
        put_on_the_second(&mut vault, &mut second, &keeper, &row);
        let (mut receipts, mut refusals) = vault.ticks_and_refusals(8);
        let (more_receipts, more_refusals) = vault.confirm_every_open_ask();
        receipts.extend(more_receipts);
        refusals.extend(more_refusals);
        assert_eq!(requests_at(&mut vault, "filler-a"), 0, "{change}: NO request under the offer as it was: {refusals:?}");
        assert!(receipts.iter().all(|receipt| !(receipt.call == waiting.call && receipt.end == ReceiptEnd::Applied)), "{change}: the call that waited is not served: {receipts:?}");
        assert!(refusals.iter().any(|refusal| refusal.word == words::OFFER_CHANGED) && refusals.iter().all(|refusal| refusal.word != words::NOT_CONFIRMED), "{change}: nothing left, and the word says so: {refusals:?}");
        assert!(vault.open_asks().is_empty(), "{change}: no ask stands");
    }
}

// TODAY'S GAP of a call that NAMED the fill turn (the need MR-10: rows that only end a held fill). The rung's fill
// is bound to the turn, a row of the first machine alone; the mark put on the second machine puts no turn of the
// first. After the exchange the Owner's yes sends the request under the offer as it was. The answer of an offer
// marked since is not taken: the call is not served by it.
#[test]
fn today_a_rung_whose_call_named_the_fill_turn_is_not_ended_by_a_mark_put_on_another_machine_and_the_yes_sends_its_request() {
    let mut vault = vault_with(&[asks_first("filler-a")]);
    let (mut second, keeper) = second_machine_and_keeper(&mut vault);
    let member = vault.let_in("member-a", Some(home()));
    let held = vault.call(Some(member.key), verbs::GENERATE, naming_the_turn(&chat(), home()), home());
    let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("the call waits on its rung's held fill: {held:?}") };
    put_on_the_second(&mut vault, &mut second, &keeper, &offer_row("filler-a", &model_of("filler-a"), true));
    let (mut receipts, _) = vault.ticks_and_refusals(8);
    receipts.extend(vault.confirm_every_open_ask().0);
    assert_eq!(requests_at(&mut vault, "filler-a"), 1, "today the request leaves under the offer as it was");
    assert!(receipts.iter().all(|receipt| !(receipt.call == waiting.call && receipt.end == ReceiptEnd::Applied)), "the answer of an offer marked since is not taken: {receipts:?}");
}

// One machine, a member whose call names no row. The offer's own row changed while the fill is held: the yes sends
// nothing. TODAY'S COST of the binding to the offer's row (the need MR-10): a PROVIDER's row changed while the fill
// is held does not end it, and the yes sends the request made from the provider's row as it was. (A call that names
// the turn is ended by both: `held_fill`.)
#[test]
fn a_call_that_named_no_row_is_ended_by_a_change_of_its_offers_row_while_its_fill_is_held_and_today_not_by_a_change_of_the_providers_row() {
    for (change, requests) in [("offer", 0), ("provider", 1)] {
        let mut vault = vault_with(&[asks_first("filler-a")]);
        let member = vault.let_in("member-a", Some(home()));
        let held = vault.call_as(&member.key, verbs::GENERATE, &chat(), home());
        assert!(matches!(held, CallAnswer::Held { .. }), "{change}: the call waits on its rung's held fill: {held:?}");
        let changed: RowsChanged = if change == "offer" {
            vault.owner(verbs::OFFER_PUT, &offer_row("filler-a", "another-wire-model", false), home())
        } else {
            let row: Provider = rows_in_form::<Provider>(&mut vault, &kinds::PROVIDER).into_iter().find(|row| row.name == "filler-a").expect("the provider's row");
            vault.owner(verbs::PROVIDER_PUT, &Provider { base_path: "/v2".to_string(), ..row }, home())
        };
        assert_eq!(changed.put, 1, "{change}: the row is changed while the fill is held");
        let (_, mut refusals) = vault.ticks_and_refusals(8);
        refusals.extend(vault.confirm_every_open_ask().1);
        assert_eq!(requests_at(&mut vault, "filler-a"), requests, "{change}: {refusals:?}");
        assert_eq!(refusals.iter().any(|refusal| refusal.word == words::OFFER_CHANGED), requests == 0, "{change}: {refusals:?}");
    }
}

// THE WALK'S WORD after a rung whose fill was dropped. Under the default asking policy, for a member who calls: the
// first offer's filler asks first, and the offer's row is changed while its fill is held. The yes sends nothing
// there: the rung ends `model.offer_changed`, and the walk HANDS ON as for an offer that rests: the next offer
// serves the call with one request, and the answer names the first offer as passed over with nothing sent.
#[test]
fn a_walk_whose_rung_ended_offer_changed_hands_on_and_the_next_offer_serves_with_no_request_at_the_changed_offer() {
    let mut vault = vault_with(&[asks_first("filler-a"), offered("filler-b", serves)]);
    let member = vault.let_in("member-a", Some(home()));
    let held = vault.call_as(&member.key, verbs::GENERATE, &chat(), home());
    let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("the call waits on rung one's held fill: {held:?}") };
    let changed: RowsChanged = vault.owner(verbs::OFFER_PUT, &offer_row("filler-a", "another-wire-model", false), home());
    assert_eq!(changed.put, 1, "the first offer's row is changed while its fill is held");
    let (_, mut refusals) = vault.ticks_and_refusals(8);
    refusals.extend(vault.confirm_every_open_ask().1);
    assert!(refusals.iter().all(|refusal| refusal.word == words::OFFER_CHANGED), "only the rung that waited ends refused, with the word of a fill that was not done: {refusals:?}");
    let answer: CallAnswered = kept_answer_of(&mut vault, waiting.call).expect("the call that waited is served");
    assert_eq!((answer.served.offer.clone(), answer.served.passed_over), (offer_of("filler-b"), vec![PassedOver { offer: offer_of("filler-a"), why: Unable::Failed(FailureClass::NotSent) }]));
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (0, 1), "nothing under the old offer, one request at the next");
}

// THE MARKED RUNG whose fill's outcome is known. Under the default asking policy, for a member who calls inside a
// facet of the world. While rung one waits on its held fill, its offer is marked as an outside agent by a row of the
// facet's own (the fill is bound to the world's row, which stands): the yes sends the request, and it is answered.
// The rule of the mark stands: a walk takes no answer of an offer marked since. The outcome is known, so the rung
// does not end `model.not_confirmed`: it ends with the word of the mark, the walk passes the offer over as a marked
// one (the eleventh variant) and the next offer serves.
#[test]
fn a_rung_whose_offer_was_marked_while_it_waited_and_whose_fill_was_answered_ends_with_the_word_of_the_mark_and_the_walk_passes_it_over_and_the_next_offer_serves() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    let facet = core_pack_api::rows::scope::Place { facet: core_pack_api::rows::scope::Axis::One(Id::of(Purpose::new("model-routing.tests"), &[b"a-facet"])), ..home() };
    let mut vault = vault_with(&[asks_first("filler-a"), offered("filler-b", serves)]);
    let member = vault.let_in("member-a", Some(home()));
    let held = vault.call_as(&member.key, verbs::GENERATE, &chat(), facet);
    let CallAnswer::Held { receipt: waiting, .. } = held else { panic!("the call waits on rung one's held fill: {held:?}") };
    let put: RowsChanged = vault.owner(verbs::OFFER_PUT, &offer_row("filler-a", &model_of("filler-a"), true), facet);
    assert_eq!(put.put, 1, "the mark is put in the facet while the rung waits");
    let (_, mut refusals) = vault.ticks_and_refusals(8);
    refusals.extend(vault.confirm_every_open_ask().1);
    refusals.extend(vault.ticks_and_refusals(8).1);
    assert!(!refusals.is_empty() && refusals.iter().all(|refusal| refusal.word == words::OFFER_OUTSIDE_AGENT), "the rung ends with the word of the mark, never as not confirmed: {refusals:?}");
    let answer: CallAnswered = kept_answer_of(&mut vault, waiting.call).expect("the call that waited is served");
    assert_eq!((answer.served.offer.clone(), answer.served.passed_over), (offer_of("filler-b"), vec![PassedOver { offer: offer_of("filler-a"), why: Unable::OutsideAgent }]));
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 1), "the request the yes sent, whose answer is not taken, and the next offer's one");
}
