//! The sentences of the pack's gate, each as one door through the base host in a rooted vault, named as the
//! sentence it proves; and the four every pack owes.

use super::scope_filler::{self, FILLER, FINISH, Finish, LOSE, RUN, Run, SCOPE_FORM, machine};
use core_gate::types::{CallAnswer, CallId};
use core_grant::Reach;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_gpu_jobs::forms::{AttemptPhase, AttemptRow, CancelArgs, DeviceClaim, Limits, NETWORK_NONE, OrderClass, OrderFound, OrderListed, OrderOutcome, OrderRef, OrderSeen, OrderState, OutputAsk, OutputsSeen, PlaceArgs, PlacementRow, Request, ScopeKey, ScopeState, Sharing, Wait, Wishes, WorkloadPin, WorkloadRef};
use pack_gpu_jobs::{body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, Vault, decode, done, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;

const SET: Name = Name::new("setting.set");

/// A world of the vault for orders, and another one.
pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("gpu.test_world"), &[b"home"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("gpu.test_world"), &[b"elsewhere"]))
}

/// The place of the vault's own rows, where the core's own verbs are called.
pub fn vault_place() -> Place {
    core_vault::log::log_place()
}

/// A rooted vault with the pack and the pack that fills its scope, each installed with the core's verb and a tick.
fn vault() -> Vault {
    let (filler, filler_body) = scope_filler::filler();
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(filler.clone(), filler_body));
    vault.install(&declaration());
    vault.install(&filler);
    vault
}

/// The Owner sets a Setting at the vault; a risky one is confirmed by him.
pub fn set(vault: &mut Vault, key: Name, value: Value) {
    let answer = vault.set(None, key, value);
    vault.done_or_confirmed(answer, &SET);
}

/// The Owner names the pack that fills the scope and lets the machine run work.
pub(super) fn serving(vault: &mut Vault) {
    set(vault, keys::SCOPE_FILLED_BY, Value::Text(FILLER.into()));
    set(vault, keys::MACHINE_EXECUTION, Value::Name(Name::new("on")));
}

pub fn pin(network: Name) -> WorkloadPin {
    let device = DeviceClaim { kind: Name::new("gpu"), count: 1, memory_mib: 16_000, features: Vec::new(), sharing: Sharing::Exclusive };
    let request = Request { threads: 4, memory_mib: 8_000, disk_mib: 1_000, devices: vec![device], tools: Vec::new(), whole_machine: false };
    WorkloadPin { spec: b"the workload's own text".to_vec(), scope_form: SCOPE_FORM, args: vec!["--steps".into(), "3".into()], request, network, require: Vec::new(), outputs: vec!["model.bin".into()], retry_safe: true, resumable: false }
}

pub fn order_of(workload: Id) -> PlaceArgs {
    PlaceArgs { workload, request: None, cutoff_ms: None, limits: Limits::default(), wishes: Wishes::default(), class: OrderClass::Normal, wait: Wait::Open, retry_on: Vec::new(), rent_from: None, after: None, output_to: None }
}

/// The Owner pins the workload and places one order of it at `home`.
fn placed(vault: &mut Vault) -> Id {
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &pin(NETWORK_NONE), home());
    let outcome: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &order_of(workload), home());
    assert_eq!(outcome.state, OrderState::Open { blocked: Vec::new(), earliest: None }, "a new order is open and holds nothing");
    outcome.order
}

/// `n` passes of both loops: the clock moves past their cadence each time.
pub(super) fn passes(vault: &mut Vault, n: usize) {
    for _ in 0..n {
        let report = vault.tick_after(31_000);
        assert!(report.refused.is_empty(), "a pass of the loops is not refused: {:?}", report.refused);
    }
}

fn seen(vault: &mut Vault, order: Id) -> OrderSeen {
    vault.owner(verbs::ORDER_READ, &OrderRef { order }, home())
}

/// The rows of one table as stored (the vault is closed for the scan and opened again).
fn stored<T: Serialize + DeserializeOwned>(vault: &mut Vault, table: &Name) -> Vec<T> {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| &key.table == table).filter_map(|(_, row)| row.read_in_form::<T>().ok()).collect();
    vault.reopen();
    rows
}

/// What the scope's filler keeps: one row for each key it was asked to launch.
pub(super) fn runs(vault: &mut Vault) -> Vec<Run> {
    let rows = vault.rows_of::<Run>(&RUN);
    vault.reopen();
    rows
}

/// The rows of the six kinds that go with an order, by the order's stored id at the head of the key.
fn rows_of_the_order(vault: &mut Vault, order: Id) -> Vec<String> {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("gpu.") && key.key.starts_with(&order.to_stored())).map(|(key, _)| key.table.to_string()).collect();
    vault.reopen();
    rows
}

/// An order whose attempt one runs at the scope: placed by the placing loop, launched by the serving loop.
fn running(vault: &mut Vault) -> Id {
    serving(vault);
    let order = placed(vault);
    passes(vault, 3);
    let read = seen(vault, order);
    assert_eq!(read.state.state, OrderState::Placed { n: 1 }, "the placing loop placed attempt one: {:?}", read.state);
    assert_eq!(read.attempts.iter().map(|(n, attempt)| (*n, attempt.phase)).collect::<Vec<_>>(), vec![(1, AttemptPhase::Running)], "the serving loop launched it");
    order
}

#[test]
fn with_a_pack_filling_the_scope_an_order_is_pinned_placed_launched_ended_and_done_with_no_step_by_hand_and_no_row_of_line_changed() {
    let mut vault = vault();
    let line_rows = |vault: &mut Vault| {
        let rows: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("line.")).collect();
        vault.reopen();
        rows
    };
    let before = line_rows(&mut vault);
    let order = running(&mut vault);
    let read = seen(&mut vault, order);
    let [(1, placement)] = read.placements.as_slice() else { panic!("one placement: {:?}", read.placements) };
    assert_eq!((placement.machine, placement.devices.clone()), (machine(), vec!["gpu0".to_string()]), "placed on the one machine, on its device");
    // The workload ends on the machine: it exits with 0 and returns the output its pin names.
    let bytes = b"the bytes of the model that came home".to_vec();
    let finish = Finish { key: placement.key, exit: 0, occupied_ms: 5_000, outputs: vec![("model.bin".into(), bytes.clone())] };
    done(vault.owner_answer(FINISH, &finish, vault_place()), &FINISH);
    passes(&mut vault, 3);
    let read = seen(&mut vault, order);
    assert_eq!(read.state.state, OrderState::Done, "the order is done: {:?}", read);
    let [(1, attempt)] = read.attempts.as_slice() else { panic!("one attempt: {:?}", read.attempts) };
    assert_eq!((attempt.phase, attempt.end.as_ref().map(|end| (end.cause.clone(), end.exit))), (AttemptPhase::Ended, Some((words::EXITED, Some(0)))));
    let home_bytes: OutputsSeen = vault.owner(verbs::OUTPUT_READ, &OutputAsk { order, n: 1, name: Some("model.bin".into()), from: 0, len: bytes.len() as u64 }, home());
    assert_eq!(home_bytes.bytes, bytes, "the output came home, byte for byte");
    // ANOTHER PACK reads the order and a stretch of the output, through the two read verbs this pack declares: at
    // the order's place it is answered the outputs at the end of `gpu.order.read` and the stretch it asked for.
    let asks = (OrderRef { order }, OutputAsk { order, n: 1, name: Some("model.bin".into()), from: 4, len: 5 });
    let (seen_bytes, stretch): (Vec<u8>, Result<Vec<u8>, String>) = vault.owner(scope_filler::READS, &asks, home());
    let by_a_pack: OrderSeen = decode(&seen_bytes);
    let row = pack_gpu_jobs::forms::OutputRow { hash: core_pack_api::rows::store::BlobHash::of(&bytes), bytes: bytes.len() as u64, declared: true, refused: None };
    assert_eq!(by_a_pack.outputs, vec![(1, "model.bin".to_string(), row)], "the order's outputs: the attempt, the name, the row");
    assert_eq!(decode::<OutputsSeen>(&stretch.expect("the stretch is answered")).bytes, bytes[4..9].to_vec(), "a stretch of the output's bytes");
    // Called at another place, the same pack is answered that the order is not there, for both reads.
    let out_of_reach = refused(vault.owner_answer(scope_filler::READS, &asks, elsewhere()));
    assert_eq!(out_of_reach.word, words::NO_SUCH_ORDER, "an order out of reach is answered as one that is not there");
    assert!(matches!(runs(&mut vault).as_slice(), [Run { forgotten: true, .. }]), "and the scope was then told it may clean the payload");
    assert_eq!(runs(&mut vault).iter().map(|run| run.asked).collect::<Vec<_>>(), vec![1], "the scope was asked to launch once");
    assert_eq!(line_rows(&mut vault), before, "no row of Line changed");
}

