//! Money leaving and data with no copy: the rent and the let-go of a box, against a real line of the vault and a
//! small provider pack. What the core cannot carry yet (what an effect cost; a paid request on the hold of its
//! work) is not proved here and is said in the pack's notes.

use super::gate::{home, order_of, pin, set, vault_place};
use super::rent_filler::{self, Asked, BOXES, PROVIDER, RATE};
use super::scope_filler;
use core_gate::core_body::part_b::line::LineSeen;
use core_gate::types::CallAnswer;
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use pack_gpu_jobs::declaration::UNIT_OF_PAYER;
use pack_gpu_jobs::forms::{BoxOutcome, BoxQuote, BoxRef, BoxRow, BoxState, NETWORK_NONE, OrderOutcome, OrderRef, OrderSeen, PlaceArgs, RentArgs, RentState, UpTold, WorkloadRef};
use pack_gpu_jobs::{body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, Vault, decode, done, refused};
use std::collections::BTreeMap;

/// The attempt may run this long at most, and the amount the frame of the rent carries: the provider's quote of the
/// box (600 s of cutoff, 43,200 s kept, 60 s of startup, 30 s of teardown and 1 s of rounding, at the rate).
pub(super) const CUTOFF_MS: u64 = 600_000;
pub(super) const AMOUNT: u64 = 43_891 * RATE;

pub(super) fn account() -> Id {
    Id::of(Purpose::new("gpu.test_account"), &[b"the account at the provider"])
}

/// A rooted vault with the pack and one provider, the Owner's cash line, and an order that may rent from it.
fn vault_with(ends_box: bool) -> (Vault, LineId, Id) {
    vault_told(ends_box, Some(true))
}

/// The same vault, with a provider of whose create the core tells `word` (`None`: nothing yet).
fn vault_told(ends_box: bool, word: Option<bool>) -> (Vault, LineId, Id) {
    vault_of(rent_filler::provider_told(ends_box, word))
}

/// The same vault with this provider.
pub(super) fn vault_of((provider, provider_body): (core_pack_api::Declaration, rent_filler::Provider)) -> (Vault, LineId, Id) {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(provider.clone(), provider_body));
    vault.install(&declaration());
    vault.install(&provider);
    let payer = vault.owner_person();
    let spec = LineSpec { payer: payer.0, unit: Unit::new(UnitClass::Cash, UNIT_OF_PAYER), place: home(), issuer: None };
    let line: LineId = vault.owner(Name::new("line.open"), &spec, vault_place());
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &pin(NETWORK_NONE), home());
    let args = PlaceArgs { rent_from: Some(line.0), cutoff_ms: Some(CUTOFF_MS), ..order_of(workload) };
    let outcome: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &args, home());
    (vault, line, outcome.order)
}

/// The Owner names the account for the line in `gpu.rent.accounts`.
pub(super) fn name_the_account(vault: &mut Vault, line: LineId) {
    let entry = format!("{PROVIDER}/{}", account().to_hex());
    set(vault, keys::RENT_ACCOUNTS, Value::Map(BTreeMap::from([(entry, Value::List(vec![Value::Text(line.0.to_hex())]))])));
}

/// The Owner's rent of a box for attempt one of the order, with the amount and the payer's line in the frame.
fn rent(vault: &mut Vault, order: Id, line: LineId) -> CallAnswer {
    rent_for(vault, order, 1, line)
}

fn rent_for(vault: &mut Vault, order: Id, n: u16, line: LineId) -> CallAnswer {
    rent_with(vault, order, n, line, AMOUNT)
}

pub(super) fn rent_args(order: Id, n: u16) -> RentArgs {
    RentArgs { order, n, provider: Name::new(PROVIDER), account: account(), class: String::new(), region: String::new() }
}

fn rent_with(vault: &mut Vault, order: Id, n: u16, line: LineId, amount: u64) -> CallAnswer {
    let frame = ActInput { payer: Some(line.0), amount: Some(amount), args: postcard::to_allocvec(&rent_args(order, n)).expect("plain data"), ..ActInput::default() };
    vault.owner_frame(verbs::BOX_RENT, frame, home())
}

/// What the line counts as held and as spent.
fn counted(vault: &mut Vault, line: LineId) -> (u64, u64) {
    let seen: LineSeen = vault.owner(Name::new("line.read"), &line, vault_place());
    (seen.held, seen.spent)
}

/// What the provider was asked: one row for each key.
pub(super) fn asked(vault: &mut Vault) -> Vec<Asked> {
    let rows = vault.rows_of::<Asked>(&BOXES);
    vault.reopen();
    rows
}

pub(super) fn boxes(vault: &mut Vault) -> Vec<BoxRow> {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::BOX).filter_map(|(_, row)| row.read_in_form::<BoxRow>().ok()).collect();
    vault.reopen();
    rows
}

#[test]
fn with_the_rent_accounts_empty_no_account_is_used_and_the_line_counts_nothing() {
    let (mut vault, line, order) = vault_with(true);
    let refusal = refused(rent(&mut vault, order, line));
    assert_eq!(refusal.word, words::NO_ACCOUNT);
    assert!(refusal.why.contains(keys::RENT_ACCOUNTS.as_str()), "the refusal names the Setting that would let it through: {}", refusal.why);
    assert!(asked(&mut vault).is_empty() && boxes(&mut vault).is_empty(), "the provider is not asked and no box stands");
    assert_eq!(counted(&mut vault, line), (0, 0), "the hold was given back on the refusal");
}

#[test]
fn a_provider_that_cannot_end_a_box_by_itself_is_not_asked_for_one() {
    let (mut vault, line, order) = vault_with(false);
    name_the_account(&mut vault, line);
    assert_eq!(refused(rent(&mut vault, order, line)).word, words::BOX_HAS_NO_END);
    assert!(asked(&mut vault).is_empty() && boxes(&mut vault).is_empty(), "no start was asked and no box stands");
    assert_eq!(counted(&mut vault, line), (0, 0), "the hold was given back on the refusal");
}

#[test]
fn a_line_whose_cap_is_zero_rents_nothing_and_after_the_cap_is_raised_the_amount_is_counted_and_one_box_is_asked_with_an_end() {
    let (mut vault, line, order) = vault_with(true);
    name_the_account(&mut vault, line);
    set(&mut vault, Name::new("line.cap"), Value::Int(0));
    let refusal = refused(rent(&mut vault, order, line));
    assert!(refusal.word.as_str().starts_with("line."), "Line refuses the hold before the body runs: {refusal:?}");
    assert!(asked(&mut vault).is_empty() && boxes(&mut vault).is_empty(), "nothing was asked of the provider and no box stands");
    set(&mut vault, Name::new("line.cap"), Value::Int(AMOUNT as i64));
    let outcome: BoxOutcome = decode(&done(rent(&mut vault, order, line), &verbs::BOX_RENT).0);
    assert_eq!(outcome.state, BoxState::Asked, "the provider took the request; the box is not up yet");
    let (held, spent) = counted(&mut vault, line);
    assert_eq!((held, spent), (0, AMOUNT), "the done rent leaves no hold: the line counts the amount of the frame as spent, which is the quote (what the box cost in the end is not settled by this pack)");
    let [one] = asked(&mut vault).try_into().expect("one box was asked of the provider");
    assert_eq!((one.ups, one.ends_at, one.class.as_str()), (1, outcome.ends_at.0, "one-card"), "once, with the end the provider must enforce, in the class its terms named");
    let handed = one.terms.as_ref().expect("the request carries the quoted terms it rents by");
    assert_eq!((handed.rate, handed.class.as_str(), handed.provider_ends_box, handed.kept_disk_rate), (RATE, "one-card", true, None), "the terms as the quote answered them");
    let [row] = boxes(&mut vault).try_into().expect("one box row");
    assert_eq!((row.rate, row.line, row.state), (RATE, line.0, BoxState::Asked));
    assert_eq!(row.quote, AMOUNT, "the amount held is the quote");
    // Data with no copy: the box's attempt has not ended and no output is held, so the box is not let go.
    let kept = refused(vault.owner_answer(verbs::BOX_LET_GO, &BoxRef { box_id: outcome.box_id }, home()));
    assert_eq!(kept.word, words::OUTPUTS_NOT_HELD);
    assert_eq!(asked(&mut vault).iter().map(|one| one.downs).sum::<u32>(), 0, "the provider was not asked to take the box down");
}

