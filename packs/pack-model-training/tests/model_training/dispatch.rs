//! Nothing is sent twice (the lead's group A, line 1; old `training_pack/connector.rs` lines 231 to 269 and 303): the
//! chosen filler, the spec and the run's key are committed as the state `Dispatching` before the service is asked,
//! and every later act settles THAT binding before anything new may be chosen.

use crate::connector::{self, Faults};
use crate::harness::{home, notes, prepare};
use crate::take::{base, open_with_service};
use core_pack_api::base::register::Name;
use pack_model_training::forms::{RunRef, RunSeen, RunState, RunsOn, StartOutsideArgs};
use pack_model_training::{verbs, words};
use std::sync::atomic::Ordering;

/// A service's `Failed` is its outcome, no proof that nothing was dispatched: the run keeps its pin (filler, spec,
/// key) and ends given up with the service's word; no second start sends it again.
#[test]
fn a_service_that_failed_the_train_call_keeps_the_runs_pin_and_no_second_start_sends_it_again() {
    let (mut vault, trains) = open_with_service(Faults { failed_on_train: true, ..Faults::default() });
    let rows = notes(&mut vault, 12, "rows to train on");
    let cut = prepare(&mut vault, rows);
    let args = StartOutsideArgs { run: cut.run, base: crate::base::kept_base(&mut vault), recipe: "lora-small".into(), filler: connector::PACK, probes: crate::take::probes(), writes: crate::take::service_writes() };
    let answer = vault_answer(&mut vault, &args);
    vault.done_or_confirmed(answer, &verbs::START_OUTSIDE);
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: cut.run }, home());
    assert_eq!(seen.row.state, RunState::GivenUp { why: Name::new("trainshop.out_of_memory") });
    assert_eq!(seen.row.runs_on, RunsOn::Outside { filler: connector::PACK }, "the filler stays pinned");
    assert!(seen.row.spec.is_some(), "the spec stays pinned");
    let elsewhere = StartOutsideArgs { filler: Name::new("another_service"), ..args };
    assert_eq!(proofs_host::refused(vault.owner_answer(verbs::START_OUTSIDE, &elsewhere, home())).word, words::WRONG_STATE);
    assert_eq!(trains.load(Ordering::SeqCst), 1, "the service was asked to train once");
}

/// A stop between the service taking the run and the start's own commit leaves the binding committed as
/// `Dispatching`; a later start asks THAT filler about THAT key first, finds the run, and sends nothing again.
#[test]
fn a_start_stopped_after_the_service_took_the_run_leaves_it_dispatching_and_a_later_start_settles_it_without_a_second_send() {
    let (mut vault, trains) = open_with_service(Faults { refused_after_train: true, ..Faults::default() });
    let rows = notes(&mut vault, 12, "rows to train on");
    let cut = prepare(&mut vault, rows);
    let args = StartOutsideArgs { run: cut.run, base: crate::base::kept_base(&mut vault), recipe: "lora-small".into(), filler: connector::PACK, probes: crate::take::probes(), writes: crate::take::service_writes() };
    match vault_answer(&mut vault, &args) {
        core_gate::types::CallAnswer::Held { held, receipt } => {
            vault.answer_the_ask_of(held);
            let receipts = vault.ticks(8);
            assert!(!receipts.iter().any(|r| r.call == receipt.call && r.end == core_gate::types::ReceiptEnd::Applied), "the start was stopped: {receipts:?}");
        }
        core_gate::types::CallAnswer::Done { .. } => panic!("the start was stopped, not done"),
        _ => {}
    }
    assert_eq!(trains.load(Ordering::SeqCst), 1, "the service took the run");
    vault.reopen();
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: cut.run }, home());
    assert_eq!((seen.row.state, seen.row.runs_on.clone()), (RunState::Dispatching { key: cut.run, workload: None }, RunsOn::Outside { filler: connector::PACK }), "the binding was committed before the service was asked");
    let elsewhere = StartOutsideArgs { filler: Name::new("another_service"), recipe: "another recipe".into(), ..args };
    let answer = vault_answer(&mut vault, &elsewhere);
    vault.done_or_confirmed(answer, &verbs::START_OUTSIDE);
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: cut.run }, home());
    assert_eq!((seen.row.state, seen.row.runs_on), (RunState::SentOut { key: cut.run }, RunsOn::Outside { filler: connector::PACK }), "settled from the pinned filler's answer");
    assert_eq!(seen.row.recipe, "lora-small", "nothing new was chosen");
    assert_eq!(trains.load(Ordering::SeqCst), 1, "no second train call");
}

fn vault_answer(vault: &mut proofs_host::Vault, args: &StartOutsideArgs) -> core_gate::types::CallAnswer {
    vault.owner_answer(verbs::START_OUTSIDE, args, home())
}

/// The run's row lives in a table no erase reaches, so it holds no free text of a caller (the lead's group B,
/// line 9): a seat, a recipe, a base or a file that is not a pin of a fixed shape is refused, and nothing is written.
#[test]
fn a_seat_a_recipe_or_a_base_of_free_text_is_refused_and_no_run_row_holds_it() {
    let (mut vault, trains) = open_with_service(Faults::default());
    let rows = notes(&mut vault, 12, "rows to train on");
    let free = pack_model_training::forms::PrepareArgs { seat: pack_model_training::forms::Seat::Role { role: "ring Mum at 555-0100 about the will".into() }, rows: rows.clone(), held_out_permille: 300 };
    assert_eq!(proofs_host::refused(vault.owner_answer(verbs::PREPARE, &free, home())).word, words::INPUT_UNREADABLE);
    let cut = prepare(&mut vault, rows);
    let recipe = StartOutsideArgs { run: cut.run, base: base(), recipe: "train it on my diary, the part about the clinic".into(), filler: connector::PACK, probes: crate::take::probes(), writes: crate::take::service_writes() };
    assert_eq!(proofs_host::refused(vault.owner_answer(verbs::START_OUTSIDE, &recipe, home())).word, words::INPUT_UNREADABLE);
    let mut odd = base();
    odd.files[0].name = "notes on my divorce.safetensors".into();
    let file = StartOutsideArgs { run: cut.run, base: odd, recipe: "lora-small".into(), filler: connector::PACK, probes: crate::take::probes(), writes: crate::take::service_writes() };
    assert_eq!(proofs_host::refused(vault.owner_answer(verbs::START_OUTSIDE, &file, home())).word, words::INPUT_UNREADABLE);
    assert!(vault.tables_holding(b"555-0100").is_empty() && vault.tables_holding(b"clinic").is_empty() && vault.tables_holding(b"divorce").is_empty(), "no row holds the free text");
    assert_eq!(trains.load(Ordering::SeqCst), 0);
}