#[test]
fn placing_twice_under_one_act_id_is_one_order_and_a_workload_is_written_once() {
    let mut vault = vault();
    let first: WorkloadRef = vault.owner(verbs::WORKLOAD_PIN, &pin(NETWORK_NONE), home());
    let again: WorkloadRef = vault.owner(verbs::WORKLOAD_PIN, &pin(NETWORK_NONE), home());
    assert_eq!(first, again, "the same pin has the same digest");
    let frame = ActInput { args: postcard::to_allocvec(&order_of(first.workload)).expect("plain data"), ..ActInput::default() }.encode();
    let place_under_one_id = |vault: &mut Vault| -> OrderOutcome {
        let answer = vault.host().call_with_this_machines_key(CallId::of(&[b"one placing act"]), verbs::ORDER_PLACE, frame.clone(), home()).expect("this machine keeps the Owner's key");
        decode(&done(answer, &verbs::ORDER_PLACE).0)
    };
    let (one, two) = (place_under_one_id(&mut vault), place_under_one_id(&mut vault));
    assert_eq!(one.order, two.order, "one act id, one order");
    // The same act again after its workload was withdrawn: it is answered the order it placed, not a refusal.
    let _: WorkloadRef = vault.owner(verbs::WORKLOAD_WITHDRAW, &first, home());
    assert_eq!(place_under_one_id(&mut vault).order, one.order, "the same act again answers its order, whatever changed since");
    let _: WorkloadRef = vault.owner(verbs::WORKLOAD_PIN, &pin(NETWORK_NONE), home());
    assert_eq!(stored::<pack_gpu_jobs::forms::OrderRow>(&mut vault, &kinds::ORDER).len(), 1, "one order row");
    assert_eq!(stored::<pack_gpu_jobs::forms::WorkloadRow>(&mut vault, &kinds::WORKLOAD).len(), 1, "the workload is written once");
}

#[test]
fn a_workload_that_opens_a_network_is_refused_on_place_and_asks_as_a_send_on_place_open() {
    let mut vault = vault();
    let bea = vault.let_in("Bea", Some(home()));
    vault.give(Holder::person(bea.person), None, &[verbs::ORDER_PLACE_OPEN], Reach::At(home()));
    let WorkloadRef { workload } = vault.done_by(Some(bea.key), verbs::WORKLOAD_PIN, &pin(Name::new("internet")), home());
    let refusal = refused(vault.call_as(&bea.key, verbs::ORDER_PLACE, &order_of(workload), home()));
    assert_eq!(refusal.word, words::NEEDS_PLACE_OPEN);
    assert!(refusal.why.contains(verbs::ORDER_PLACE_OPEN.as_str()), "the refusal names the verb that would place it: {}", refusal.why);
    let asked = vault.call_as(&bea.key, verbs::ORDER_PLACE_OPEN, &order_of(workload), home());
    assert!(matches!(asked, CallAnswer::Held { .. }), "a member's order that opens a network is held as a send: {asked:?}");
    assert!(stored::<pack_gpu_jobs::forms::OrderRow>(&mut vault, &kinds::ORDER).is_empty(), "no order stands while the ask is open");
}

#[test]
fn after_a_close_and_a_reopen_once_the_attempt_row_is_committed_and_a_tick_the_scope_saw_one_launch_and_the_order_has_one_attempt() {
    let mut vault = vault();
    let order = running(&mut vault);
    vault.reopen();
    passes(&mut vault, 3);
    let read = seen(&mut vault, order);
    assert_eq!((read.placements.len(), read.attempts.len()), (1, 1), "one placement, one attempt: {read:?}");
    assert_eq!(runs(&mut vault).iter().map(|run| run.asked).collect::<Vec<_>>(), vec![1], "the scope saw one launch");
}

#[test]
fn attempt_two_is_not_placed_while_attempt_one_is_open() {
    let mut vault = vault();
    let order = running(&mut vault);
    passes(&mut vault, 4);
    assert_eq!(stored::<PlacementRow>(&mut vault, &kinds::PLACEMENT).len(), 1, "attempt one is open: no second placement");
    assert_eq!(seen(&mut vault, order).state.state, OrderState::Placed { n: 1 });
}

#[test]
fn an_attempt_whose_end_is_not_known_stays_unconfirmed_and_is_not_launched_again() {
    let mut vault = vault();
    let order = running(&mut vault);
    let key = seen(&mut vault, order).placements[0].1.key;
    // The scope loses the key: it cannot tell what became of the workload.
    let lost: ScopeState = vault.owner(LOSE, &ScopeKey { key }, vault_place());
    assert_eq!(lost, ScopeState::CannotTell);
    passes(&mut vault, 4);
    let read = seen(&mut vault, order);
    assert_eq!(read.attempts.iter().map(|(_, attempt)| attempt.phase).collect::<Vec<_>>(), vec![AttemptPhase::Unconfirmed]);
    let OrderState::Open { blocked, .. } = &read.state.state else { panic!("the order waits for its attempt's end: {:?}", read.state) };
    assert_eq!(blocked.iter().map(|reason| reason.word.clone()).collect::<Vec<_>>(), vec![words::ATTEMPT_UNCONFIRMED]);
    assert_eq!(read.placements.len(), 1, "no second attempt is placed");
    assert_eq!(runs(&mut vault).iter().map(|run| run.asked).collect::<Vec<_>>(), vec![1], "and the scope is not asked again");
}

#[test]
fn a_member_of_another_project_reads_no_order_outside_the_calls_place() {
    let mut vault = vault();
    let order = placed(&mut vault);
    assert_eq!(seen(&mut vault, order).order, order, "the Owner reads the order where it was placed");
    let bea = vault.let_in("Bea", Some(elsewhere()));
    assert_eq!(refused(vault.call_as(&bea.key, verbs::ORDER_READ, &OrderRef { order }, elsewhere())).word, words::NO_SUCH_ORDER, "with the power, in her own place: the order is not there");
    let listed: Vec<OrderListed> = vault.done_by(Some(bea.key), verbs::ORDER_LIST, &(), elsewhere());
    assert!(listed.is_empty(), "and her list holds none: {listed:?}");
    let at_home = refused(vault.call_as(&bea.key, verbs::ORDER_READ, &OrderRef { order }, home()));
    assert_ne!(at_home.word, words::NO_SUCH_ORDER, "in the order's place she holds no power, and is not told it is there: {at_home:?}");
}

#[test]
fn a_guest_reads_an_order_and_can_place_none() {
    let mut vault = vault();
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &pin(NETWORK_NONE), home());
    let outcome: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &order_of(workload), home());
    let gus = vault.let_in("Gus", None);
    vault.give(Holder::person(gus.person), Some(roles::GUEST), &[], Reach::At(home()));
    let read: OrderSeen = vault.done_by(Some(gus.key), verbs::ORDER_READ, &OrderRef { order: outcome.order }, home());
    assert_eq!(read.order, outcome.order);
    let refusal = refused(vault.call_as(&gus.key, verbs::ORDER_PLACE, &order_of(workload), home()));
    assert!(!refusal.word.as_str().starts_with("gpu."), "the Gate refuses a guest's order before the body runs: {refusal:?}");
    assert_eq!(stored::<pack_gpu_jobs::forms::OrderRow>(&mut vault, &kinds::ORDER).len(), 1, "no second order stands");
}