/// The port's word for terms that changed: a provider that no longer gives the terms a start is handed makes no box
/// and answers the word; the rent is refused with it, no box stands and the hold is given back.
#[test]
fn a_provider_that_no_longer_gives_the_handed_terms_refuses_with_the_ports_word_and_the_hold_is_given_back() {
    let (mut vault, line, order) = vault_with(true);
    name_the_account(&mut vault, line);
    let args = RentArgs { class: rent_filler::REPRICED.into(), ..rent_args(order, 1) };
    let frame = ActInput { payer: Some(line.0), amount: Some(AMOUNT), args: postcard::to_allocvec(&args).expect("plain data"), ..ActInput::default() };
    assert_eq!(refused(vault.owner_frame(verbs::BOX_RENT, frame, home())).word, words::RENT_TERMS_CHANGED);
    assert!(asked(&mut vault).is_empty() && boxes(&mut vault).is_empty(), "the provider made no box and no box stands");
    assert_eq!(counted(&mut vault, line), (0, 0), "the hold was given back on the refusal");
}

/// The same vault with a pack that fills the machine's scope too, the box rented for attempt one of an order
/// that runs, and that attempt's key.
fn a_box_for_a_running_attempt() -> (Vault, Id, Id) {
    let (provider, provider_body) = rent_filler::provider(true);
    let (scope, scope_body) = scope_filler::filler();
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(provider.clone(), provider_body).with_pack(scope.clone(), scope_body));
    for declaration in [declaration(), provider, scope] {
        vault.install(&declaration);
    }
    let payer = vault.owner_person();
    let line: LineId = vault.owner(Name::new("line.open"), &LineSpec { payer: payer.0, unit: Unit::new(UnitClass::Cash, UNIT_OF_PAYER), place: home(), issuer: None }, vault_place());
    name_the_account(&mut vault, line);
    set(&mut vault, keys::SCOPE_FILLED_BY, Value::Text(scope_filler::FILLER.into()));
    set(&mut vault, keys::MACHINE_EXECUTION, Value::Name(Name::new("on")));
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &pin(NETWORK_NONE), home());
    let outcome: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &PlaceArgs { rent_from: Some(line.0), cutoff_ms: Some(CUTOFF_MS), ..order_of(workload) }, home());
    // The box is rented for the order's next attempt, before that attempt is placed: a rent for one that runs is
    // refused.
    let rented: BoxOutcome = decode(&done(rent(&mut vault, outcome.order, line), &verbs::BOX_RENT).0);
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    let read: OrderSeen = vault.owner(verbs::ORDER_READ, &OrderRef { order: outcome.order }, home());
    assert_eq!(refused(rent_for(&mut vault, outcome.order, 2, line)).word, words::ATTEMPT_OPEN, "while attempt one runs no box is rented for attempt two");
    (vault, rented.box_id, read.placements[0].1.key)
}

/// The attempt ends on the machine with this output, and the loops take the end in.
fn the_attempt_ends_with(vault: &mut Vault, key: Id, output: &[u8]) {
    let finish = scope_filler::Finish { key, exit: 0, occupied_ms: 1_000, outputs: vec![("model.bin".into(), output.to_vec())] };
    done(vault.owner_answer(scope_filler::FINISH, &finish, vault_place()), &scope_filler::FINISH);
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
}

#[test]
fn a_box_is_let_go_once_the_outputs_of_its_attempt_are_held_in_the_vault() {
    let (mut vault, box_id, key) = a_box_for_a_running_attempt();
    assert_eq!(refused(vault.owner_answer(verbs::BOX_LET_GO, &BoxRef { box_id }, home())).word, words::OUTPUTS_NOT_HELD, "while the attempt runs the box is kept");
    the_attempt_ends_with(&mut vault, key, b"the output that came home from the box");
    let let_go = vault.owner_answer(verbs::BOX_LET_GO, &BoxRef { box_id }, home());
    vault.done_or_confirmed(let_go, &verbs::BOX_LET_GO);
    assert_eq!(asked(&mut vault).iter().map(|one| one.downs).sum::<u32>(), 1, "the provider was asked once to take the box down");
    assert_eq!(boxes(&mut vault).iter().map(|row| row.state).collect::<Vec<_>>(), vec![BoxState::Gone]);
}

#[test]
fn a_box_whose_output_did_not_come_home_is_kept_until_the_kept_time_has_passed() {
    let (mut vault, box_id, key) = a_box_for_a_running_attempt();
    the_attempt_ends_with(&mut vault, key, scope_filler::SERVED_OTHERWISE);
    let kept = refused(vault.owner_answer(verbs::BOX_LET_GO, &BoxRef { box_id }, home()));
    assert_eq!(kept.word, words::OUTPUTS_NOT_HELD);
    assert!(kept.why.contains(keys::RENT_KEEP_OUTPUT_MS.as_str()), "the refusal names the Setting of the kept time: {}", kept.why);
    assert_eq!(asked(&mut vault).iter().map(|one| one.downs).sum::<u32>(), 0, "the provider was not asked to take the box down");
    vault.tick_after(43_200_000);
    let let_go = vault.owner_answer(verbs::BOX_LET_GO, &BoxRef { box_id }, home());
    vault.done_or_confirmed(let_go, &verbs::BOX_LET_GO);
    assert_eq!(asked(&mut vault).iter().map(|one| one.downs).sum::<u32>(), 1, "after the kept time the box is let go");
}

#[test]
fn a_box_that_was_asked_for_is_written_up_when_the_provider_says_so_and_lost_when_the_provider_takes_it_away() {
    let (mut vault, line, order) = vault_with(true);
    name_the_account(&mut vault, line);
    let rented: BoxOutcome = decode(&done(rent(&mut vault, order, line), &verbs::BOX_RENT).0);
    vault.tick_after(31_000);
    assert_eq!(boxes(&mut vault).iter().map(|row| row.state).collect::<Vec<_>>(), vec![BoxState::Asked], "the provider has not said that the box is up");
    let up = RentState::Up { resource: "box-0001".into(), rate: RATE, machine: None };
    // The provider's own row of the box lies where the rent was called: its side is told there.
    done(vault.owner_answer(rent_filler::BECOMES, &rent_filler::Becomes { key: rented.box_id, state: up }, home()), &rent_filler::BECOMES);
    vault.tick_after(31_000);
    assert_eq!(boxes(&mut vault).iter().map(|row| (row.state, row.resource.clone())).collect::<Vec<_>>(), vec![(BoxState::Up, Some("box-0001".to_string()))]);
    done(vault.owner_answer(rent_filler::BECOMES, &rent_filler::Becomes { key: rented.box_id, state: RentState::TakenAway }, home()), &rent_filler::BECOMES);
    vault.tick_after(31_000);
    assert_eq!(boxes(&mut vault).iter().map(|row| row.state).collect::<Vec<_>>(), vec![BoxState::Lost], "a box the provider took away is lost");
    assert_eq!(asked(&mut vault).iter().map(|one| one.ups).sum::<u32>(), 1, "and no second box was asked for");
}

#[test]
fn a_rent_is_refused_for_an_attempt_that_is_not_the_orders_next_for_a_line_the_order_did_not_name_for_a_second_box_and_for_a_closed_order() {
    let (mut vault, line, order) = vault_with(true);
    let payer = vault.owner_person();
    let other: LineId = vault.owner(Name::new("line.open"), &LineSpec { payer: payer.0, unit: Unit::new(UnitClass::Cash, UNIT_OF_PAYER), place: home(), issuer: None }, vault_place());
    // The account is named for both lines: only the order's own word decides which one may pay for it.
    let entry = format!("{PROVIDER}/{}", account().to_hex());
    set(&mut vault, keys::RENT_ACCOUNTS, Value::Map(BTreeMap::from([(entry, Value::List(vec![Value::Text(line.0.to_hex()), Value::Text(other.0.to_hex())]))])));
    assert_eq!(refused(rent_for(&mut vault, order, 2, line)).word, words::NO_SUCH_ATTEMPT, "attempt two is not the order's next");
    assert_eq!(refused(rent(&mut vault, order, other)).word, words::NOT_THE_ORDERS_LINE, "the order named another line");
    assert!(asked(&mut vault).is_empty() && boxes(&mut vault).is_empty(), "no provider was asked and no box stands");
    assert_eq!((counted(&mut vault, line), counted(&mut vault, other)), ((0, 0), (0, 0)), "each hold was given back");
    let rented: BoxOutcome = decode(&done(rent(&mut vault, order, line), &verbs::BOX_RENT).0);
    assert_eq!(refused(rent(&mut vault, order, line)).word, words::BOX_STANDS, "one attempt, one box");
    assert_eq!(asked(&mut vault).iter().map(|one| one.ups).sum::<u32>(), 1, "the provider was asked for one box");
    assert_eq!(counted(&mut vault, line), (0, AMOUNT), "and the line counts one amount, not two");
    // The order closes with no attempt: no box is rented for it, and the box of the attempt that never was is let go.
    let closed: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &pack_gpu_jobs::forms::CancelArgs { order, why: words::STOPPED, key: None }, home());
    assert_eq!(closed.state, pack_gpu_jobs::forms::OrderState::Cancelled);
    assert_eq!(refused(rent(&mut vault, order, line)).word, words::ORDER_CLOSED);
    let let_go = vault.owner_answer(verbs::BOX_LET_GO, &BoxRef { box_id: rented.box_id }, home());
    vault.done_or_confirmed(let_go, &verbs::BOX_LET_GO);
    // The let-go came before the word on the box's create: it is owed, and the pass after the word sends it.
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    assert_eq!(asked(&mut vault).iter().map(|one| one.downs).sum::<u32>(), 1, "the box of an attempt that never was is not kept for ever");
}

