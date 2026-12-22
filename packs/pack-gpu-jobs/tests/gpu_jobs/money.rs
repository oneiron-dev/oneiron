//! Money leaving and data with no copy: the rent and the let-go of a box, against a real line of the vault and a
//! small provider pack. What the core cannot carry yet (what an effect cost; a paid request on the hold of its
//! work) is not proved here and is said in the pack's notes.

use super::gate::{home, order_of, pin, set, vault_place};
use super::rent_filler::{self, Asked, BOXES, PROVIDER, RATE};
use core_gate::core_body::part_b::line::LineSeen;
use core_gate::types::CallAnswer;
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use pack_gpu_jobs::declaration::UNIT_OF_PAYER;
use pack_gpu_jobs::forms::{BoxOutcome, BoxQuote, BoxRef, BoxRow, BoxState, NETWORK_NONE, OrderOutcome, PlaceArgs, RentArgs, RentState, UpTold, WorkloadRef};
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
pub(super) fn counted(vault: &mut Vault, line: LineId) -> (u64, u64) {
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