#[test]
fn an_erase_of_an_order_removes_its_rows_of_open_cancel_state_placement_attempt_and_output() {
    let mut vault = vault();
    // One order that ran to its end with an output, and one that was cancelled while it waited.
    let done_order = running(&mut vault);
    let key = seen(&mut vault, done_order).placements[0].1.key;
    done(vault.owner_answer(FINISH, &Finish { key, exit: 0, occupied_ms: 1_000, outputs: vec![("model.bin".into(), b"what the attempt returned".to_vec())] }, vault_place()), &FINISH);
    passes(&mut vault, 3);
    let waiting = placed(&mut vault);
    let open = rows_of_the_order(&mut vault, waiting);
    assert!(open.contains(&kinds::OPEN.to_string()), "a waiting order has its open row: {open:?}");
    let _: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &CancelArgs { order: waiting, why: words::STOPPED, key: None }, home());
    // A third order that is still open at the erase: placed after the last pass, so no loop closed or cancelled it.
    let still_open = placed(&mut vault);
    let (ran, cancelled) = (rows_of_the_order(&mut vault, done_order), rows_of_the_order(&mut vault, waiting));
    for kind in [kinds::ORDER, kinds::ORDER_STATE, kinds::PLACEMENT, kinds::ATTEMPT, kinds::OUTPUT] {
        assert!(ran.contains(&kind.to_string()), "before the erase the order that ran has a row of {kind}: {ran:?}");
    }
    assert!(cancelled.contains(&kinds::CANCEL.to_string()) && cancelled.contains(&kinds::ORDER_STATE.to_string()), "and the cancelled one its cancel and state rows: {cancelled:?}");
    // The pack is switched off: the erase is the core's own, and no code of the pack runs for it.
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_gpu_jobs::PACK, vault_place()), &core_pack::verbs::SWITCH_OFF);
    assert_eq!(refused(vault.owner_answer(verbs::ORDER_LIST, &(), home())).word.as_str(), "gate.no_such_verb", "switched off, the pack's verbs are gone");
    let open = rows_of_the_order(&mut vault, still_open);
    assert!(open.contains(&kinds::OPEN.to_string()), "at the erase the third order has its `gpu.open` row: {open:?}");
    for order in [done_order, waiting, still_open] {
        vault.erase(&RowKey::by_id(kinds::ORDER, order), home());
        assert_eq!(rows_of_the_order(&mut vault, order), Vec::<String>::new(), "no row of the pack is left of the erased order");
    }
    // The scope was told it may clean its payload once the output was home, so its own row holds the bytes no more.
    assert_eq!(vault.tables_holding(b"what the attempt returned"), Vec::<String>::new(), "no stored row holds the output's bytes");
}

#[test]
fn a_machine_whose_execution_is_off_launches_nothing_and_a_members_change_of_that_key_is_refused() {
    let mut vault = vault();
    set(&mut vault, keys::SCOPE_FILLED_BY, Value::Text(FILLER.into()));
    let order = placed(&mut vault);
    passes(&mut vault, 3);
    assert!(runs(&mut vault).is_empty(), "with the key at its default, off, the scope is asked for nothing");
    let read = seen(&mut vault, order);
    let OrderState::Open { blocked, .. } = &read.state.state else { panic!("the order waits: {:?}", read.state) };
    assert!(blocked.iter().any(|reason| reason.word == words::EXECUTION_OFF && reason.key == Some(keys::MACHINE_EXECUTION)), "the reason names the Setting that would let it through: {blocked:?}");
    assert!(stored::<AttemptRow>(&mut vault, &kinds::ATTEMPT).is_empty(), "and no attempt exists");
    // Bea is a member whom the Owner lets set the vault's Settings: her change of a normal key of this pack is
    // admitted (by his row it waits for his yes), so her refusal below is for the risky mark of the key and not for
    // a power she lacks.
    let bea = vault.let_in("Bea", Some(home()));
    vault.give(Holder::person(bea.person), None, &[SET], Reach::Vault);
    vault.always_ask_for_reversible_work_of(bea.person);
    let normal = vault.set(Some(bea.key), keys::RANK_OPTIONS_MAX, Value::Int(4));
    assert!(matches!(normal, CallAnswer::Held { .. }), "her change of a normal key is admitted and waits for the Owner's yes: {normal:?}");
    let on = Value::Name(Name::new("on"));
    let refusal = refused(vault.set(Some(bea.key), keys::MACHINE_EXECUTION, on.clone()));
    assert_eq!(refusal.word.as_str(), "setting.risky_needs_owner", "a member's change of the risky key is refused for its mark: {refusal:?}");
    passes(&mut vault, 2);
    assert!(runs(&mut vault).is_empty(), "and nothing launches");
    // The Owner's own change lets the machine run work: the same order is launched.
    set(&mut vault, keys::MACHINE_EXECUTION, on);
    passes(&mut vault, 3);
    assert_eq!(runs(&mut vault).iter().map(|run| run.asked).collect::<Vec<_>>(), vec![1]);
}

#[test]
fn a_cancel_of_an_order_whose_attempt_runs_waits_for_that_attempts_end_and_the_attempt_is_stopped_at_the_scope() {
    let mut vault = vault();
    let order = running(&mut vault);
    let cancelled: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &CancelArgs { order, why: words::STOPPED, key: None }, home());
    assert_eq!(cancelled.state, OrderState::Placed { n: 1 }, "the cancel is recorded, and the order stays where its attempt's end can still land");
    let pending = seen(&mut vault, order);
    assert!(pending.cancelled.is_some() && pending.attempts[0].1.end.is_none(), "recorded, while the attempt still runs: {pending:?}");
    passes(&mut vault, 3);
    let read = seen(&mut vault, order);
    let [(1, attempt)] = read.attempts.as_slice() else { panic!("one attempt: {:?}", read.attempts) };
    assert_eq!((attempt.phase, attempt.end.as_ref().map(|end| end.cause.clone())), (AttemptPhase::Ended, Some(words::STOPPED)), "the serving loop stopped it");
    assert!(matches!(runs(&mut vault).as_slice(), [Run { state: ScopeState::Ended { .. }, asked: 1, .. }]), "the scope ended the one workload it was asked for");
    assert_eq!((read.state.state, read.placements.len()), (OrderState::Cancelled, 1), "the order stays cancelled and is not placed again");
    assert_eq!(refused(vault.owner_answer(verbs::ORDER_CANCEL, &CancelArgs { order, why: words::STOPPED, key: None }, home())).word, words::ORDER_CLOSED, "a closed order is not cancelled twice");
}

#[test]
fn the_owner_writes_off_an_unconfirmed_attempt_only_after_the_wait_and_its_order_then_starts_nothing_more() {
    let mut vault = vault();
    let order = running(&mut vault);
    let key = seen(&mut vault, order).placements[0].1.key;
    let _: ScopeState = vault.owner(LOSE, &ScopeKey { key }, vault_place());
    passes(&mut vault, 2);
    let attempt = pack_gpu_jobs::forms::AttemptRef { order, n: 1 };
    let early = refused(vault.owner_answer(verbs::ATTEMPT_WRITE_OFF, &attempt, home()));
    assert_eq!(early.word, words::WRITE_OFF_TOO_EARLY);
    assert!(early.why.contains(keys::WRITE_OFF_WAIT_MS.as_str()), "the refusal names the Setting of the wait: {}", early.why);
    let bea = vault.let_in("Bea", Some(home()));
    vault.tick_after(3_600_000);
    let hers = refused(vault.call_as(&bea.key, verbs::ATTEMPT_WRITE_OFF, &attempt, home()));
    assert!(!hers.word.as_str().starts_with("gpu."), "a member holds no power to write an attempt off: {hers:?}");
    let written = vault.owner_answer(verbs::ATTEMPT_WRITE_OFF, &attempt, home());
    vault.done_or_confirmed(written, &verbs::ATTEMPT_WRITE_OFF);
    passes(&mut vault, 3);
    let read = seen(&mut vault, order);
    assert_eq!(read.state.state, OrderState::GivenUp { why: words::WRITTEN_OFF });
    assert_eq!(read.attempts.iter().map(|(_, attempt)| (attempt.phase, attempt.end.as_ref().map(|end| end.cause.clone()))).collect::<Vec<_>>(), vec![(AttemptPhase::Ended, Some(words::WRITTEN_OFF))]);
    assert_eq!((read.placements.len(), runs(&mut vault).iter().map(|run| run.asked).collect::<Vec<_>>()), (1, vec![1]), "no second attempt, and the key was not sent again");
}

