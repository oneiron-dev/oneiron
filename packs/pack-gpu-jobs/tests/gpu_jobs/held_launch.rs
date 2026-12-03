//! A launch that is HELD for an ask (the scope's entry that launches asks) and that the core then drops, or the
//! Owner refuses: neither is the scope's word, and neither says that the machine has no scope.

use super::gate::{home, order_of, passes, pin, runs, serving};
use super::scope_filler::{self, FILLER};
use core_checkin::{ProofKind, Reply};
use core_gate::core_body::part_b::checkin::{self, AnswerArgs};
use core_pack_api::base::fingerprint::Id;
use pack_gpu_jobs::forms::{CancelArgs, NETWORK_NONE, OrderOutcome, OrderRef, OrderSeen, OrderState, WorkloadRef};
use pack_gpu_jobs::{body, declaration, verbs, words};
use proofs_host::{Build, Vault, done};

/// A serving machine whose scope asks for every launch, and an order whose launch is held: the vault, the workload,
/// the order, and the asks that were open before.
fn an_order_whose_launch_is_held() -> (Vault, Id, Id, usize) {
    let (filler, filler_body) = scope_filler::filler_whose_launch_asks();
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(filler.clone(), filler_body));
    vault.install(&declaration());
    vault.install(&filler);
    serving(&mut vault);
    let asks_before = vault.open_asks().len();
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &pin(NETWORK_NONE), home());
    let placed: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &order_of(workload), home());
    passes(&mut vault, 2);
    assert!(vault.open_asks().len() > asks_before && runs(&mut vault).is_empty(), "the scope's entry asks: the launch is held and nothing started");
    (vault, workload, placed.order, asks_before)
}

fn seen(vault: &mut Vault, order: Id) -> OrderSeen {
    vault.owner(verbs::ORDER_READ, &OrderRef { order }, home())
}

/// A withdraw's own rule is "an order already placed goes on". The held launch of such an order is dropped by the
/// core at the Owner's yes (the workload's row changed). The dropped launch was written as an attempt that ended
/// `gpu.no_scope`, a word that is given up: the withdraw closed a placed order, for a cause that falsely said the
/// machine has no scope. Nothing is written for a dropped launch, and the next pass asks again.
#[test]
fn a_held_launch_the_core_dropped_for_a_changed_row_ends_no_attempt_and_the_order_stays_placed_and_the_next_pass_asks_again() {
    let (mut vault, workload, order, asks_before) = an_order_whose_launch_is_held();
    let _: WorkloadRef = vault.owner(verbs::WORKLOAD_WITHDRAW, &WorkloadRef { workload }, home());
    let (receipts, refused) = vault.confirm_every_open_ask();
    let ended: Vec<String> = receipts.iter().filter_map(|receipt| Some(format!("{} {}", receipt.verb, receipt.word.as_ref()?))).collect();
    assert!(refused.is_empty(), "{refused:?}");
    assert!(ended.contains(&format!("{FILLER}.launch gate.envelope_changed")), "the yes to a row that changed drops the held launch: {ended:?}");
    let after = seen(&mut vault, order);
    assert_eq!((after.state.state, after.attempts.len()), (OrderState::Placed { n: 1 }, 0), "no attempt was written for the dropped launch, and the order is still placed");
    assert_eq!(vault.open_asks().len() - asks_before, 0, "the dropped launch left no ask");
    passes(&mut vault, 2);
    let after = seen(&mut vault, order);
    assert!(vault.open_asks().len() > asks_before && runs(&mut vault).is_empty(), "the next pass asks again for the launch");
    let ended_no_scope = after.attempts.iter().any(|(_, attempt)| attempt.end.as_ref().is_some_and(|end| end.cause == words::NO_SCOPE));
    assert_eq!((after.state.state, ended_no_scope), (OrderState::Placed { n: 1 }, false), "and the order is placed as before: no attempt of it ended for a missing scope");
}

/// The Owner's no to a held launch is his word, not the scope's: the attempt ends stopped at zero seconds, and the
/// order is given up for that cause. It was written `gpu.no_scope`.
#[test]
fn a_held_launch_the_owner_said_no_to_ends_its_attempt_stopped_by_his_word_and_not_for_a_missing_scope() {
    let (mut vault, _, order, asks_before) = an_order_whose_launch_is_held();
    for ask in vault.open_asks().into_iter().skip(asks_before) {
        let no = AnswerArgs { ask: ask.ask, reply: Reply::Deny, proof: ProofKind::ConfirmByHand, effect: ask.effect };
        done(vault.owner_answer(checkin::ANSWER, &no, core_vault::log::log_place()), &checkin::ANSWER);
    }
    vault.ticks_and_refusals(8);
    passes(&mut vault, 2);
    let after = seen(&mut vault, order);
    assert_eq!(after.attempts.iter().map(|(_, attempt)| attempt.end.as_ref().map(|end| end.cause.clone())).collect::<Vec<_>>(), vec![Some(words::STOPPED)], "the attempt ended by the Owner's word");
    assert_eq!(after.state.state, OrderState::GivenUp { why: words::STOPPED }, "the order is given up for his word, not for a scope the machine lacks");
    assert!(runs(&mut vault).is_empty() && vault.open_asks().len() == asks_before, "nothing started, and no ask is left");
}

/// The twin of a rent's held create, looked for in the serving loop: a held launch that LEFT on the Owner's yes
/// after its order was cancelled (a cancel changes nothing of the workload's row, which the launch is bound to).
/// The pass that runs again ends the attempt as stopped before it takes the launch's answer, so the workload starts
/// under an attempt that has ended. It is not left running: the serving pass stops every running key whose attempt
/// is settled and has the scope forget it, and the order ends cancelled. This door pins that rule; it was green
/// before the run that wrote it.
#[test]
fn a_held_launch_that_left_on_the_owners_yes_after_a_cancel_is_stopped_at_the_scope_and_forgotten_and_the_order_ends_cancelled() {
    let (mut vault, _, order, _) = an_order_whose_launch_is_held();
    let _: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &CancelArgs { order, why: words::STOPPED, key: None }, home());
    let (_, refused) = vault.confirm_every_open_ask();
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!(runs(&mut vault).len(), 1, "the launch left on his yes: the scope started the workload");
    passes(&mut vault, 3);
    let after = seen(&mut vault, order);
    let at_the_scope = runs(&mut vault);
    assert_eq!(at_the_scope.iter().map(|run| (run.asked, run.forgotten, format!("{:?}", run.state).contains(words::STOPPED.as_str()))).collect::<Vec<_>>(), vec![(1, true, true)], "one launch, stopped at the scope and forgotten there: {at_the_scope:?}");
    assert_eq!(after.state.state, OrderState::Cancelled, "the order ends cancelled");
    assert_eq!(after.attempts.iter().map(|(_, attempt)| attempt.end.as_ref().map(|end| end.cause.clone())).collect::<Vec<_>>(), vec![Some(words::STOPPED)], "its one attempt ended stopped");
}