#[test]
fn a_box_whose_request_the_provider_does_not_know_yet_is_not_lost_on_one_not_there_and_is_written_up_when_the_request_lands() {
    let (mut vault, line, order) = vault_with(true);
    name_the_account(&mut vault, line);
    let rented: BoxOutcome = decode(&done(rent(&mut vault, order, line), &verbs::BOX_RENT).0);
    assert_eq!(rented.state, BoxState::Asked, "the outcome of the request is not known");
    // The provider's look-up finds nothing under the key: once is no proof that the request never arrived.
    done(vault.owner_answer(rent_filler::BECOMES, &rent_filler::Becomes { key: rented.box_id, state: RentState::NotThere }, home()), &rent_filler::BECOMES);
    vault.tick_after(31_000);
    assert_eq!(boxes(&mut vault).iter().map(|row| row.state).collect::<Vec<_>>(), vec![BoxState::Asked], "the box is asked again, not written lost");
    // The request lands later: the box is up, and the vault says so (it bills to its end either way).
    let up = RentState::Up { resource: "box-0002".into(), rate: RATE, machine: None };
    done(vault.owner_answer(rent_filler::BECOMES, &rent_filler::Becomes { key: rented.box_id, state: up }, home()), &rent_filler::BECOMES);
    vault.tick_after(31_000);
    assert_eq!(boxes(&mut vault).iter().map(|row| row.state).collect::<Vec<_>>(), vec![BoxState::Up]);
}

#[test]
fn a_box_past_the_end_it_was_asked_with_is_let_go_by_the_placing_loop_with_one_request_and_a_box_in_use_is_not() {
    let (mut vault, _, _) = a_box_for_a_running_attempt();
    vault.tick_after(31_000);
    assert_eq!(asked(&mut vault).iter().map(|one| one.downs).sum::<u32>(), 0, "a box whose attempt runs is not let go");
    assert_eq!(boxes(&mut vault).iter().map(|row| row.state).collect::<Vec<_>>(), vec![BoxState::Asked]);
    // The end the box was asked with passes: the next pass of the placing loop lets it go, and no pass asks again.
    let ends_at = boxes(&mut vault)[0].ends_at;
    vault.tick_after(ends_at.0);
    vault.tick_after(31_000);
    assert_eq!(asked(&mut vault).iter().map(|one| one.downs).sum::<u32>(), 1, "one request at the provider");
    assert_eq!(boxes(&mut vault).iter().map(|row| row.state).collect::<Vec<_>>(), vec![BoxState::Gone]);
}

#[test]
fn the_frame_of_a_rent_carries_the_providers_quote_and_a_frame_that_carries_more_is_refused_and_spends_nothing() {
    let (mut vault, line, order) = vault_with(true);
    name_the_account(&mut vault, line);
    // The quote is read first: it is what the frame carries.
    let quoted: BoxQuote = vault.owner(verbs::BOX_QUOTE, &rent_args(order, 1), home());
    assert_eq!(quoted.amount, AMOUNT, "the provider's quote of the box: the whole span in seconds at its rate");
    // A frame that carries a ceiling above the quote is refused before the provider is asked for a box.
    let refusal = refused(rent_with(&mut vault, order, 1, line, 1_000_000));
    assert_eq!(refusal.word, words::AMOUNT_NOT_THE_QUOTE);
    assert!(refusal.why.contains(verbs::BOX_QUOTE.as_str()) && refusal.why.contains(&AMOUNT.to_string()), "the refusal names the quote and the verb that reads it: {}", refusal.why);
    assert!(asked(&mut vault).is_empty() && boxes(&mut vault).is_empty(), "no box was asked for");
    assert_eq!(counted(&mut vault, line), (0, 0), "and the hold was given back");
    assert_eq!(refused(rent_with(&mut vault, order, 1, line, AMOUNT - 1)).word, words::QUOTE_SHORT, "a frame under the quote is short");
    // The frame of the quote: the line counts the quote as spent, and nothing more.
    done(rent_with(&mut vault, order, 1, line, quoted.amount), &verbs::BOX_RENT);
    assert_eq!(counted(&mut vault, line), (0, quoted.amount));
}

/// One box rented at a provider of whose create the core tells `word`; the box's id.
fn a_box_whose_create_is_told(word: Option<bool>) -> (Vault, Id) {
    let (mut vault, line, order) = vault_told(true, word);
    name_the_account(&mut vault, line);
    let rented: BoxOutcome = decode(&done(rent(&mut vault, order, line), &verbs::BOX_RENT).0);
    (vault, rented.box_id)
}

pub(super) fn downs(vault: &mut Vault) -> u32 {
    asked(vault).iter().map(|one| one.downs).sum()
}

fn the_core_tells(vault: &mut Vault, box_id: Id, sent: bool) {
    done(vault.owner_answer(rent_filler::CORE_TELLS, &UpTold { key: box_id, sent, word: String::new(), not_confirmed: false }, home()), &rent_filler::CORE_TELLS);
}

/// The word on a create. A provider's create leaves after the act that asked for it; a request to take the box down
/// before it left would find nothing, be answered as gone, and the create would then make a box nobody deletes.
#[test]
fn a_let_go_that_comes_before_the_word_on_the_create_is_owed_and_nothing_is_sent_and_the_word_sent_releases_it_with_one_down() {
    let (mut vault, box_id) = a_box_whose_create_is_told(None);
    // The end the box was asked with passes: the loop's rule lets it go, and so does the Owner. Neither sends.
    let ends_at = boxes(&mut vault)[0].ends_at;
    vault.tick_after(ends_at.0);
    vault.tick_after(31_000);
    let let_go = vault.owner_answer(verbs::BOX_LET_GO, &BoxRef { box_id }, home());
    vault.done_or_confirmed(let_go, &verbs::BOX_LET_GO);
    vault.tick_after(31_000);
    assert_eq!(downs(&mut vault), 0, "no request to take the box down leaves before the word on its create");
    let [row] = boxes(&mut vault).try_into().expect("one box row");
    assert_eq!((row.let_go_owed, row.up_told), (true, None), "the let-go is owed on the row");
    assert_eq!(row.state, BoxState::UpNotTold, "the word stayed out past the offer's stale time: the state says so, and silence settled nothing");
    // The provider hands on the core's word: the create was sent. The pass after it sends the owed let-go, once.
    the_core_tells(&mut vault, box_id, true);
    for _ in 0..4 {
        vault.tick_after(31_000);
    }
    let [one] = asked(&mut vault).try_into().expect("one box at the provider");
    assert_eq!((one.downs, one.down_told), (1, Some(true)), "one request, which carries the word");
    let [row] = boxes(&mut vault).try_into().expect("one box row");
    assert_eq!((row.state, row.let_go_owed, row.up_told), (BoxState::Gone, false, Some(true)));
}

#[test]
fn the_word_not_sent_ends_the_box_and_no_request_to_take_it_down_is_sent() {
    let (mut vault, _) = a_box_whose_create_is_told(Some(false));
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    let [row] = boxes(&mut vault).try_into().expect("one box row");
    assert_eq!((row.state, row.up_told), (BoxState::Gone, Some(false)), "no box was made: it is gone with nothing to delete");
    assert_eq!(downs(&mut vault), 0, "nothing is asked of the provider for a box that was never made");
}

#[test]
fn a_second_word_for_a_box_already_told_changes_nothing() {
    let (mut vault, box_id) = a_box_whose_create_is_told(Some(true));
    for _ in 0..2 {
        vault.tick_after(31_000);
    }
    let [told] = boxes(&mut vault).try_into().expect("one box row");
    assert_eq!((told.state, told.up_told), (BoxState::Asked, Some(true)), "the first word is on the row");
    the_core_tells(&mut vault, box_id, false);
    for _ in 0..2 {
        vault.tick_after(31_000);
    }
    let [one] = asked(&mut vault).try_into().expect("one box at the provider");
    assert!(one.handed_on, "the second word was handed on and answered");
    assert_eq!(boxes(&mut vault), vec![told], "the row is as the first word left it");
    assert_eq!(downs(&mut vault), 0);
}