#[test]
fn an_output_whose_bytes_do_not_match_what_the_machine_stated_is_recorded_as_refused_and_holds_no_bytes() {
    let mut vault = vault();
    let order = running(&mut vault);
    let key = seen(&mut vault, order).placements[0].1.key;
    // The machine states one length and hash and serves other bytes: the stand-in is told so by the output's name.
    done(vault.owner_answer(FINISH, &Finish { key, exit: 0, occupied_ms: 1_000, outputs: vec![("model.bin".into(), scope_filler::SERVED_OTHERWISE.to_vec())] }, vault_place()), &FINISH);
    passes(&mut vault, 3);
    let listed: OutputsSeen = vault.owner(verbs::OUTPUT_READ, &OutputAsk { order, n: 1, name: None, from: 0, len: 0 }, home());
    assert_eq!(listed.outputs.iter().map(|(n, name, row)| (*n, name.as_str(), row.refused.clone())).collect::<Vec<_>>(), vec![(1, "model.bin", Some(words::OUTPUT_MISMATCH))]);
    let bytes = refused(vault.owner_answer(verbs::OUTPUT_READ, &OutputAsk { order, n: 1, name: Some("model.bin".into()), from: 0, len: 4 }, home()));
    assert_eq!(bytes.word, words::OUTPUT_MISMATCH, "no byte of it is read");
}

#[test]
fn a_withdrawn_workload_takes_no_new_order_until_it_is_pinned_again_and_an_order_names_a_wait_after_now() {
    let mut vault = vault();
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &pin(NETWORK_NONE), home());
    let _: WorkloadRef = vault.owner(verbs::WORKLOAD_WITHDRAW, &WorkloadRef { workload }, home());
    assert_eq!(refused(vault.owner_answer(verbs::ORDER_PLACE, &order_of(workload), home())).word, words::WORKLOAD_WITHDRAWN);
    let again: WorkloadRef = vault.owner(verbs::WORKLOAD_PIN, &pin(NETWORK_NONE), home());
    assert_eq!(again.workload, workload, "the same pin stands again under its digest");
    let past = PlaceArgs { wait: Wait::Until(core_pack_api::rows::scope::Moment(1)), ..order_of(workload) };
    assert_eq!(refused(vault.owner_answer(verbs::ORDER_PLACE, &past, home())).word, words::WAIT_OVER);
    let renting_with_no_cutoff = PlaceArgs { rent_from: Some(workload), ..order_of(workload) };
    assert_eq!(refused(vault.owner_answer(verbs::ORDER_PLACE, &renting_with_no_cutoff, home())).word, words::CUTOFF_NEEDED);
    let unknown = Id::of(Purpose::new("gpu.test_world"), &[b"no such workload"]);
    assert_eq!(refused(vault.owner_answer(verbs::ORDER_PLACE, &order_of(unknown), home())).word, words::NO_SUCH_WORKLOAD);
    let placed: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &order_of(workload), home());
    assert!(matches!(placed.state, OrderState::Open { .. }), "pinned again, the workload takes an order");
    assert_eq!(stored::<pack_gpu_jobs::forms::OrderRow>(&mut vault, &kinds::ORDER).len(), 1, "and the four refused orders left no row");
}

#[test]
fn an_order_that_comes_after_another_waits_until_that_one_is_done() {
    let mut vault = vault();
    serving(&mut vault);
    let first = placed(&mut vault);
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &pin(NETWORK_NONE), home());
    let second: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &PlaceArgs { after: Some(first), ..order_of(workload) }, home());
    passes(&mut vault, 3);
    let OrderState::Open { blocked, .. } = seen(&mut vault, second.order).state.state else { panic!("the second order waits") };
    assert_eq!(blocked.iter().map(|reason| reason.word.clone()).collect::<Vec<_>>(), vec![words::AFTER_ORDER]);
    let key = seen(&mut vault, first).placements[0].1.key;
    done(vault.owner_answer(FINISH, &Finish { key, exit: 0, occupied_ms: 1_000, outputs: Vec::new() }, vault_place()), &FINISH);
    passes(&mut vault, 4);
    assert_eq!(seen(&mut vault, first).state.state, OrderState::Done);
    assert_eq!(seen(&mut vault, second.order).state.state, OrderState::Placed { n: 1 }, "the first is done: the second is placed");
}

#[test]
fn a_running_attempt_with_a_cutoff_is_signalled_at_50_80_and_95_percent_warned_and_stopped_at_its_maximum() {
    let mut vault = vault();
    serving(&mut vault);
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &pin(NETWORK_NONE), home());
    let outcome: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &PlaceArgs { cutoff_ms: Some(300_000), ..order_of(workload) }, home());
    passes(&mut vault, 14);
    use pack_gpu_jobs::forms::Signal::{Checkpoint, Warning};
    let [run] = runs(&mut vault).try_into().expect("one workload was launched");
    assert_eq!(run.signals, vec![Checkpoint(50), Checkpoint(80), Checkpoint(95), Warning], "each signal once, in order");
    let read = seen(&mut vault, outcome.order);
    assert_eq!(read.attempts.iter().map(|(_, attempt)| attempt.end.as_ref().map(|end| end.cause.clone())).collect::<Vec<_>>(), vec![Some(words::TIME_LIMIT)], "and the attempt ended at its maximum");
}

#[test]
fn a_drained_machine_starts_nothing_a_stale_offer_costs_an_attempt_of_zero_seconds_and_the_owners_clear_lets_the_order_run() {
    let mut vault = vault();
    serving(&mut vault);
    passes(&mut vault, 1);
    let this = pack_gpu_jobs::forms::MachineRef { machine: machine() };
    let not_drained = refused(vault.owner_answer(verbs::MACHINE_CLEAR_DRAIN, &this, vault_place()));
    assert_eq!(not_drained.word, words::DRAIN_NOT_CLEARABLE, "a machine that is not drained has no drain to clear");
    done(vault.owner_answer(scope_filler::DRAIN, &(), vault_place()), &scope_filler::DRAIN);
    let order = placed(&mut vault);
    passes(&mut vault, 3);
    let OrderState::Open { blocked, .. } = seen(&mut vault, order).state.state else { panic!("the order waits for the drained machine") };
    assert!(blocked.iter().any(|reason| reason.word == words::MACHINE_DRAINING), "the reason is the drain: {blocked:?}");
    assert!(runs(&mut vault).is_empty(), "and nothing is launched on a drained machine");
    let cleared: pack_gpu_jobs::forms::MachineRef = vault.owner(verbs::MACHINE_CLEAR_DRAIN, &this, vault_place());
    assert_eq!(cleared, this);
    passes(&mut vault, 3);
    // The drain began before the clear: the order runs. An attempt that the placing side placed on an offer made
    // before the drain cost zero seconds on the serving machine and started nothing.
    let read = seen(&mut vault, order);
    let (last, earlier) = read.attempts.split_last().expect("the order has an attempt");
    assert_eq!(last.1.phase, AttemptPhase::Running, "after the clear the order runs: {:?}", read.attempts);
    assert!(earlier.iter().all(|(_, attempt)| attempt.end.as_ref().is_some_and(|end| end.cause == words::MACHINE_DRAINING && end.occupied_ms == 0)), "an attempt placed on a stale offer ended at zero seconds for the drain: {earlier:?}");
    assert_eq!(runs(&mut vault).iter().map(|run| run.asked).collect::<Vec<_>>(), vec![1], "one workload was launched at the scope, once, and only after the clear");
}

#[test]
fn an_output_whose_fetch_does_not_answer_is_asked_again_at_the_next_pass_and_comes_home_and_the_scope_keeps_the_payload_until_then() {
    let mut vault = vault();
    let order = running(&mut vault);
    let key = seen(&mut vault, order).placements[0].1.key;
    let bytes = b"the only copy of what the attempt returned".to_vec();
    done(vault.owner_answer(scope_filler::OUTPUTS_DOWN, &(), vault_place()), &scope_filler::OUTPUTS_DOWN);
    done(vault.owner_answer(FINISH, &Finish { key, exit: 0, occupied_ms: 1_000, outputs: vec![("model.bin".into(), bytes.clone())] }, vault_place()), &FINISH);
    passes(&mut vault, 3);
    // The fetch was refused at every pass: nothing is written of the output, the attempt has no end, the order is
    // not done, and the scope was not told that it may forget the payload.
    let listed: OutputsSeen = vault.owner(verbs::OUTPUT_READ, &OutputAsk { order, n: 1, name: None, from: 0, len: 0 }, home());
    assert_eq!(listed.outputs, Vec::new(), "an output whose fetch did not answer has no row, and is not refused");
    let read = seen(&mut vault, order);
    assert!(read.attempts[0].1.end.is_none() && read.state.state == (OrderState::Placed { n: 1 }), "the attempt has no end while its output is owed: {read:?}");
    assert!(matches!(runs(&mut vault).as_slice(), [Run { forgotten: false, .. }]), "the scope keeps the payload");
    // The machine serves outputs again: the next pass asks again, and the bytes come home.
    done(vault.owner_answer(scope_filler::OUTPUTS_DOWN, &(), vault_place()), &scope_filler::OUTPUTS_DOWN);
    passes(&mut vault, 3);
    let home_bytes: OutputsSeen = vault.owner(verbs::OUTPUT_READ, &OutputAsk { order, n: 1, name: Some("model.bin".into()), from: 0, len: bytes.len() as u64 }, home());
    assert_eq!(home_bytes.bytes, bytes, "the output came home, byte for byte, after a fetch that failed");
    assert_eq!(seen(&mut vault, order).state.state, OrderState::Done);
    assert!(matches!(runs(&mut vault).as_slice(), [Run { forgotten: true, asked: 1, .. }]), "only then was the scope told it may clean the payload");
}

