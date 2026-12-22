//! What the pack keeps through a close, and what it shows to whom.

use crate::laboratory::*;
use core_checkin::{ProofKind, Reply};
use core_gate::core_body::part_b::checkin::{ANSWER, AnswerArgs};
use core_grant::Reach;
use core_pack_api::decls::grant::{Holder, roles};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{verbs, words};
use proofs_host::{done, refused};

#[test]
fn after_a_close_and_a_reopen_once_the_attempt_row_is_committed_and_a_tick_the_scope_saw_one_launch_and_the_order_has_one_attempt()
 {
    let (mut vault, scope) = vault(false, None);
    serving(&mut vault);
    let order = order(&mut vault, &pin("once"), world(), |_| {});
    passes(&mut vault, 3);
    vault.reopen();
    passes(&mut vault, 3);
    let read = seen(&mut vault, order);
    assert_eq!((read.placements.len(), read.attempts.len()), (1, 1));
    assert_eq!(read.attempts[0].1.phase, AttemptPhase::Running);
    let machine = vault.this_machine().id;
    assert_eq!(scope.asked("launch", machine), [key_of(&read, 1)]);
}

/// A member elsewhere is not told that the order is there; a guest at its place reads it and places none.
#[test]
fn a_member_of_another_project_reads_no_order_outside_the_calls_place() {
    let (mut vault, _) = vault(false, None);
    let order = order(&mut vault, &pin("at home"), facet("a"), |_| {});
    let read = OrderRef { order };
    let bea = vault.let_in("Bea", Some(facet("b")));
    let hidden = refused(vault.call_as(&bea.key, verbs::ORDER_READ, &read, facet("b")));
    assert_eq!(hidden.word, words::NO_SUCH_ORDER);
    let listed: Vec<OrderListed> = vault.done_by(Some(bea.key), verbs::ORDER_LIST, &(), facet("b"));
    assert!(listed.is_empty());
    let at_home = refused(vault.call_as(&bea.key, verbs::ORDER_READ, &read, facet("a")));
    assert_eq!(at_home.word, core_grant::words::MISSING_POWER);

    let guest = Holder::person(bea.person);
    vault.give(guest, Some(roles::GUEST), &[], Reach::At(facet("a")));
    let seen: OrderSeen = vault.done_by(Some(bea.key), verbs::ORDER_READ, &read, facet("a"));
    let again = order_of(seen.row.workload);
    let refusal = refused(vault.call_as(&bea.key, verbs::ORDER_PLACE, &again, facet("a")));
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER);
}

/// The Owner's no to a held launch is his word, not the scope's.
#[test]
fn a_held_launch_the_owner_said_no_to_ends_its_attempt_stopped_by_his_word_and_not_for_a_missing_scope()
 {
    let (mut vault, scope) = vault(false, Some("launch"));
    serving(&mut vault);
    let before = vault.open_asks().len();
    let order = order(&mut vault, &pin("asks"), world(), |_| {});
    passes(&mut vault, 2);
    let asks = vault.open_asks().split_off(before);
    assert!(!asks.is_empty());
    for ask in asks {
        let no = AnswerArgs {
            ask: ask.ask,
            reply: Reply::Deny,
            proof: ProofKind::ConfirmByHand,
            effect: ask.effect,
        };
        done(
            vault.owner_answer(ANSWER, &no, core_vault::log::log_place()),
            &ANSWER,
        );
    }
    vault.ticks_and_refusals(8);
    passes(&mut vault, 2);
    let after = seen(&mut vault, order);
    let why = words::STOPPED;
    assert_eq!(after.attempts[0].1.end.as_ref().unwrap().cause, why);
    assert_eq!(after.state.state, OrderState::GivenUp { why });
    assert!(scope.known().runs.is_empty() && vault.open_asks().len() == before);
}