#[test]
fn a_box_whose_create_is_never_told_is_written_off_by_the_owner_only_after_the_wait_and_a_late_word_sent_still_takes_it_down() {
    let (mut vault, box_id) = a_box_whose_create_is_told(None);
    vault.tick_after(31_000);
    assert_eq!(refused(vault.owner_answer(verbs::BOX_WRITE_OFF, &BoxRef { box_id }, home())).word, words::BOX_STANDS, "a box inside the offer's stale time waits for its word");
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    assert_eq!(boxes(&mut vault).iter().map(|row| row.state).collect::<Vec<_>>(), vec![BoxState::UpNotTold], "the word is out past the stale time: the state says so");
    assert_eq!(refused(vault.owner_answer(verbs::BOX_WRITE_OFF, &BoxRef { box_id }, home())).word, words::WRITE_OFF_TOO_EARLY, "not before the wait");
    vault.tick_after(3_600_000);
    assert_eq!(boxes(&mut vault).iter().map(|row| row.state).collect::<Vec<_>>(), vec![BoxState::UpNotTold], "silence settles nothing");
    let written = vault.owner_answer(verbs::BOX_WRITE_OFF, &BoxRef { box_id }, home());
    vault.done_or_confirmed(written, &verbs::BOX_WRITE_OFF);
    vault.tick_after(31_000);
    assert_eq!(boxes(&mut vault).iter().map(|row| row.state).collect::<Vec<_>>(), vec![BoxState::Lost], "the Owner's word ends it");
    assert_eq!(downs(&mut vault), 0, "nothing was asked of the provider");
    // The word comes after all, and says that the create was sent: a box bills. The owed let-go goes out, once.
    the_core_tells(&mut vault, box_id, true);
    for _ in 0..4 {
        vault.tick_after(31_000);
    }
    assert_eq!(downs(&mut vault), 1, "the box that was made after all is taken down");
    assert_eq!(boxes(&mut vault).iter().map(|row| row.state).collect::<Vec<_>>(), vec![BoxState::Gone]);
}

/// The core could not confirm the create of the box: the provider hands the doubt on, never as "not sent".
fn the_core_cannot_confirm(vault: &mut Vault, box_id: Id) {
    let doubt = UpTold { key: box_id, sent: false, word: "the create is not confirmed".into(), not_confirmed: true };
    done(vault.owner_answer(rent_filler::CORE_TELLS, &doubt, home()), &rent_filler::CORE_TELLS);
}

/// A create the core could not confirm may have made a box. Told as "not sent" it was written gone with no look-up
/// and no request to take it down: a box that may stand billed to its end.
#[test]
fn a_create_told_not_confirmed_is_not_written_gone_and_a_look_up_that_finds_the_box_makes_it_up_and_an_owed_let_go_goes_out_once() {
    let (mut vault, box_id) = a_box_whose_create_is_told(None);
    the_core_cannot_confirm(&mut vault, box_id);
    // The end the box was asked with passes while the provider shows no box: a let-go is owed, and nothing is sent.
    let ends_at = boxes(&mut vault)[0].ends_at;
    vault.tick_after(ends_at.0);
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    let [row] = boxes(&mut vault).try_into().expect("one box row");
    assert_eq!((row.state, row.up_told, row.let_go_owed), (BoxState::CreateNotKnown, None, true), "the box is not gone: its state says the create is not known");
    assert_eq!(downs(&mut vault), 0, "no request to take a box down leaves on a doubt");
    // The provider shows a box under the key: the look-up of the next pass finds it, and the create was sent.
    let up = RentState::Up { resource: "box-0002".into(), rate: RATE, machine: None };
    done(vault.owner_answer(rent_filler::BECOMES, &rent_filler::Becomes { key: box_id, state: up }, home()), &rent_filler::BECOMES);
    vault.tick_after(31_000);
    let [row] = boxes(&mut vault).try_into().expect("one box row");
    assert_eq!((row.state, row.resource.as_deref(), row.up_told), (BoxState::Up, Some("box-0002"), Some(true)), "a look-up was asked and found the box: it is up");
    for _ in 0..4 {
        vault.tick_after(31_000);
    }
    let [one] = asked(&mut vault).try_into().expect("one box at the provider");
    assert_eq!((one.downs, one.down_told), (1, Some(true)), "the owed let-go goes out once, and carries the word");
    let [row] = boxes(&mut vault).try_into().expect("one box row");
    assert_eq!((row.state, row.let_go_owed), (BoxState::Gone, false));
}

#[test]
fn a_create_told_not_confirmed_whose_provider_shows_no_box_stays_for_the_owners_write_off_after_the_wait() {
    let (mut vault, box_id) = a_box_whose_create_is_told(None);
    the_core_cannot_confirm(&mut vault, box_id);
    for _ in 0..4 {
        vault.tick_after(31_000);
    }
    let states = |vault: &mut Vault| boxes(vault).iter().map(|row| (row.state, row.up_told)).collect::<Vec<_>>();
    assert_eq!(states(&mut vault), vec![(BoxState::CreateNotKnown, None)], "a look-up that cannot tell settles nothing: the box is neither gone nor lost");
    assert_eq!(refused(vault.owner_answer(verbs::BOX_WRITE_OFF, &BoxRef { box_id }, home())).word, words::WRITE_OFF_TOO_EARLY, "not before the wait");
    vault.tick_after(3_600_000);
    assert_eq!(states(&mut vault), vec![(BoxState::CreateNotKnown, None)]);
    let written = vault.owner_answer(verbs::BOX_WRITE_OFF, &BoxRef { box_id }, home());
    vault.done_or_confirmed(written, &verbs::BOX_WRITE_OFF);
    vault.tick_after(31_000);
    assert_eq!(states(&mut vault), vec![(BoxState::Lost, None)], "the Owner's word ends it, as a create never told");
    assert_eq!(downs(&mut vault), 0, "nothing was asked to be taken down");
}

/// A caller whose placing was interrupted cancels by its key. With no order standing the cancel places nothing.
#[test]
fn a_cancel_by_the_callers_key_with_none_standing_places_nothing_and_of_a_standing_order_ends_it_as_a_cancel_by_id() {
    let (mut vault, line, other) = vault_with(true);
    let orders = |vault: &mut Vault| {
        let count = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::ORDER).count();
        vault.reopen();
        count
    };
    // The id in the form's first field is not read beside a key: here it names another order, which stays open.
    let by_key = pack_gpu_jobs::forms::CancelArgs { order: other, why: words::STOPPED, key: Some(b"run-0003".to_vec()) };
    assert_eq!(refused(vault.owner_answer(verbs::ORDER_CANCEL, &by_key, home())).word, words::NO_ORDER_UNDER_KEY, "none stands under the key: a word says so");
    assert_eq!((orders(&mut vault), counted(&mut vault, line)), (1, (0, 0)), "no order row was placed and the line holds nothing");
    let untouched: OrderSeen = vault.owner(verbs::ORDER_READ, &OrderRef { order: other }, home());
    assert!(untouched.cancelled.is_none(), "the order named in the unread field is not cancelled");
    // A later place under the same key is a new order; the cancel by its key closes it as a cancel by its id does.
    let args = PlaceArgs { rent_from: Some(line.0), cutoff_ms: Some(CUTOFF_MS), ..order_of(untouched.row.workload) };
    let placed: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &(args, b"run-0003".to_vec()), home());
    let cancelled: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &by_key, home());
    assert_eq!((cancelled.order, cancelled.state), (placed.order, pack_gpu_jobs::forms::OrderState::Cancelled));
    let read: OrderSeen = vault.owner(verbs::ORDER_READ, &OrderRef { order: placed.order }, home());
    assert_eq!(read.cancelled.map(|row| row.why), Some(words::STOPPED), "the cancel's row is the one a cancel by id writes");
    assert_eq!(refused(vault.owner_answer(verbs::ORDER_CANCEL, &by_key, home())).word, words::ORDER_CLOSED, "and a closed order is refused as by its id");
    assert_eq!((orders(&mut vault), counted(&mut vault, line)), (2, (0, 0)));
}