#[test]
fn an_unconfirmed_attempt_is_looked_up_again_at_each_pass_and_ends_once_the_scope_can_tell_and_its_write_off_is_then_refused() {
    let mut vault = vault();
    let order = running(&mut vault);
    let key = seen(&mut vault, order).placements[0].1.key;
    let _: ScopeState = vault.owner(LOSE, &ScopeKey { key }, vault_place());
    passes(&mut vault, 2);
    assert_eq!(seen(&mut vault, order).attempts[0].1.phase, AttemptPhase::Unconfirmed, "the scope cannot tell: unconfirmed");
    // The scope can tell again: the workload had ended, with an output.
    let bytes = b"what the lost workload had returned".to_vec();
    done(vault.owner_answer(FINISH, &Finish { key, exit: 0, occupied_ms: 2_000, outputs: vec![("model.bin".into(), bytes.clone())] }, vault_place()), &FINISH);
    // A write-off is refused while the scope can tell, even after the wait, and its reason is what happens next.
    vault.tick_after(3_600_000);
    let attempt = pack_gpu_jobs::forms::AttemptRef { order, n: 1 };
    passes(&mut vault, 3);
    let read = seen(&mut vault, order);
    assert_eq!(read.attempts.iter().map(|(_, attempt)| (attempt.phase, attempt.end.as_ref().map(|end| end.cause.clone()))).collect::<Vec<_>>(), vec![(AttemptPhase::Ended, Some(words::EXITED))], "the next passes took the end the scope tells");
    assert_eq!((read.state.state, read.placements.len()), (OrderState::Done, 1), "the order is done on its one attempt, and no second one was placed");
    let home_bytes: OutputsSeen = vault.owner(verbs::OUTPUT_READ, &OutputAsk { order, n: 1, name: Some("model.bin".into()), from: 0, len: bytes.len() as u64 }, home());
    assert_eq!(home_bytes.bytes, bytes, "and its output came home");
    assert_eq!(refused(vault.owner_answer(verbs::ATTEMPT_WRITE_OFF, &attempt, home())).word, words::ATTEMPT_OPEN, "an attempt that ended is not written off");
}

#[test]
fn nothing_is_placed_on_a_machine_whose_offer_is_older_than_the_setting_allows_and_a_placement_no_machine_took_ends_never_started_only_on_that_machines_own_word() {
    let mut vault = vault();
    serving(&mut vault);
    passes(&mut vault, 1);
    // The machine goes away: with no scope named its loop writes no offer. Its last offer is 31 seconds old at the
    // next pass, inside the Setting's 60: the order is placed there, and no machine takes the placement.
    set(&mut vault, keys::SCOPE_FILLED_BY, Value::Text(String::new()));
    let order = placed(&mut vault);
    passes(&mut vault, 1);
    let read = seen(&mut vault, order);
    assert_eq!((read.state.state.clone(), read.attempts.len()), (OrderState::Placed { n: 1 }, 0), "placed on the last offer, taken by no machine: {read:?}");
    // The start window passes. The placing side has no word of the machine: the attempt is unconfirmed, with no
    // end, and the order waits for it. It is not placed again.
    passes(&mut vault, 4);
    let read = seen(&mut vault, order);
    assert_eq!(read.attempts.iter().map(|(_, attempt)| (attempt.phase, attempt.end.clone())).collect::<Vec<_>>(), vec![(AttemptPhase::Unconfirmed, None)], "without the machine's word the attempt has no end: {read:?}");
    let OrderState::Open { blocked, .. } = &read.state.state else { panic!("the order waits for its attempt: {:?}", read.state) };
    assert!(blocked.iter().any(|reason| reason.word == words::ATTEMPT_UNCONFIRMED), "the order waits for the unconfirmed attempt: {blocked:?}");
    assert_eq!(read.placements.len(), 1, "and it is not placed again");
    // Another order, placed now: nothing is placed on a machine whose offer is old. The reason names the Setting.
    let second = placed(&mut vault);
    passes(&mut vault, 1);
    let OrderState::Open { blocked, .. } = seen(&mut vault, second).state.state else { panic!("the second order waits for a machine") };
    assert!(blocked.iter().any(|reason| reason.word == words::MACHINE_NOT_READY && reason.key.as_ref().map(Name::as_str) == Some("gpu.offer.stale_after_ms")), "a machine whose offer is old is not ready: {blocked:?}");
    assert!(runs(&mut vault).is_empty(), "and nothing was launched");
    let _: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &CancelArgs { order: second, why: words::STOPPED, key: None }, home());
    // The machine comes back. Its own pass says that its scope does not hold the key: only now does attempt one end
    // as never started, at zero seconds, and the after rule places attempt two, which runs.
    set(&mut vault, keys::SCOPE_FILLED_BY, Value::Text(FILLER.into()));
    passes(&mut vault, 5);
    let read = seen(&mut vault, order);
    assert_eq!(read.attempts[0].1.end.as_ref().map(|end| (end.cause.clone(), end.occupied_ms)), Some((words::START_WINDOW_PASSED, 0)), "the machine's own word ended attempt one: {read:?}");
    assert_eq!(read.attempts.last().map(|(n, attempt)| (*n, attempt.phase)), Some((2, AttemptPhase::Running)), "back, the machine takes attempt two: {read:?}");
    assert_eq!(runs(&mut vault).iter().map(|run| run.asked).collect::<Vec<_>>(), vec![1], "one launch at the scope");
}

#[test]
fn a_stop_the_scope_refuses_leaves_that_attempt_as_it_is_and_the_pass_goes_on_to_the_machines_offer() {
    let mut vault = vault();
    let order = running(&mut vault);
    done(vault.owner_answer(scope_filler::STOPS_REFUSED, &(), vault_place()), &scope_filler::STOPS_REFUSED);
    let _: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &CancelArgs { order, why: words::STOPPED, key: None }, home());
    let before: Vec<pack_gpu_jobs::forms::MachineSeen> = vault.owner(verbs::MACHINE_LIST, &(), home());
    passes(&mut vault, 2);
    let after: Vec<pack_gpu_jobs::forms::MachineSeen> = vault.owner(verbs::MACHINE_LIST, &(), home());
    assert!(after[0].offer.seen_at > before[0].offer.seen_at, "the pass still wrote the machine's offer");
    assert_eq!(seen(&mut vault, order).attempts[0].1.phase, AttemptPhase::Running, "the attempt whose stop was refused stays as it is");
    // The scope takes the stop again: the attempt is stopped, and the order closes as cancelled.
    done(vault.owner_answer(scope_filler::STOPS_REFUSED, &(), vault_place()), &scope_filler::STOPS_REFUSED);
    passes(&mut vault, 3);
    assert_eq!(seen(&mut vault, order).state.state, OrderState::Cancelled);
}

