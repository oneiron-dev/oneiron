//! A launch that is HELD for an ask (the scope's entry that launches asks) and that the core then drops, or the
//! Owner refuses: neither is the scope's word, and neither says that the machine has no scope.

use super::gate::{home, order_of, passes, pin, runs, serving};
use super::scope_filler::{self};
use core_checkin::{ProofKind, Reply};
use core_gate::core_body::part_b::checkin::{self, AnswerArgs};
use core_pack_api::base::fingerprint::Id;
use pack_gpu_jobs::forms::{NETWORK_NONE, OrderOutcome, OrderRef, OrderSeen, OrderState, WorkloadRef};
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