/// What a provider's sweep shows is recorded and sends nothing: a box no row knows may be a stranger's or a lost
/// one of the vault's, and only the Owner's own verb takes it down.
#[test]
fn a_box_a_sweep_shows_that_no_row_knows_is_shown_to_the_owner_and_only_his_verb_takes_it_down_once_and_a_box_a_row_knows_is_left_alone() {
    use pack_gpu_jobs::forms::{ReportedBox, RentReport, UnknownBoxSeen, UnknownBoxState::{Gone, Shown}, key_label};
    let (mut vault, box_id) = a_box_whose_create_is_told(Some(true));
    // The sweep shows the box a row knows and the named strays; the Owner's list after the provider's next own act.
    let shows = |vault: &mut Vault, whole: bool, strays: &[&str]| {
        let stray = |resource: &&str| ReportedBox { resource: resource.to_string(), key_label: key_label(Id::of(Purpose::new("gpu.test_stray"), &[resource.as_bytes()])), status: "RUNNING".into() };
        let known = ReportedBox { resource: "box-known".into(), key_label: key_label(box_id), status: "RUNNING".into() };
        let report = RentReport { account: account(), whole, boxes: std::iter::once(known).chain(strays.iter().map(stray)).collect() };
        done(vault.owner_answer(rent_filler::SWEEP_SHOWS, &report, home()), &rent_filler::SWEEP_SHOWS);
        vault.tick_after(31_000);
        vault.tick_after(31_000);
        let listed: Vec<UnknownBoxSeen> = vault.owner(verbs::UNKNOWN_BOX_LIST, &(), home());
        listed.into_iter().map(|one| (one.row.resource, (one.row.state, one.unknown))).collect::<BTreeMap<_, _>>()
    };
    let states = |shown: &BTreeMap<String, (pack_gpu_jobs::forms::UnknownBoxState, Id)>| shown.iter().map(|(resource, (state, _))| (resource.clone(), *state)).collect::<Vec<_>>();
    let shown = shows(&mut vault, false, &["box-other", "box-stray"]);
    assert_eq!(states(&shown), vec![("box-other".to_string(), Shown), ("box-stray".to_string(), Shown)], "the boxes no row knows are shown; the box a row knows is not among them");
    assert_eq!(downs(&mut vault), 0, "a report sends nothing");
    // A report that is not whole proves no absence.
    assert_eq!(states(&shows(&mut vault, false, &[])), states(&shown));
    // Only the Owner's verb lets an unknown box go: one request, by the provider's name of the box.
    for _ in 0..2 {
        let let_go = vault.owner_answer(verbs::UNKNOWN_BOX_LET_GO, &BoxRef { box_id: shown["box-stray"].1 }, home());
        vault.done_or_confirmed(let_go, &verbs::UNKNOWN_BOX_LET_GO);
    }
    let taken_down: Vec<_> = asked(&mut vault).into_iter().filter(|one| one.downs > 0).map(|one| (one.downs, one.down_resource, one.down_told)).collect();
    assert_eq!(taken_down, vec![(1, Some("box-stray".to_string()), Some(true))], "one request, for the stray alone");
    assert_eq!(refused(vault.owner_answer(verbs::UNKNOWN_BOX_LET_GO, &BoxRef { box_id }, home())).word, words::NO_SUCH_BOX, "a box a row knows is no unknown box");
    // A whole report that no longer shows an unknown box proves it gone, and asks nothing.
    assert_eq!(states(&shows(&mut vault, true, &[])), vec![("box-other".to_string(), Gone), ("box-stray".to_string(), Gone)]);
    assert_eq!(downs(&mut vault), 1);
    assert_eq!(boxes(&mut vault).iter().map(|row| row.state).collect::<Vec<_>>(), vec![BoxState::Asked], "the box a row knows is left to its own loop");
}

/// What arrives is data, not proof: a report is heard only from a provider the Owner named for the account.
#[test]
fn a_report_of_a_provider_the_owner_did_not_name_for_the_account_writes_nothing_and_a_delete_the_provider_refuses_leaves_the_box_shown() {
    use pack_gpu_jobs::forms::{ReportedBox, RentReport, UnknownBoxSeen, UnknownBoxState, key_label};
    let (mut vault, line, _) = vault_with(true);
    let stray = ReportedBox { resource: rent_filler::KEPT_BY_THE_PROVIDER.into(), key_label: key_label(account()), status: "RUNNING".into() };
    done(vault.owner_answer(rent_filler::SWEEP_SHOWS, &RentReport { account: account(), whole: true, boxes: vec![stray] }, home()), &rent_filler::SWEEP_SHOWS);
    let listed = |vault: &mut Vault| {
        vault.tick_after(31_000);
        vault.tick_after(31_000);
        let listed: Vec<UnknownBoxSeen> = vault.owner(verbs::UNKNOWN_BOX_LIST, &(), home());
        listed.into_iter().map(|one| (one.unknown, one.row.state)).collect::<Vec<_>>()
    };
    assert_eq!(listed(&mut vault), Vec::new(), "the provider is not named for the account: its report is not heard and writes no row");
    // The Owner names it: the same report, handed on again at the provider's next own act, is heard.
    name_the_account(&mut vault, line);
    let shown = listed(&mut vault);
    let [(unknown, UnknownBoxState::Shown)] = shown.as_slice() else { panic!("the box no row knows is shown once the provider is named: {shown:?}") };
    let unknown = *unknown;
    // The provider refuses to take it down: the Owner is told its word, and the box is still shown.
    let word = match vault.owner_answer(verbs::UNKNOWN_BOX_LET_GO, &BoxRef { box_id: unknown }, home()) {
        // The verb asks first (a loss of data with no copy): the Owner says yes, and the act then runs.
        CallAnswer::Held { held, .. } => {
            vault.answer_the_ask_of(held);
            vault.ticks_and_refusals(8).1.into_iter().map(|refusal| refusal.word).next()
        }
        other => Some(refused(other).word),
    };
    assert_eq!(word, Some(rent_filler::DELETE_REFUSED), "the provider's word");
    assert_eq!(listed(&mut vault), vec![(unknown, UnknownBoxState::Shown)], "the box is still shown: the Owner may ask again");
}

/// The Owner's list of unknown boxes after the provider's next own act handed on `boxes` as its sweep's report.
fn the_sweep_shows(vault: &mut Vault, whole: bool, boxes: Vec<pack_gpu_jobs::forms::ReportedBox>) -> Vec<pack_gpu_jobs::forms::UnknownBoxSeen> {
    let report = pack_gpu_jobs::forms::RentReport { account: account(), whole, boxes };
    done(vault.owner_answer(rent_filler::SWEEP_SHOWS, &report, home()), &rent_filler::SWEEP_SHOWS);
    vault.tick_after(31_000);
    vault.tick_after(31_000);
    vault.owner(verbs::UNKNOWN_BOX_LIST, &(), home())
}

fn running(resource: &str, key_label: String) -> pack_gpu_jobs::forms::ReportedBox {
    pack_gpu_jobs::forms::ReportedBox { resource: resource.into(), key_label, status: "RUNNING".into() }
}

/// A report is the provider's own word that a box stands. A box the Owner wrote off on a doubt was counted as known
/// for good and left to a loop that never looked at it again: it billed to its end.
#[test]
fn a_box_written_off_on_a_doubt_that_a_report_then_shows_reads_its_create_as_sent_and_its_owed_let_go_goes_out_once() {
    let (mut vault, box_id) = a_box_whose_create_is_told(None);
    the_core_cannot_confirm(&mut vault, box_id);
    vault.tick_after(3_600_000);
    let written = vault.owner_answer(verbs::BOX_WRITE_OFF, &BoxRef { box_id }, home());
    vault.done_or_confirmed(written, &verbs::BOX_WRITE_OFF);
    vault.tick_after(31_000);
    let [row] = boxes(&mut vault).try_into().expect("one box row");
    assert_eq!((row.state, row.up_told, row.let_go_owed, downs(&mut vault)), (BoxState::Lost, None, true, 0), "written off: lost, a let-go owed, nothing sent");
    // The provider's sweep shows the box under the label of its key.
    let listed = the_sweep_shows(&mut vault, true, vec![running("box-0003", pack_gpu_jobs::forms::key_label(box_id))]);
    assert!(listed.is_empty(), "the box of a row whose let-go is owed is no unknown box");
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    let [one] = asked(&mut vault).try_into().expect("one box at the provider");
    assert_eq!((one.downs, one.down_told, one.down_resource.as_deref()), (1, Some(true), Some("box-0003")), "one request, with the word and the provider's name of the box");
    let [row] = boxes(&mut vault).try_into().expect("one box row");
    assert_eq!((row.state, row.up_told, row.let_go_owed), (BoxState::Gone, Some(true), false));
    // The same box shown once more stands past what its row believes: no loop looks at a gone row, so the Owner is
    // shown it, and his verb lets it go.
    let listed = the_sweep_shows(&mut vault, true, vec![running("box-0003", pack_gpu_jobs::forms::key_label(box_id))]);
    let [shown] = listed.as_slice() else { panic!("the box that stands past its gone row is shown: {listed:?}") };
    assert_eq!((shown.row.resource.as_str(), shown.row.state), ("box-0003", pack_gpu_jobs::forms::UnknownBoxState::Shown));
    let let_go = vault.owner_answer(verbs::UNKNOWN_BOX_LET_GO, &BoxRef { box_id: shown.unknown }, home());
    vault.done_or_confirmed(let_go, &verbs::UNKNOWN_BOX_LET_GO);
    assert_eq!(downs(&mut vault), 2, "his verb sends one request for it");
}