#[test]
fn a_workload_its_machine_launched_while_cut_off_for_longer_than_the_start_window_runs_on_as_one_launch_and_its_order_is_not_placed_again() {
    let mut vault = vault();
    serving(&mut vault);
    passes(&mut vault, 1);
    // The machine is cut off from the vault (its loop writes nothing more) after it was offered. An order of a
    // workload that is NOT safe to run twice is placed on its last offer. On the machine the workload did start:
    // its scope is told so here, by its own entry; no attempt row reaches the vault.
    set(&mut vault, keys::SCOPE_FILLED_BY, Value::Text(String::new()));
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &WorkloadPin { retry_safe: false, ..pin(NETWORK_NONE) }, home());
    let OrderOutcome { order, .. } = vault.owner(verbs::ORDER_PLACE, &order_of(workload), home());
    passes(&mut vault, 1);
    let key = seen(&mut vault, order).placements[0].1.key;
    let started: ScopeState = vault.owner(scope_filler::STARTS, &ScopeKey { key }, vault_place());
    assert!(matches!(started, ScopeState::Running { .. }), "the workload runs on the machine that is cut off");
    // The start window passes with no attempt row in the vault. The placing side has no word of the machine: the
    // attempt is unconfirmed, never "never started", and nothing is placed a second time.
    passes(&mut vault, 4);
    let read = seen(&mut vault, order);
    assert_eq!(read.attempts.iter().map(|(_, attempt)| (attempt.phase, attempt.end.clone())).collect::<Vec<_>>(), vec![(AttemptPhase::Unconfirmed, None)], "no end without the machine's word: {read:?}");
    assert_eq!(read.placements.len(), 1, "the order is not placed again while its attempt is unconfirmed");
    // The machine is back: its scope holds the key, so the attempt runs. ONE launch of the key, not stopped mid-run.
    set(&mut vault, keys::SCOPE_FILLED_BY, Value::Text(FILLER.into()));
    passes(&mut vault, 3);
    let read = seen(&mut vault, order);
    assert_eq!((read.state.state.clone(), read.placements.len(), read.attempts[0].1.phase), (OrderState::Placed { n: 1 }, 1, AttemptPhase::Running), "the attempt its machine started runs on: {read:?}");
    assert!(matches!(runs(&mut vault).as_slice(), [Run { state: ScopeState::Running { .. }, asked: 1, .. }]), "one launch of the key, and it still runs: {:?}", runs(&mut vault));
    // It ends by itself: the order is done on its one attempt.
    done(vault.owner_answer(FINISH, &Finish { key, exit: 0, occupied_ms: 1_000, outputs: Vec::new() }, vault_place()), &FINISH);
    passes(&mut vault, 3);
    let read = seen(&mut vault, order);
    assert_eq!((read.state.state.clone(), read.placements.len()), (OrderState::Done, 1), "done on the one attempt: {read:?}");
    assert_eq!(runs(&mut vault).iter().map(|run| run.asked).collect::<Vec<_>>(), vec![1], "and the key was launched once");
}

#[test]
fn a_cancel_of_an_order_whose_placement_no_machine_took_closes_it_once_the_start_window_has_passed() {
    let mut vault = vault();
    serving(&mut vault);
    passes(&mut vault, 1);
    // The machine goes away after its offer; the order is placed on that offer, and no machine takes the placement.
    set(&mut vault, keys::SCOPE_FILLED_BY, Value::Text(String::new()));
    let order = placed(&mut vault);
    passes(&mut vault, 1);
    let cancelled: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &CancelArgs { order, why: words::STOPPED, key: None }, home());
    assert_eq!(cancelled.state, OrderState::Placed { n: 1 }, "recorded while the placement is open");
    passes(&mut vault, 4);
    let read = seen(&mut vault, order);
    assert_eq!((read.state.state.clone(), read.placements.len()), (OrderState::Cancelled, 1), "the order closed as cancelled, and was not placed again: {read:?}");
    assert!(!rows_of_the_order(&mut vault, order).contains(&kinds::OPEN.to_string()), "and it is open no more");
    assert!(runs(&mut vault).is_empty(), "nothing was launched");
}

#[test]
fn a_look_up_that_errs_for_longer_than_the_window_leaves_the_attempt_unconfirmed_and_the_owner_can_then_write_it_off() {
    let mut vault = vault();
    let order = running(&mut vault);
    done(vault.owner_answer(scope_filler::LOOK_UPS_REFUSED, &(), vault_place()), &scope_filler::LOOK_UPS_REFUSED);
    passes(&mut vault, 1);
    let read = seen(&mut vault, order);
    assert_eq!((read.attempts[0].1.phase, read.attempts[0].1.lookup_erred_since.is_some()), (AttemptPhase::Running, true), "inside the window a look-up that errs proves nothing: {read:?}");
    // The look-up errs at every pass, for longer than the window: the attempt is unconfirmed, with the moment.
    passes(&mut vault, 4);
    let read = seen(&mut vault, order);
    assert_eq!((read.attempts[0].1.phase, read.attempts[0].1.unconfirmed_since.is_some(), read.placements.len()), (AttemptPhase::Unconfirmed, true, 1), "unconfirmed after the window, and not placed again: {read:?}");
    // So it can be written off: refused before the wait, done after it.
    let attempt = pack_gpu_jobs::forms::AttemptRef { order, n: 1 };
    assert_eq!(refused(vault.owner_answer(verbs::ATTEMPT_WRITE_OFF, &attempt, home())).word, words::WRITE_OFF_TOO_EARLY);
    vault.tick_after(3_600_000);
    let written = vault.owner_answer(verbs::ATTEMPT_WRITE_OFF, &attempt, home());
    vault.done_or_confirmed(written, &verbs::ATTEMPT_WRITE_OFF);
    assert_eq!(seen(&mut vault, order).state.state, OrderState::GivenUp { why: words::WRITTEN_OFF });
}

#[test]
fn an_open_attempt_on_a_machine_whose_offer_is_old_is_written_unconfirmed_by_the_placing_side_and_runs_on_when_its_machine_is_back() {
    let mut vault = vault();
    let order = running(&mut vault);
    // The machine goes away: its loop writes no offer and looks nothing up. Only the placing side can say so.
    set(&mut vault, keys::SCOPE_FILLED_BY, Value::Text(String::new()));
    passes(&mut vault, 4);
    let read = seen(&mut vault, order);
    assert_eq!((read.attempts[0].1.phase, read.attempts[0].1.unconfirmed_since.is_some(), read.attempts[0].1.end.clone(), read.placements.len()), (AttemptPhase::Unconfirmed, true, None, 1), "unconfirmed, with no end, and not placed again: {read:?}");
    // The machine is back: its scope tells that the key runs, and the attempt runs on as the one launch.
    set(&mut vault, keys::SCOPE_FILLED_BY, Value::Text(FILLER.into()));
    passes(&mut vault, 3);
    let read = seen(&mut vault, order);
    assert_eq!((read.state.state.clone(), read.attempts[0].1.phase, read.placements.len()), (OrderState::Placed { n: 1 }, AttemptPhase::Running, 1), "{read:?}");
    assert_eq!(runs(&mut vault).iter().map(|run| run.asked).collect::<Vec<_>>(), vec![1], "one launch of the key");
}

#[test]
fn a_window_of_zero_is_read_as_two_cadences_so_an_order_is_still_placed_and_launched_and_a_members_change_of_the_key_is_refused() {
    let mut vault = vault();
    serving(&mut vault);
    set(&mut vault, keys::OFFER_STALE_AFTER_MS, Value::Int(0));
    let order = placed(&mut vault);
    passes(&mut vault, 3);
    let read = seen(&mut vault, order);
    assert_eq!(read.attempts.iter().map(|(n, attempt)| (*n, attempt.phase)).collect::<Vec<_>>(), vec![(1, AttemptPhase::Running)], "at 0 every offer would be old and nothing placed: {read:?}");
    assert_eq!(runs(&mut vault).iter().map(|run| run.asked).collect::<Vec<_>>(), vec![1]);
    // The key decides what is placed and what a machine still starts: it is risky, and a member's change is refused.
    // Bea may set the vault's Settings (her change of a normal key is admitted), so the refusal is for the mark.
    let bea = vault.let_in("Bea", Some(home()));
    vault.give(Holder::person(bea.person), None, &[SET], Reach::Vault);
    vault.always_ask_for_reversible_work_of(bea.person);
    let normal = vault.set(Some(bea.key), keys::RANK_OPTIONS_MAX, Value::Int(4));
    assert!(matches!(normal, CallAnswer::Held { .. }), "her change of a normal key is admitted and waits for the Owner's yes: {normal:?}");
    let refusal = refused(vault.set(Some(bea.key), keys::OFFER_STALE_AFTER_MS, Value::Int(1)));
    assert_eq!(refusal.word.as_str(), "setting.risky_needs_owner", "{refusal:?}");
}

