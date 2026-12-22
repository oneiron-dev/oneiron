//! A rent whose create is HELD for an ask (the provider's entry that makes a box asks): what the Owner's yes sends
//! after the order changed meanwhile, and what the rent that waited writes when its create left.

use super::gate::{home, order_of, pin, set, vault_place};
use super::money::{AMOUNT, CUTOFF_MS, asked, boxes, counted, downs, name_the_account, rent_args};
use super::rent_filler;
use core_gate::types::CallAnswer;
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::RowKey;
use pack_gpu_jobs::declaration::UNIT_OF_PAYER;
use pack_gpu_jobs::forms::{BoxState, CancelArgs, NETWORK_NONE, OrderOutcome, OrderState, PlaceArgs, WorkloadRef};
use pack_gpu_jobs::{body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, Vault};
use std::collections::BTreeMap;

/// A member's rent whose create is held for an ask of its own, with nothing sent yet: the vault, the order, the
/// line she pays from, and the asks that were open before her rent. The Owner's own call is never held: a member
/// rents from a line she pays herself, for an order that names it; by his row her rent asks the Owner first, and
/// after his yes it runs and the provider's own entry asks for the create itself.
fn a_rent_whose_create_is_held() -> (Vault, Id, LineId, usize) {
    let (provider, provider_body) = rent_filler::provider_whose_up_asks();
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(provider.clone(), provider_body));
    vault.install(&declaration());
    vault.install(&provider);
    let bea = vault.let_in("Bea", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(bea.person), None, &[verbs::BOX_RENT], core_grant::Reach::At(home()));
    vault.always_ask_for_reversible_work_of(bea.person);
    let spec = LineSpec { payer: bea.person.0, unit: Unit::new(UnitClass::Cash, UNIT_OF_PAYER), place: home(), issuer: None };
    let line: LineId = vault.owner(Name::new("line.open"), &spec, vault_place());
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &pin(NETWORK_NONE), home());
    let placed: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &PlaceArgs { rent_from: Some(line.0), cutoff_ms: Some(CUTOFF_MS), ..order_of(workload) }, home());
    let order = placed.order;
    name_the_account(&mut vault, line);
    let asks_before = vault.open_asks().len();
    let frame = ActInput { payer: Some(line.0), amount: Some(AMOUNT), args: postcard::to_allocvec(&rent_args(order, 1)).expect("plain data"), ..ActInput::default() };
    let CallAnswer::Held { held, .. } = vault.call(Some(bea.key), verbs::BOX_RENT, frame, home()) else { panic!("a member's rent asks the Owner first") };
    vault.answer_the_ask_of(held);
    let (_, refused) = vault.ticks_and_refusals(8);
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!((vault.open_asks().len() - asks_before, asked(&mut vault).len()), (1, 0), "the create is held for an ask of its own, and nothing reached the provider");
    (vault, order, line, asks_before)
}

fn ups(vault: &mut Vault) -> u32 {
    asked(vault).iter().map(|one| one.ups).sum()
}

/// The create of a box is asked by the terms of the order's request and to the end its cutoff gives, and it may be
/// held. An order erased between the ask and the Owner's yes makes no box, and the rent that waited ends refused.
/// The core ends a held fill of an erased order with the call unbound as well, so this door pins the sentence and
/// does not tell the bound call from the unbound one.
#[test]
fn a_held_create_of_a_box_whose_order_was_erased_between_the_ask_and_the_owners_yes_is_not_sent() {
    let (mut vault, order, _, asks_before) = a_rent_whose_create_is_held();
    // The erase takes what was kept of the held create; the rent that waited on it runs again and finds no order.
    vault.erase_confirmed(&RowKey::by_id(kinds::ORDER, order), home());
    let (_, after_the_erase) = vault.ticks_and_refusals(8);
    let (_, after_the_yes) = vault.confirm_every_open_ask();
    let words_told: Vec<Name> = after_the_erase.into_iter().chain(after_the_yes).map(|refusal| refusal.word).collect();
    assert_eq!(words_told, vec![words::NO_SUCH_ORDER], "the rent ends refused: its order is gone");
    assert_eq!(ups(&mut vault), 0, "no box was asked of the provider for the erased order");
    assert_eq!(vault.open_asks().len() - asks_before, 0, "no ask is left");
}