/// A request to take an unknown box down that the provider took and that did not take: the box stayed "letting go"
/// for as long as a sweep showed it, and the verb then sent nothing.
#[test]
fn an_unknown_box_still_shown_after_its_let_go_is_asked_for_again_by_the_owners_verb_and_the_state_says_since_when() {
    use pack_gpu_jobs::forms::UnknownBoxState::LettingGoSince;
    let (mut vault, line, _) = vault_with(true);
    name_the_account(&mut vault, line);
    let stray = || vec![running(rent_filler::DELETE_DOES_NOT_TAKE, pack_gpu_jobs::forms::key_label(account()))];
    let listed = the_sweep_shows(&mut vault, true, stray());
    let unknown = listed[0].unknown;
    let let_go = |vault: &mut Vault| {
        let let_go = vault.owner_answer(verbs::UNKNOWN_BOX_LET_GO, &BoxRef { box_id: unknown }, home());
        vault.done_or_confirmed(let_go, &verbs::UNKNOWN_BOX_LET_GO);
        let listed: Vec<pack_gpu_jobs::forms::UnknownBoxSeen> = vault.owner(verbs::UNKNOWN_BOX_LIST, &(), home());
        listed[0].row.state
    };
    let LettingGoSince { since, still_shown: false } = let_go(&mut vault) else { panic!("the provider took the request: the box is letting go") };
    // With no report since, the request may yet take: a second call sends nothing.
    assert_eq!((let_go(&mut vault), downs(&mut vault)), (LettingGoSince { since, still_shown: false }, 1));
    // A later report still shows the box: the request did not take, and the Owner's verb asks again.
    let listed = the_sweep_shows(&mut vault, true, stray());
    assert_eq!(listed[0].row.state, LettingGoSince { since, still_shown: true }, "the state says since when, and that it is still shown");
    assert_eq!((let_go(&mut vault), downs(&mut vault)), (LettingGoSince { since, still_shown: false }, 2), "a second request went out, and the first moment is kept");
}

/// The label is the port's. A report whose label has another form (here the 40 hex characters a filler once made)
/// proves nothing about any box: before, the vault's own running box was then shown to the Owner as a stray.
#[test]
fn a_report_with_a_label_of_another_form_is_refused_whole_and_no_row_changes() {
    let (mut vault, box_id) = a_box_whose_create_is_told(Some(true));
    vault.tick_after(31_000);
    let before = boxes(&mut vault);
    let stray = running("box-stray", pack_gpu_jobs::forms::key_label(account()));
    let listed = the_sweep_shows(&mut vault, true, vec![running("box-known", box_id.to_hex()[..40].to_string()), stray]);
    assert!(listed.is_empty(), "nothing of the report is recorded: neither the vault's own box nor the stray beside it is shown as unknown");
    assert_eq!((boxes(&mut vault), downs(&mut vault)), (before, 0), "no row of a box changed and nothing was sent");
    assert!(!pack_gpu_jobs::forms::is_key_label(&box_id.to_hex()[..40]) && pack_gpu_jobs::forms::is_key_label(&pack_gpu_jobs::forms::key_label(box_id)));
}

/// A box that is up at its provider under the name `resource` and whose order closed with no attempt: it may be let
/// go, and the placing loop's next pass sends the request.
fn a_box_that_is_up_and_may_be_let_go(resource: &str) -> (Vault, Id) {
    a_box_up_at(rent_filler::provider(true), resource)
}

pub(super) fn a_box_up_at(provider: (core_pack_api::Declaration, rent_filler::Provider), resource: &str) -> (Vault, Id) {
    let (mut vault, line, order) = vault_of(provider);
    name_the_account(&mut vault, line);
    let rented: BoxOutcome = decode(&done(rent(&mut vault, order, line), &verbs::BOX_RENT).0);
    the_provider_shows(&mut vault, rented.box_id, RentState::Up { resource: resource.into(), rate: RATE, machine: None });
    for _ in 0..2 {
        vault.tick_after(31_000);
    }
    assert_eq!(boxes(&mut vault).iter().map(|row| (row.state, row.resource.clone())).collect::<Vec<_>>(), vec![(BoxState::Up, Some(resource.to_string()))]);
    let closed: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &pack_gpu_jobs::forms::CancelArgs { order, why: words::STOPPED, key: None }, home());
    assert_eq!(closed.state, pack_gpu_jobs::forms::OrderState::Cancelled);
    (vault, rented.box_id)
}

pub(super) fn the_provider_shows(vault: &mut Vault, box_id: Id, state: RentState) {
    done(vault.owner_answer(rent_filler::BECOMES, &rent_filler::Becomes { key: box_id, state }, home()), &rent_filler::BECOMES);
}

/// The requests the provider counted, and each box's state with the requests its row counts.
pub(super) fn let_go_so_far(vault: &mut Vault) -> (u32, Vec<(BoxState, u32)>) {
    (downs(vault), boxes(vault).iter().map(|row| (row.state, row.downs)).collect())
}

/// A request to take a box down that its provider refused, or whose delete failed there later, left the box "letting
/// go" for good: it was only looked up from then on, and a look-up that showed it up changed nothing. It billed to
/// its end, and its kept disk after it.
#[test]
fn a_box_whose_delete_the_provider_refused_and_still_shows_up_is_asked_to_go_again_after_the_wait_and_not_before_and_gone_settles_it() {
    let (mut vault, _) = a_box_that_is_up_and_may_be_let_go(rent_filler::DELETE_REFUSED_ONCE);
    set(&mut vault, keys::RENT_DOWN_AGAIN_AFTER_MS, Value::Int(100_000));
    vault.tick_after(31_000);
    assert_eq!(let_go_so_far(&mut vault), (1, vec![(BoxState::LettingGo, 1)]), "the provider refused the delete: the box is letting go, and the request is counted on its row");
    // The provider still shows the box up. Three passes inside the wait of the Setting ask nothing again.
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    assert_eq!(let_go_so_far(&mut vault), (1, vec![(BoxState::LettingGo, 1)]), "inside the wait no second request goes out");
    // The pass after the wait asks again; the provider takes the box down, and that settles it.
    vault.tick_after(31_000);
    assert_eq!(let_go_so_far(&mut vault), (2, vec![(BoxState::Gone, 2)]), "a second request went out after the wait, and gone settles the box");
}

#[test]
fn a_look_up_that_says_the_last_delete_failed_and_a_persons_own_let_go_each_ask_a_box_that_is_letting_go_again_at_once() {
    let (mut vault, box_id) = a_box_that_is_up_and_may_be_let_go(rent_filler::DELETE_DOES_NOT_TAKE);
    vault.tick_after(31_000);
    assert_eq!(let_go_so_far(&mut vault), (1, vec![(BoxState::LettingGo, 1)]), "the provider took the request and still shows the box");
    // The provider says, with the port's word, that its last delete failed: the next pass asks again, inside the wait.
    the_provider_shows(&mut vault, box_id, RentState::Refused { word: words::RENT_DELETE_FAILED });
    vault.tick_after(31_000);
    assert_eq!(let_go_so_far(&mut vault), (2, vec![(BoxState::LettingGo, 2)]), "a failed delete is asked again at once");
    // The provider shows the box up again. A person's own let-go does not wait either.
    the_provider_shows(&mut vault, box_id, RentState::Up { resource: rent_filler::DELETE_DOES_NOT_TAKE.into(), rate: RATE, machine: None });
    let let_go = vault.owner_answer(verbs::BOX_LET_GO, &BoxRef { box_id }, home());
    vault.done_or_confirmed(let_go, &verbs::BOX_LET_GO);
    assert_eq!(let_go_so_far(&mut vault), (3, vec![(BoxState::LettingGo, 3)]), "a person's let-go sends one request at once, counted like the loop's");
}