/// An attempt that ended at its scope with one output the machine does not serve: after two passes it is owed.
fn an_attempt_whose_output_is_owed(vault: &mut Vault, order: Id) -> Id {
    let key = seen(vault, order).placements.last().expect("placed").1.key;
    done(vault.owner_answer(scope_filler::OUTPUTS_DOWN, &(), vault_place()), &scope_filler::OUTPUTS_DOWN);
    done(vault.owner_answer(FINISH, &Finish { key, exit: 0, occupied_ms: 1_000, outputs: vec![("model.bin".into(), b"bytes that stay on the machine".to_vec())] }, vault_place()), &FINISH);
    passes(vault, 2);
    let read = seen(vault, order);
    let attempt = &read.attempts.last().expect("an attempt").1;
    assert!(attempt.end.is_none() && attempt.output_owed_since.is_some() && matches!(read.state.state, OrderState::Placed { .. }), "the output is owed, with the moment since which: {read:?}");
    key
}

#[test]
fn a_cancel_of_an_order_whose_output_is_owed_ends_the_attempt_and_closes_the_order_and_the_scope_may_then_forget() {
    let mut vault = vault();
    let order = running(&mut vault);
    an_attempt_whose_output_is_owed(&mut vault, order);
    let _: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &CancelArgs { order, why: words::STOPPED, key: None }, home());
    passes(&mut vault, 3);
    let read = seen(&mut vault, order);
    assert_eq!((read.state.state.clone(), read.attempts[0].1.phase, read.attempts[0].1.end.as_ref().map(|end| (end.cause.clone(), end.occupied_ms))), (OrderState::Cancelled, AttemptPhase::Ended, Some((words::EXITED, 1_000))), "the end the scope told is written though an output is owed: {read:?}");
    assert!(matches!(runs(&mut vault).as_slice(), [Run { forgotten: true, .. }]), "and the machine keeps the payload no longer");
}

#[test]
fn an_output_whose_payload_is_gone_for_good_ends_the_wait_with_its_word_and_an_output_owed_past_the_wait_is_written_off_by_the_owner() {
    let mut vault = vault();
    let order = running(&mut vault);
    let key = an_attempt_whose_output_is_owed(&mut vault, order);
    // The machine serves outputs again, and says of this one that its payload is gone: that is final.
    done(vault.owner_answer(scope_filler::PAYLOAD_GONE, &ScopeKey { key }, vault_place()), &scope_filler::PAYLOAD_GONE);
    done(vault.owner_answer(scope_filler::OUTPUTS_DOWN, &(), vault_place()), &scope_filler::OUTPUTS_DOWN);
    passes(&mut vault, 3);
    let read = seen(&mut vault, order);
    assert_eq!(read.outputs.iter().map(|(_, name, row)| (name.as_str(), row.refused.clone())).collect::<Vec<_>>(), vec![("model.bin", Some(words::OUTPUT_GONE))], "the output's row says why it is not home: {read:?}");
    assert_eq!(read.attempts[0].1.end.as_ref().map(|end| end.cause.clone()), Some(words::EXITED), "and the attempt has its end: {read:?}");
    assert!(!matches!(read.state.state, OrderState::Placed { .. }), "the order is placed no longer: {:?}", read.state);
    // A second order: its output did not answer for longer than the wait. The Owner writes the attempt off.
    let second = placed(&mut vault);
    passes(&mut vault, 3);
    an_attempt_whose_output_is_owed(&mut vault, second);
    let attempt = pack_gpu_jobs::forms::AttemptRef { order: second, n: 1 };
    assert_eq!(refused(vault.owner_answer(verbs::ATTEMPT_WRITE_OFF, &attempt, home())).word, words::WRITE_OFF_TOO_EARLY, "not before the wait");
    vault.tick_after(3_600_000);
    let written = vault.owner_answer(verbs::ATTEMPT_WRITE_OFF, &attempt, home());
    vault.done_or_confirmed(written, &verbs::ATTEMPT_WRITE_OFF);
    let read = seen(&mut vault, second);
    assert_eq!((read.state.state.clone(), read.attempts[0].1.end.as_ref().map(|end| end.cause.clone())), (OrderState::GivenUp { why: words::WRITTEN_OFF }, Some(words::WRITTEN_OFF)), "{read:?}");
}

#[test]
fn the_same_callers_key_under_two_acts_places_one_order_another_member_with_that_key_gets_an_order_of_their_own_and_a_cancel_finds_it() {
    let mut vault = vault();
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &pin(NETWORK_NONE), home());
    // The form's bytes, then the caller's key: two fresh acts of one caller with one key.
    let keyed = (order_of(workload), b"run-0001".to_vec());
    let first: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &keyed, home());
    let second: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &keyed, home());
    assert_eq!((first.order, stored::<pack_gpu_jobs::forms::OrderRow>(&mut vault, &kinds::ORDER).len()), (second.order, 1), "a fresh act with the same key places no second order, and is answered the first");
    // Another member with the same key in the same place gets an order of their own, never the Owner's.
    let bea = vault.let_in("Bea", Some(home()));
    let hers: OrderOutcome = decode(&done(vault.call_as(&bea.key, verbs::ORDER_PLACE, &keyed, home()), &verbs::ORDER_PLACE).0);
    assert_ne!(hers.order, first.order, "the id is made of the caller too");
    // With no key everything is as before: two acts, two orders.
    let (plain, again): (OrderOutcome, OrderOutcome) = (vault.owner(verbs::ORDER_PLACE, &order_of(workload), home()), vault.owner(verbs::ORDER_PLACE, &order_of(workload), home()));
    assert_ne!(plain.order, again.order);
    assert_eq!(stored::<pack_gpu_jobs::forms::OrderRow>(&mut vault, &kinds::ORDER).len(), 4);
    // The cancel after the second place finds the order; the key then answers the standing order as it is now.
    let closed: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &CancelArgs { order: second.order, why: words::STOPPED, key: None }, home());
    assert_eq!(closed.state, OrderState::Cancelled);
    let third: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &keyed, home());
    assert_eq!((third.order, third.state), (first.order, OrderState::Cancelled), "no new order is placed over a standing one");
    // The same key with another workload is refused with a word, and places nothing.
    let WorkloadRef { workload: other } = vault.owner(verbs::WORKLOAD_PIN, &WorkloadPin { spec: b"another workload's text".to_vec(), ..pin(NETWORK_NONE) }, home());
    assert_eq!(refused(vault.owner_answer(verbs::ORDER_PLACE, &(order_of(other), b"run-0001".to_vec()), home())).word, words::KEY_OF_ANOTHER_ORDER);
    assert_eq!(stored::<pack_gpu_jobs::forms::OrderRow>(&mut vault, &kinds::ORDER).len(), 4, "the refused call placed no order");
    let too_long = (order_of(workload), vec![7u8; 257]);
    assert_eq!(refused(vault.owner_answer(verbs::ORDER_PLACE, &too_long, home())).word, words::INPUT_UNREADABLE, "a key above the ceiling is refused");
}

#[test]
fn by_the_callers_key_the_standing_order_is_read_and_another_member_with_the_same_key_reads_nothing() {
    let mut vault = vault();
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &pin(NETWORK_NONE), home());
    let key = b"run-0002".to_vec();
    let before: OrderFound = vault.owner(verbs::ORDER_BY_KEY, &key, home());
    assert_eq!((before, stored::<pack_gpu_jobs::forms::OrderRow>(&mut vault, &kinds::ORDER).len()), (None, 0), "no order stands under the key, and the read placed none");
    let placed: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &(order_of(workload), key.clone()), home());
    let found: OrderFound = vault.owner(verbs::ORDER_BY_KEY, &key, home());
    assert_eq!(found, Some(seen(&mut vault, placed.order)), "the standing order, as the read by its id answers it");
    // Another member with the same key in the same place, and the same caller at another place: nothing.
    let bea = vault.let_in("Bea", Some(home()));
    let hers: OrderFound = vault.done_by(Some(bea.key), verbs::ORDER_BY_KEY, &key, home());
    let elsewhere_found: OrderFound = vault.owner(verbs::ORDER_BY_KEY, &key, elsewhere());
    assert_eq!((hers, elsewhere_found), (None, None), "the id is made of the caller and of the place too");
    assert_eq!(refused(vault.owner_answer(verbs::ORDER_BY_KEY, &vec![7u8; 257], home())).word, words::INPUT_UNREADABLE, "a key above the ceiling is refused");
    assert_eq!(stored::<pack_gpu_jobs::forms::OrderRow>(&mut vault, &kinds::ORDER).len(), 1, "no read placed an order");
}

