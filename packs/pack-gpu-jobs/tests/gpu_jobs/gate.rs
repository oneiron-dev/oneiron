//! The sentences of the pack's gate, each as one door through the base host in a rooted vault, named as the
//! sentence it proves; and the four every pack owes.

use super::scope_filler::{self, FILLER, RUN, Run, SCOPE_FORM};
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use pack_gpu_jobs::forms::{AttemptPhase, DeviceClaim, Limits, NETWORK_NONE, OrderClass, OrderListed, OrderOutcome, OrderRef, OrderSeen, OrderState, PlaceArgs, Request, Sharing, Wait, Wishes, WorkloadPin, WorkloadRef};
use pack_gpu_jobs::{body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, Vault, refused};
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