/// A box is made for an OPEN order. The held create was bound to the order's own row, which is written once: a
/// cancel between the ask and the Owner's yes changed nothing of it, the yes sent the create, and the rent that
/// waited then refused for the closed order BEFORE it took the create's answer: the provider had a box that no row
/// knew, and the hold was given back. The create is bound to the order's `gpu.open` row, which a cancel deletes.
#[test]
fn a_held_create_whose_order_was_cancelled_between_the_ask_and_the_owners_yes_is_not_sent_and_the_rent_ends_refused() {
    let (mut vault, order, line, asks_before) = a_rent_whose_create_is_held();
    let closed: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &CancelArgs { order, why: words::STOPPED, key: None }, home());
    assert_eq!(closed.state, OrderState::Cancelled);
    let (receipts, refused) = vault.confirm_every_open_ask();
    let ended: Vec<String> = receipts.iter().filter_map(|receipt| Some(format!("{} {}", receipt.verb, receipt.word.as_ref()?))).collect();
    assert!(ended.contains(&format!("{} gate.envelope_changed", rent_filler::entry("up"))), "the yes to an order that closed drops the held create: {ended:?}");
    assert_eq!((ups(&mut vault), boxes(&mut vault).len(), vault.open_asks().len() - asks_before), (0, 0, 0), "no box was asked of the provider, none has a row, and no ask is left");
    assert_eq!(refused.into_iter().map(|refusal| refusal.word).collect::<Vec<_>>(), vec![words::ORDER_CLOSED], "the rent that waited ends refused: its order is closed");
    assert_eq!(counted(&mut vault, line), (0, 0), "the hold is given back and nothing is spent");
}

/// A create that has LEFT is always taken. Between the ask and the Owner's yes the Owner empties `gpu.rent.accounts`,
/// a change no row carries: the yes sends the create and the provider makes the box. The rent that waited ran its
/// own checks first, refused for the account, and wrote no row: the box billed with no row to let it go by. It now
/// takes the create's answer first: the box has its row, the amount held is spent on it, and since the rent's own
/// checks no longer pass, its let-go is owed and the placing loop takes it down.
#[test]
fn a_held_create_that_left_on_the_owners_yes_has_its_box_row_though_the_rents_own_checks_refuse_by_then_and_the_loop_lets_the_box_go() {
    let (mut vault, order, line, asks_before) = a_rent_whose_create_is_held();
    set(&mut vault, keys::RENT_ACCOUNTS, Value::Map(BTreeMap::new()));
    let (_, refused) = vault.confirm_every_open_ask();
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!((ups(&mut vault), vault.open_asks().len() - asks_before), (1, 0), "the create left on his yes");
    let rows = boxes(&mut vault);
    assert_eq!(rows.iter().map(|row| (row.order, row.n, row.let_go_owed, row.quote)).collect::<Vec<_>>(), vec![(order, 1, true, AMOUNT)], "the box the provider made has its row, with its let-go owed");
    assert_eq!(counted(&mut vault, line), (0, AMOUNT), "the amount held is spent on the box that was made");
    // The word on the create comes, and the placing loop's next pass takes the box down.
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    assert_eq!((downs(&mut vault), boxes(&mut vault).iter().map(|row| row.state).collect::<Vec<_>>()), (1, vec![BoxState::Gone]), "one request took the box down");
}

/// A create that LEFT is judged by what it was asked with, never by the clock or the quote of the run that reads its
/// answer. The Owner's yes comes eleven minutes after the rent, past `gpu.quote.valid_ms`, and meanwhile he raised
/// `gpu.rent.keep_output_ms`, so the quote the rent reads again is another amount. The rent that waited judged the
/// box by that later quote, wrote the box the order wanted with its let-go owed, and the loop took it down unused,
/// the whole amount spent. The provider already rented by the terms it was handed: the box stands, nothing is
/// owed, and no request takes it down. (This stand-in answers a create "asked"; its look-up says the rest.)
#[test]
fn a_held_create_that_left_on_a_slow_yes_after_its_quote_moved_has_its_box_with_no_let_go_owed_and_no_request_takes_it_down() {
    let (mut vault, order, line, asks_before) = a_rent_whose_create_is_held();
    set(&mut vault, keys::RENT_KEEP_OUTPUT_MS, Value::Int(declaration::defaults::RENT_KEEP_OUTPUT_MS + 3_600_000));
    vault.tick_after(660_000);
    let (_, refused) = vault.confirm_every_open_ask();
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!((ups(&mut vault), vault.open_asks().len() - asks_before), (1, 0), "the create left on his yes, once");
    assert_eq!(boxes(&mut vault).iter().map(|row| (row.order, row.n, row.let_go_owed, row.quote)).collect::<Vec<_>>(), vec![(order, 1, false, AMOUNT)], "the box the order wanted has its row and nothing is owed");
    assert_eq!(counted(&mut vault, line), (0, AMOUNT), "the amount held is spent on the box that stands");
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    assert_eq!((downs(&mut vault), boxes(&mut vault).iter().map(|row| row.let_go_owed).collect::<Vec<_>>()), (0, vec![false]), "no request takes the box down");
}