#[test]
fn the_named_read_answers_one_outputs_stretch_with_its_row_alone_and_refuses_a_stretch_past_its_end() {
    let mut vault = vault();
    serving(&mut vault);
    let two = WorkloadPin { outputs: vec!["model.bin".into(), "train.log".into()], ..pin(NETWORK_NONE) };
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &two, home());
    let OrderOutcome { order, .. } = vault.owner(verbs::ORDER_PLACE, &order_of(workload), home());
    passes(&mut vault, 3);
    let key = seen(&mut vault, order).placements[0].1.key;
    let (model, log) = (b"the bytes of the model that came home".to_vec(), b"the lines of the log".to_vec());
    done(vault.owner_answer(FINISH, &Finish { key, exit: 0, occupied_ms: 1_000, outputs: vec![("model.bin".into(), model.clone()), ("train.log".into(), log.clone())] }, vault_place()), &FINISH);
    passes(&mut vault, 3);
    assert_eq!(seen(&mut vault, order).outputs.len(), 2, "both outputs came home");
    let ask = |from: u64, len: u64| OutputAsk { order, n: 1, name: Some("train.log".into()), from, len };
    let read: OutputsSeen = vault.owner(verbs::OUTPUT_READ, &ask(4, 5), home());
    assert_eq!(read.bytes, log[4..9].to_vec(), "the stretch of the named output");
    assert_eq!(read.outputs.iter().map(|(n, name, row)| (*n, name.as_str(), row.bytes)).collect::<Vec<_>>(), vec![(1, "train.log", log.len() as u64)], "its row alone: the manifest is not answered at each stretch");
    let whole: OutputsSeen = vault.owner(verbs::OUTPUT_READ, &ask(0, log.len() as u64), home());
    assert_eq!(whole.bytes, log);
    let past = vault.owner_answer(verbs::OUTPUT_READ, &ask(4, log.len() as u64), home());
    assert_eq!(refused(past).word.as_str(), "gate.range_past_the_end", "a stretch that ends past the output's end is refused with the core's word");
    assert_eq!(refused(vault.owner_answer(verbs::OUTPUT_READ, &OutputAsk { name: Some("no-such.bin".into()), ..ask(0, 1) }, home())).word, words::NO_SUCH_ATTEMPT, "an output with no row is answered with its word");
    assert_eq!(refused(vault.owner_answer(verbs::OUTPUT_READ, &ask(0, 1), elsewhere())).word, words::NO_SUCH_ORDER, "an output the call is not shown is answered as not there");
}

/// An output above what one staging takes came home with ONE staging of its whole length, and above 256 MiB it was
/// owed for ever. It comes home whole in stretches of 64 MiB, each staged by itself, and a read across two of them
/// answers its bytes.
#[test]
fn an_output_above_256_mib_comes_home_whole_in_stretches_and_a_read_across_two_of_them_answers_its_bytes() {
    const LEN: u64 = 257 * 1024 * 1024;
    const STRETCH: u64 = 64 * 1024 * 1024;
    let mut vault = vault();
    serving(&mut vault);
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &pin(NETWORK_NONE), home());
    let OrderOutcome { order, .. } = vault.owner(verbs::ORDER_PLACE, &order_of(workload), home());
    passes(&mut vault, 3);
    let key = seen(&mut vault, order).placements[0].1.key;
    done(vault.owner_answer(FINISH, &Finish { key, exit: 0, occupied_ms: 1_000, outputs: vec![("model.bin".into(), scope_filler::generated(LEN))] }, vault_place()), &FINISH);
    passes(&mut vault, 3);
    let read = seen(&mut vault, order);
    assert_eq!(read.outputs.iter().map(|(_, name, row)| (name.as_str(), row.bytes, row.refused.clone())).collect::<Vec<_>>(), vec![("model.bin", LEN, None)], "the output is home whole");
    let stored = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::OUTPUT).filter_map(|(_, row)| row.read_in_form::<pack_gpu_jobs::forms::OutputStored>().ok()).map(|row| row.stretches.len()).collect::<Vec<_>>();
    vault.reopen();
    assert_eq!(stored, vec![5], "in five stretches of at most 64 MiB, each staged by itself");
    assert_eq!(read.state.state, OrderState::Done, "and its order is done");
    let ask = |from: u64, len: u64| OutputAsk { order, n: 1, name: Some("model.bin".into()), from, len };
    let across: OutputsSeen = vault.owner(verbs::OUTPUT_READ, &ask(STRETCH - 3, 7), home());
    assert_eq!(across.bytes, scope_filler::pattern(STRETCH - 3, 7), "a stretch across the first two parts");
    let last: OutputsSeen = vault.owner(verbs::OUTPUT_READ, &ask(LEN - 5, 5), home());
    assert_eq!(last.bytes, scope_filler::pattern(LEN - 5, 5), "the output's last bytes");
    assert_eq!(refused(vault.owner_answer(verbs::OUTPUT_READ, &ask(LEN - 5, 6), home())).word.as_str(), "gate.range_past_the_end", "a stretch past the output's end is refused with the core's word");
}

/// Most of a launch is the pin, read from the workload's row, and a launch may be held: the serving loop's call
/// names that row at the version the pass read. A workload the Owner withdrew between the ask and his yes is not
/// started by that yes: it was a yes to the row as it stood, and nothing reaches the scope for a row he was not shown.
#[test]
fn a_held_launch_whose_workloads_row_changed_between_the_ask_and_the_owners_yes_ends_envelope_changed_and_starts_nothing() {
    let (filler, filler_body) = scope_filler::filler_whose_launch_asks();
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(filler.clone(), filler_body));
    vault.install(&declaration());
    vault.install(&filler);
    serving(&mut vault);
    let asks_before = vault.open_asks().len();
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &pin(NETWORK_NONE), home());
    let _: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &order_of(workload), home());
    passes(&mut vault, 2);
    assert!(vault.open_asks().len() > asks_before && runs(&mut vault).is_empty(), "the scope's entry asks: the launch is held and nothing started");
    let _: WorkloadRef = vault.owner(verbs::WORKLOAD_WITHDRAW, &WorkloadRef { workload }, home());
    let (receipts, refused) = vault.confirm_every_open_ask();
    let ended: Vec<String> = receipts.iter().filter_map(|receipt| Some(format!("{} {}", receipt.verb, receipt.word.as_ref()?))).collect();
    assert!(refused.is_empty(), "{refused:?}");
    assert!(ended.contains(&format!("{FILLER}.launch gate.envelope_changed")), "the yes to a row that changed drops the held launch: {ended:?}");
    assert!(runs(&mut vault).is_empty(), "no launch reached the scope");
}

/// A signal, a stop, a fetch of an output and the forget of a settled key each name the attempt's key, read from
/// the attempt's row, and each may be held: the serving loop's call names that row at the version the pass read.
/// Here every signal is held. The attempt ends at its maximum before the Owner answers: his yes sends no signal to
/// a workload whose attempt he was not shown as it then stood.
#[test]
fn a_held_signal_whose_attempts_row_changed_between_the_ask_and_the_owners_yes_ends_envelope_changed_and_is_not_sent() {
    let (filler, filler_body) = scope_filler::filler_whose_signal_asks();
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(filler.clone(), filler_body));
    vault.install(&declaration());
    vault.install(&filler);
    serving(&mut vault);
    let asks_before = vault.open_asks().len();
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &pin(NETWORK_NONE), home());
    let outcome: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &PlaceArgs { cutoff_ms: Some(300_000), ..order_of(workload) }, home());
    passes(&mut vault, 14);
    let held = vault.open_asks().len() - asks_before;
    let [run] = runs(&mut vault).try_into().expect("one workload was launched");
    assert!(held >= 1 && run.signals.is_empty(), "the scope's entry asks: every signal is held ({held}), and none reached the workload");
    let read = seen(&mut vault, outcome.order);
    assert_eq!(read.attempts.iter().map(|(_, attempt)| attempt.end.as_ref().map(|end| end.cause.clone())).collect::<Vec<_>>(), vec![Some(words::TIME_LIMIT)], "the attempt ended at its maximum meanwhile");
    let (receipts, refused) = vault.confirm_every_open_ask();
    assert!(refused.is_empty(), "{refused:?}");
    let ended: Vec<String> = receipts.iter().filter_map(|receipt| Some(format!("{} {}", receipt.verb, receipt.word.as_ref()?))).collect();
    assert_eq!(ended, vec![format!("{FILLER}.signal gate.envelope_changed"); held], "each yes to a row that changed drops its held signal");
    let [run] = runs(&mut vault).try_into().expect("one workload was launched");
    assert!(run.signals.is_empty(), "no signal reached the workload: {:?}", run.signals);
}
