//! Ruling R1 of the Gate's chain for a caller who is HELD FIRST (the lead's finding on landing 44): a person let in
//! with no role and given the hub's three powers calls `model.generate`; the call is held for its one ask, and the
//! Owner's yes carries the hub's own walk below it (`model.bind`, `model.attempt.free`, the fill): no second ask.
//! The call names the place's fill turn, the row the attempt's fill is bound to (`ActInput::binds`, need
//! BOUND-KEYS): a row bound that the ask did not carry asks again.

use super::fillers::*;
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use pack_model_routing::verbs;

#[test]
fn a_caller_held_first_is_asked_once_and_the_yes_carries_the_hubs_own_walk_below_it() {
    let mut vault = vault_with(&[offered("filler-a", serves)]);
    let guest = vault.let_in("guest-a", None);
    vault.give(Holder::person(guest.person), None, &[verbs::GENERATE, verbs::BIND, verbs::ATTEMPT_FREE], Reach::Vault);
    let turn = core_pack_api::rows::store::RowKey::new(pack_model_routing::kinds::FILL, postcard::to_allocvec(&home()).expect("plain data"));
    let frame = core_pack_api::ActInput { args: postcard::to_allocvec(&chat()).expect("plain data"), binds: vec![turn], ..core_pack_api::ActInput::default() };
    let answer = vault.call(Some(guest.key), verbs::GENERATE, frame, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the call waits for its ask: {answer:?}");
    assert_eq!(vault.open_asks().len(), 1, "one ask: the call");
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.is_empty() && vault.open_asks().is_empty(), "no second ask, nothing refused: {refusals:?}");
    let receipts: Vec<Receipt> = rows_in_form(&mut vault, &Name::new("gate.receipt"));
    let applied = |verb: &Name| receipts.iter().filter(|stored| stored.verb == *verb && stored.end == ReceiptEnd::Applied).count();
    assert_eq!((applied(&verbs::GENERATE), applied(&verbs::ATTEMPT_FREE)), (1, 1), "the call and its one attempt went under the one yes: {receipts:?}");
}
