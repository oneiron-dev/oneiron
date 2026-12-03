//! What the third reading asked for: one door for each fault it found, named as the rule the mend keeps. Each was
//! run red before its mend.

use crate::second_reading::a_tradeoff;
use crate::set_up::*;
use core_pack_api::base::fingerprint::Id;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::{kinds, verbs};

// ---------------------------------------------------------------------------------------------
// A. One ask for one verdict, found again in every state
// ---------------------------------------------------------------------------------------------

/// The ask as the pack makes it for the verdict, made while the verdict's row does not name it: what a commit of
/// the ask followed by a lost commit of the trade-off leaves.
fn an_ask_the_verdict_does_not_name(bed: &mut Bed, of: &VerdictRef) -> Id {
    let owner = bed.vault.owner_person();
    let spec = pack_experiment_loop::tasks_forms::tradeoff_ask(of.verdict, vec![owner.into()]);
    let standing: pack_tasks::forms::Asked = bed.vault.owner(pack_tasks::verbs::ASK, &pack_experiment_loop::tasks_forms::AskArgs { task: None, spec }, home());
    standing.ask
}

/// The asks at the place, in every state.
fn asks(bed: &mut Bed) -> usize {
    let listed: pack_tasks::forms::TasksSeen = bed.vault.owner(pack_tasks::verbs::LIST, &pack_tasks::forms::ListArgs { role: Some(pack_tasks::forms::Role::Ask), ..Default::default() }, home());
    listed.tasks.len()
}

/// An ask that was settled before the pack found it again is the verdict's ask all the same: its settlement
/// becomes the pick, by the person who settled it, and no second ask is made.
#[test]
fn an_ask_settled_before_the_pack_finds_it_again_becomes_the_pick_and_no_second_ask_is_made() {
    let mut bed = bed();
    let (of, candidate) = a_tradeoff(&mut bed);
    let standing = an_ask_the_verdict_does_not_name(&mut bed, &of);
    let answered: pack_tasks::forms::Answered = bed.vault.owner(pack_tasks::verbs::ANSWER, &pack_tasks::forms::AnswerArgs { ask: standing, option: "candidate".into(), evidence: Vec::new() }, home());
    assert!(answered.counted);
    owner_confirming(&mut bed.vault, verbs::TRADEOFF, &of, home());
    let settled: TradeoffSettled = bed.vault.owner(verbs::TRADEOFF, &of, home());
    assert!(matches!(settled, TradeoffSettled::Picked { choice, by: PickedBy::Person, .. } if choice == candidate.hash), "the settlement is the pick: {settled:?}");
    assert_eq!((asks(&mut bed), bed.rows_in(&kinds::PICK), bed.verdicts(candidate)[0].asked), (1, 1, Some(standing)), "one ask, one pick, and the verdict names the ask");
}

// ---------------------------------------------------------------------------------------------
// E. A settled trade-off waits for no caller
// ---------------------------------------------------------------------------------------------

/// The job's pass reads the settlement of a trade-off it asked (a read of the pack `tasks`; no new ask) and
/// records the pick: ask, settle, one tick, and the pick stands with no call of `experiment.tradeoff` or
/// `experiment.pick.record` by anyone.
#[test]
fn one_tick_after_the_ask_of_a_tradeoff_was_settled_the_pick_stands_with_no_callers_hand() {
    let mut bed = bed();
    let (_, candidate) = a_tradeoff(&mut bed);
    bed.vault.tick_after(HOUR_MS);
    let ask = bed.verdicts(candidate)[0].asked.expect("the job asked the Owners");
    bed.vault.tick_after(HOUR_MS);
    assert_eq!((asks(&mut bed), bed.rows_in(&kinds::PICK)), (1, 0), "an open ask is read and left: no pick, no second ask");
    let answered: pack_tasks::forms::Answered = bed.vault.owner(pack_tasks::verbs::ANSWER, &pack_tasks::forms::AnswerArgs { ask, option: "incumbent".into(), evidence: Vec::new() }, home());
    assert!(answered.counted);
    bed.vault.tick_after(HOUR_MS);
    assert_eq!(bed.rows_in(&kinds::PICK), 1, "one tick after the settlement the pick stands");
    bed.vault.tick_after(HOUR_MS);
    assert_eq!((asks(&mut bed), bed.rows_in(&kinds::PICK)), (1, 1), "and a later firing writes no second pick and asks nothing");
}