/// The twin of the refused delete: a box that is letting go and that its provider stopped by itself, its disk kept,
/// was written lost at the next look-up, and its delete was never asked again: the kept disk billed on.
#[test]
fn a_box_that_is_letting_go_and_that_its_provider_stopped_with_its_disk_kept_is_not_written_lost_and_is_asked_to_go_again_after_the_wait() {
    let (mut vault, box_id) = a_box_that_is_up_and_may_be_let_go(rent_filler::DELETE_REFUSED_ONCE);
    vault.tick_after(31_000);
    the_provider_shows(&mut vault, box_id, RentState::TakenAway);
    vault.tick_after(31_000);
    assert_eq!(let_go_so_far(&mut vault), (1, vec![(BoxState::LettingGo, 1)]), "the delete is still owed: the box is not written lost, and inside the wait nothing is asked");
    vault.tick_after(pack_gpu_jobs::declaration::defaults::RENT_DOWN_AGAIN_AFTER_MS as u64);
    assert_eq!(let_go_so_far(&mut vault), (2, vec![(BoxState::Gone, 2)]), "after the wait the delete is asked again, and gone settles the box");
}

/// The placing loop is judged at the vault's level, and a provider answers for a box only where its rows of the
/// account stand. A look-up that named no place was refused there before any read: no box was written up, a failed
/// delete was never asked again, and no box was settled. Every call of the port for a box names the box's place.
#[test]
fn the_loops_look_up_names_the_boxs_place_so_a_provider_that_answers_only_where_its_account_stands_is_reached_and_the_box_is_settled() {
    let (mut vault, box_id) = a_box_that_is_up_and_may_be_let_go(rent_filler::DELETE_DOES_NOT_TAKE);
    assert_eq!(boxes(&mut vault).iter().map(|row| row.state).collect::<Vec<_>>(), vec![BoxState::Up], "the look-up reached the provider: the box that was asked for is written up");
    vault.tick_after(31_000);
    assert_eq!(let_go_so_far(&mut vault), (1, vec![(BoxState::LettingGo, 1)]), "the request to take it down reached the provider, which still shows the box");
    // The provider's word that its delete failed is read by the look-up, and the second request goes out.
    the_provider_shows(&mut vault, box_id, RentState::Refused { word: words::RENT_DELETE_FAILED });
    vault.tick_after(31_000);
    assert_eq!(let_go_so_far(&mut vault), (2, vec![(BoxState::LettingGo, 2)]), "the failed delete is asked again, at the box's place");
    the_provider_shows(&mut vault, box_id, RentState::Gone { billed_ms: None });
    vault.tick_after(31_000);
    assert_eq!(let_go_so_far(&mut vault), (2, vec![(BoxState::Gone, 2)]), "the provider's gone, read by the look-up, settles the box");
}

/// The marks of held requests to take a box down (`gpu.box_down`) and the version of every box's row, as stored.
pub(super) fn marks_and_box_versions(vault: &mut Vault) -> (usize, Vec<Id>) {
    let rows = vault.stored_rows();
    vault.reopen();
    (rows.iter().filter(|(key, _)| key.table == kinds::BOX_DOWN).count(), rows.iter().filter(|(key, _)| key.table == kinds::BOX).map(|(_, row)| row.version()).collect())
}

/// ONE standing ask for a box. A request to take a box down whose fill is held for an ask was counted as a request
/// that went out: with the box still shown the loop sent another after each wait, each was held as well, and the
/// ask the Owner had not answered gained a twin at every wait. The held request is bound to the box's row, so the
/// act that is told "held" writes the mark in a row of its own beside the box and leaves the box's row as it stands:
/// written on the box's row, the mark itself would end the request refused at the Owner's yes.
#[test]
fn a_down_held_for_an_ask_stands_as_one_ask_for_its_box_through_four_passes_of_its_marks_wait_and_the_owners_yes_sends_it_once() {
    let (mut vault, box_id) = a_box_up_at(rent_filler::provider_whose_down_asks(), "box-of-a-provider-that-asks");
    set(&mut vault, keys::RENT_DOWN_AGAIN_AFTER_MS, Value::Int(200_000));
    let asks_before = vault.open_asks().len();
    let (_, box_before) = marks_and_box_versions(&mut vault);
    vault.tick_after(31_000);
    assert_eq!((vault.open_asks().len() - asks_before, downs(&mut vault), marks_and_box_versions(&mut vault)), (1, 0, (1, box_before.clone())), "the request is held: one ask, nothing went out, the mark stands beside the box, and the box's row is not written");
    // Four passes inside the mark's wait, the provider showing the box up at each look-up: no second request, so no
    // second ask (what follows past that wait: `box_marks`).
    for _ in 0..4 {
        vault.tick_after(41_000);
    }
    assert_eq!((vault.open_asks().len() - asks_before, downs(&mut vault), marks_and_box_versions(&mut vault)), (1, 0, (1, box_before)), "after four passes ONE ask stands for the box, whose row stands as the held request read it and counts no request that went out");
    // The Owner's yes sends the one request; the provider takes the box down, and the look-up reads it gone.
    let (_, refused) = vault.confirm_every_open_ask();
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!((vault.open_asks().len() - asks_before, downs(&mut vault)), (0, 1), "one request went out on his yes");
    the_provider_shows(&mut vault, box_id, RentState::Gone { billed_ms: None });
    vault.tick_after(41_000);
    assert_eq!((vault.open_asks().len() - asks_before, downs(&mut vault), boxes(&mut vault).iter().map(|row| (row.state, row.downs)).collect::<Vec<_>>(), marks_and_box_versions(&mut vault).0), (0, 1, vec![(BoxState::Gone, 0)], 0), "the provider's gone settles the box and takes the mark away, and nothing more was asked");
}

/// Every field of the request to take a box down is read from the box's row, and the request may be held: its call
/// names that row, at the version the loop read. A box's row that changes between the ask and the Owner's yes (here
/// its provider ends the box by itself, and the look-up writes it gone) ends the held request refused: his yes was
/// a yes to the row as it stood, and nothing is sent for a row he was not shown.
#[test]
fn a_held_down_whose_boxs_row_changed_between_the_ask_and_the_owners_yes_ends_envelope_changed_and_nothing_is_sent() {
    let (mut vault, box_id) = a_box_up_at(rent_filler::provider_whose_down_asks(), "box-that-goes-by-itself");
    let asks_before = vault.open_asks().len();
    vault.tick_after(31_000);
    assert_eq!((vault.open_asks().len() - asks_before, downs(&mut vault), marks_and_box_versions(&mut vault).0), (1, 0, 1), "the request is held and marked beside the box");
    the_provider_shows(&mut vault, box_id, RentState::Gone { billed_ms: None });
    vault.tick_after(31_000);
    assert_eq!((boxes(&mut vault).iter().map(|row| row.state).collect::<Vec<_>>(), marks_and_box_versions(&mut vault).0), (vec![BoxState::Gone], 0), "the look-up wrote the box gone and took the mark of the held request away");
    let (receipts, _) = vault.confirm_every_open_ask();
    let ended: Vec<String> = receipts.iter().filter_map(|receipt| Some(format!("{} {}", receipt.verb, receipt.word.as_ref()?))).collect();
    assert_eq!(ended, vec![format!("{} gate.envelope_changed", rent_filler::entry("down"))], "the yes to a row that changed drops the held request of the provider's entry, and nothing is sent");
    assert_eq!((vault.open_asks().len() - asks_before, downs(&mut vault)), (0, 0), "no request reached the provider, and no ask is left");
}

/// The mark of a held request lies beside its box (`<box id>/`) and goes with the box's erase. The pack is switched
/// off: the erase is the core's own, and no code of the pack runs for it.
#[test]
fn an_erase_of_a_box_takes_the_mark_of_its_held_down_with_it() {
    let (mut vault, box_id) = a_box_up_at(rent_filler::provider_whose_down_asks(), "box-that-is-erased");
    vault.tick_after(31_000);
    let of_the_box = |vault: &mut Vault| {
        let mut tables: Vec<String> = vault.stored_rows().into_iter().filter(|(key, _)| kinds::ALL.contains(&key.table) && key.key.starts_with(&box_id.to_stored())).map(|(key, _)| key.table.to_string()).collect();
        tables.sort();
        vault.reopen();
        tables
    };
    assert_eq!(of_the_box(&mut vault), vec![kinds::BOX.to_string(), kinds::BOX_DOWN.to_string()], "before the erase the box has its row and the mark of its held request");
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_gpu_jobs::PACK, vault_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&core_pack_api::rows::store::RowKey::by_id(kinds::BOX, box_id), home());
    assert_eq!(of_the_box(&mut vault), Vec::<String>::new(), "no row of the pack is left of the erased box");
}

