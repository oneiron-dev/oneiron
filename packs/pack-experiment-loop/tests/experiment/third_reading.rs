//! What the third reading asked for: one door for each fault it found, named as the rule the mend keeps. Each was
//! run red before its mend.

use crate::second_reading::a_tradeoff;
use crate::set_up::*;
use pack_experiment_loop::forms::TradeoffSettled;
use pack_experiment_loop::{kinds, verbs};

/// The asks at the place, in every state.
pub fn asks(bed: &mut Bed) -> usize {
    let listed: pack_tasks::forms::TasksSeen = bed.vault.owner(pack_tasks::verbs::LIST, &pack_tasks::forms::ListArgs { role: Some(pack_tasks::forms::Role::Ask), ..Default::default() }, home());
    listed.tasks.len()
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
    let answered: pack_tasks::forms::Answered = bed.vault.owner(pack_tasks::verbs::ANSWER, &pack_tasks::forms::AnswerArgs { ask, option: "incumbent".into(), evidence: Vec::new(), text: None }, home());
    assert!(answered.counted);
    bed.vault.tick_after(HOUR_MS);
    assert_eq!(bed.rows_in(&kinds::PICK), 1, "one tick after the settlement the pick stands");
    bed.vault.tick_after(HOUR_MS);
    assert_eq!((asks(&mut bed), bed.rows_in(&kinds::PICK)), (1, 1), "and a later firing writes no second pick and asks nothing");
}

/// An Owner who answers in words of their own picked neither side: `tasks` settles such an ask as `InWords`, and
/// the ask is over. The pass that reads it fails nothing, writes no pick and asks no second time, and the trade-off
/// still needs a pick.
#[test]
fn a_tradeoff_answered_in_own_words_needs_a_pick() {
    use pack_tasks::forms::{AnswerArgs, Answered};
    let mut bed = bed();
    let (tradeoff, candidate) = a_tradeoff(&mut bed);
    bed.vault.tick_after(HOUR_MS);
    let ask = bed.verdicts(candidate)[0].asked.expect("the job asked the Owners");
    let in_own_words = AnswerArgs {
        ask,
        option: String::new(),
        evidence: Vec::new(),
        text: Some("Neither yet: first show me the slowest case.".into()),
    };
    let answered: Answered = bed.vault.owner(pack_tasks::verbs::ANSWER, &in_own_words, home());
    assert!(answered.counted, "the words of the one asked settle the ask");
    // A tick with a refused act fails here.
    bed.vault.tick_after(HOUR_MS);
    let stand = (asks(&mut bed), bed.rows_in(&kinds::PICK));
    assert_eq!(stand, (1, 0), "no pick is written and nobody is asked again");
    let settled: TradeoffSettled = bed.vault.owner(verbs::TRADEOFF, &tradeoff, home());
    assert_eq!(settled, TradeoffSettled::NeedsAPick);
}

// ---------------------------------------------------------------------------------------------
// D. A stranded exposure holds no cohort sealed
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// F. N candidates waiting on one cohort are asked for N times
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// C. A held run is not paid for a candidate that was marked invalid while it waited
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// B. A run of the filler is paid once
// ---------------------------------------------------------------------------------------------