/// The request to take an unknown box down is made from the row `gpu.unknown_box` (the account, the provider's name
/// of the box), and it may be held: its call names that row at the version the verb read. A row that changes
/// between the ask and the Owner's yes (here a whole report no longer shows the box, and it is written gone) ends
/// the held request refused: nothing is sent for a row he was not shown.
#[test]
fn a_held_down_of_an_unknown_box_whose_row_changed_between_the_ask_and_the_owners_yes_ends_envelope_changed_and_nothing_is_sent() {
    use pack_gpu_jobs::forms::UnknownBoxState;
    let (mut vault, line, _) = vault_of(rent_filler::provider_whose_down_asks());
    name_the_account(&mut vault, line);
    let listed = the_sweep_shows(&mut vault, true, vec![running("box-stray", pack_gpu_jobs::forms::key_label(account()))]);
    let unknown = listed[0].unknown;
    let asks_before = vault.open_asks().len();
    // The Owner's own call is never held. A member's let-go asks the Owner first (a loss of data with no copy);
    // after his yes it runs, and the provider's own entry asks for the request itself.
    let bea = vault.let_in("Bea", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(bea.person), None, &[verbs::UNKNOWN_BOX_LET_GO], core_grant::Reach::At(home()));
    let first = vault.call_as(&bea.key, verbs::UNKNOWN_BOX_LET_GO, &BoxRef { box_id: unknown }, home());
    let CallAnswer::Held { held, .. } = first else { panic!("a member's let-go asks the Owner first") };
    vault.answer_the_ask_of(held);
    let (_, refused) = vault.ticks_and_refusals(8);
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!((vault.open_asks().len() - asks_before, downs(&mut vault)), (1, 0), "the request is held for an ask and nothing went out");
    // A whole report no longer shows the box: its row is written gone.
    let listed = the_sweep_shows(&mut vault, true, Vec::new());
    assert_eq!(listed[0].row.state, UnknownBoxState::Gone);
    let (receipts, refused) = vault.confirm_every_open_ask();
    let ended: Vec<String> = receipts.iter().filter_map(|receipt| Some(format!("{} {}", receipt.verb, receipt.word.as_ref()?))).collect();
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!((vault.open_asks().len() - asks_before, downs(&mut vault)), (0, 0), "no request reached the provider, and no ask is left");
    assert!(ended.contains(&format!("{} gate.envelope_changed", rent_filler::entry("down"))), "the yes to a row that changed drops the held request: {ended:?}");
}

/// The create of a box is asked by the terms of the order's request and to the end its cutoff gives, and it may be
/// held: the rent's calls of the port name the order's row at the version the rent read. An order erased between
/// the ask and the Owner's yes makes no box, and the rent that waited ends refused. An order's row is written once,
/// so its erase is the one change that reaches it; the core ends a held fill of an erased order with the call
/// unbound as well, so this door pins the sentence and does not tell the bound call from the unbound one.
#[test]
fn a_held_create_of_a_box_whose_order_was_erased_between_the_ask_and_the_owners_yes_is_not_sent() {
    let (provider, provider_body) = rent_filler::provider_whose_up_asks();
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(provider.clone(), provider_body));
    vault.install(&declaration());
    vault.install(&provider);
    // The Owner's own call is never held. A member rents from a line she pays herself, for an order that names it.
    let bea = vault.let_in("Bea", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(bea.person), None, &[verbs::BOX_RENT], core_grant::Reach::At(home()));
    let spec = LineSpec { payer: bea.person.0, unit: Unit::new(UnitClass::Cash, UNIT_OF_PAYER), place: home(), issuer: None };
    let line: LineId = vault.owner(Name::new("line.open"), &spec, vault_place());
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &pin(NETWORK_NONE), home());
    let placed: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &PlaceArgs { rent_from: Some(line.0), cutoff_ms: Some(CUTOFF_MS), ..order_of(workload) }, home());
    let order = placed.order;
    name_the_account(&mut vault, line);
    let asks_before = vault.open_asks().len();
    let frame = ActInput { payer: Some(line.0), amount: Some(AMOUNT), args: postcard::to_allocvec(&rent_args(order, 1)).expect("plain data"), ..ActInput::default() };
    // Her rent asks the Owner first. After his yes it runs, and the provider's own entry asks for the create itself.
    let CallAnswer::Held { held, .. } = vault.call(Some(bea.key), verbs::BOX_RENT, frame, home()) else { panic!("a member's rent asks the Owner first") };
    vault.answer_the_ask_of(held);
    let (_, refused) = vault.ticks_and_refusals(8);
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!((vault.open_asks().len() - asks_before, asked(&mut vault).len()), (1, 0), "the create is held for an ask of its own, and nothing reached the provider");
    // The erase takes what was kept of the held create; the rent that waited on it runs again and finds no order.
    vault.erase_confirmed(&core_pack_api::rows::store::RowKey::by_id(kinds::ORDER, order), home());
    let (_, after_the_erase) = vault.ticks_and_refusals(8);
    let (_, after_the_yes) = vault.confirm_every_open_ask();
    let words_told: Vec<Name> = after_the_erase.into_iter().chain(after_the_yes).map(|refusal| refusal.word).collect();
    assert_eq!(words_told, vec![words::NO_SUCH_ORDER], "the rent ends refused: its order is gone");
    assert_eq!(asked(&mut vault).iter().map(|one| one.ups).sum::<u32>(), 0, "no box was asked of the provider for the erased order");
    assert_eq!(vault.open_asks().len() - asks_before, 0, "no ask is left");
}

/// A person's let-go is bound to the box's row like the loop's. A caller who is asked first names the box's row in
/// the frame (`ActInput::binds`): the Owner's ONE yes then covers the let-go and its request to the provider.
#[test]
fn a_members_let_go_whose_frame_names_the_boxs_row_is_one_ask_and_one_down_under_the_owners_one_yes() {
    let (mut vault, box_id) = a_box_up_at(rent_filler::provider_whose_down_asks_in_the_class_of_the_let_go(), "box-a-member-lets-go");
    let bea = vault.let_in("Bea", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(bea.person), None, &[verbs::BOX_LET_GO], core_grant::Reach::At(home()));
    let asks_before = vault.open_asks().len();
    let frame = ActInput { args: postcard::to_allocvec(&BoxRef { box_id }).expect("plain data"), binds: vec![core_pack_api::rows::store::RowKey::by_id(kinds::BOX, box_id)], ..ActInput::default() };
    let CallAnswer::Held { held, .. } = vault.call(Some(bea.key), verbs::BOX_LET_GO, frame, home()) else { panic!("a member's let-go asks the Owner first") };
    assert_eq!((vault.open_asks().len() - asks_before, downs(&mut vault)), (1, 0), "one ask, and nothing went out before his yes");
    vault.answer_the_ask_of(held);
    let (_, refused) = vault.ticks_and_refusals(8);
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!((vault.open_asks().len() - asks_before, downs(&mut vault)), (0, 1), "his one yes covered the let-go and its request: one request went out, and no second ask stands");
}

/// Every act that writes a box's row takes the mark of its held request away, so an ask can stand with no mark.
/// Here the loop's request is held, and the Owner then lets the box go himself: his own call is not held, sends one
/// request at once and writes the box's row. His later yes to the old ask sends nothing more: that request was
/// bound to the row as it stood.
#[test]
fn a_held_down_whose_box_the_owner_then_lets_go_himself_ends_envelope_changed_at_his_yes_and_one_request_was_sent() {
    let (mut vault, box_id) = a_box_up_at(rent_filler::provider_whose_down_asks(), rent_filler::DELETE_DOES_NOT_TAKE);
    let asks_before = vault.open_asks().len();
    vault.tick_after(31_000);
    assert_eq!((vault.open_asks().len() - asks_before, downs(&mut vault), marks_and_box_versions(&mut vault).0), (1, 0, 1), "the loop's request is held and marked beside the box");
    done(vault.owner_answer(verbs::BOX_LET_GO, &BoxRef { box_id }, home()), &verbs::BOX_LET_GO);
    assert_eq!((let_go_so_far(&mut vault), marks_and_box_versions(&mut vault).0), ((1, vec![(BoxState::LettingGo, 1)]), 0), "his own request went out at once, is counted on the box's row, and the mark is gone");
    let (receipts, _) = vault.confirm_every_open_ask();
    let ended: Vec<String> = receipts.iter().filter_map(|receipt| Some(format!("{} {}", receipt.verb, receipt.word.as_ref()?))).collect();
    assert_eq!(ended, vec![format!("{} gate.envelope_changed", rent_filler::entry("down"))], "the yes to the old ask drops the held request");
    assert_eq!((vault.open_asks().len() - asks_before, downs(&mut vault)), (0, 1), "one request reached the provider in all, and no ask is left");
}
