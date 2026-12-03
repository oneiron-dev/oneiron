//! What the third reading asked for: one door for each fault it found, named as the rule the mend keeps. Each was
//! run red before its mend.

use crate::second_reading::a_tradeoff;
use crate::set_up::*;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::RowKey;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::{keys, kinds, verbs};
use proofs_host::refused;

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

// ---------------------------------------------------------------------------------------------
// D. A stranded exposure holds no cohort sealed
// ---------------------------------------------------------------------------------------------

/// An exposure whose candidate was pruned can get no verdict (`experiment.confirm` refuses it): it does not count
/// as an outstanding scoring, so the cohort that had its servings retires. Taken back by `experiment.ready`
/// afterwards, the candidate gets no verdict on that cohort, whose cases are shown now.
#[test]
fn a_cohort_that_had_its_servings_retires_once_the_candidate_of_its_open_exposure_was_pruned_and_no_verdict_is_said_on_it_afterwards() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    owner_sets(&mut bed.vault, keys::COHORT_RETIRE_AFTER, 1);
    let made = bed.ready_candidate("a change");
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    let _: CandidateState = bed.vault.owner(verbs::PRUNE, &CandidateMark { candidate: made.candidate, reason: MarkReason::Withdrawn }, home());
    let retired = bed.vault.owner_answer(verbs::CASES_RETIRE, &CohortRef { cohort: made.held_out }, home());
    bed.vault.done_or_confirmed(retired, &verbs::CASES_RETIRE);
    assert!(bed.cohort_shown(made.held_out).state.retired, "the stranded exposure does not keep the cohort sealed for good");
    let _: CandidateState = bed.vault.owner(verbs::READY, &made.candidate, home());
    let late = refused(bed.vault.owner_answer(verbs::CONFIRM, &made.serving(), home()));
    assert_eq!(late.word.as_str(), "experiment.cohort_not_in_state", "{late}");
    bed.vault.tick_after(HOUR_MS);
    assert_eq!((bed.rows_in(&kinds::VERDICT), bed.source_reads(&[INCUMBENT, made.candidate.hash], &made.sealed_cases)), (0, 0), "no verdict on the retired cohort, by a call or by the job, and no case of it run for one");
}

// ---------------------------------------------------------------------------------------------
// F. N candidates waiting on one cohort are asked for N times
// ---------------------------------------------------------------------------------------------

/// Three ready candidates of one campaign under the asking policy a new vault starts with, one sealed held-out
/// cohort, and the job fired once: the candidates, the cohort and its cases.
fn three_ready_candidates_the_job_was_fired_for(bed: &mut Bed) -> (Vec<CandidateRef>, Id, Vec<RowKey>) {
    few_families_suffice(bed, 2);
    owner_sets(&mut bed.vault, keys::COHORT_RETIRE_AFTER, 8);
    let campaign = bed.open();
    let mut candidates = Vec::new();
    for change in ["a first change", "a second change", "a third change"] {
        let fork = ForkArgs { campaign, parent: INCUMBENT, change: Some(change_row(change)) };
        let held = held_fork_naming_the_campaign(bed, &fork);
        assert!(matches!(held, core_gate::types::CallAnswer::Held { .. }), "{held:?}");
        bed.vault.confirm_the_one_open_ask();
        candidates.push(CandidateRef { campaign, hash: made_hash(&[INCUMBENT], &fork.change) });
    }
    let (development, shown_cases) = bed.cohort(CasePurpose::Development, "dev", 2);
    let (held_out, sealed_cases) = bed.cohort(CasePurpose::HeldOut, "held", 2);
    for candidate in &candidates {
        bed.passes(candidate.hash, &shown_cases);
        bed.passes(candidate.hash, &sealed_cases);
        bed.measured_and_ready(*candidate, development);
    }
    bed.vault.tick_after(HOUR_MS);
    (candidates, held_out, sealed_cases)
}

/// Each exposure asks once. The serving of one candidate writes the cohort's row (its count of servings), and the
/// exposures of its siblings, which wait on the same cohort, stand under their own yes all the same: three
/// candidates, three asks, three exposures, and no ask is opened a second time.
#[test]
fn three_candidates_waiting_on_one_cohort_are_exposed_under_three_asks_and_no_ask_is_opened_again() {
    let mut bed = bed_asking(true);
    let (_, held_out, _) = three_ready_candidates_the_job_was_fired_for(&mut bed);
    assert_eq!(bed.vault.open_asks().len(), 3, "one ask for each candidate's exposure");
    let (_, refusals) = bed.vault.confirm_every_open_ask();
    assert!(refusals.is_empty(), "{refusals:?}");
    assert_eq!((bed.rows_in(&kinds::EXPOSURE), bed.cohort_shown(held_out).state.servings), (3, 3), "each yes exposed its candidate, whatever its siblings' servings wrote");
}

// ---------------------------------------------------------------------------------------------
// C. A held run is not paid for a candidate that was marked invalid while it waited
// ---------------------------------------------------------------------------------------------

/// Each run of the filler in the job's confirm is held for the Owner's yes. The candidate is marked invalid while
/// the first run waits: under the yes no run is made and no verdict is said, so nothing is paid for a candidate
/// that gets none. (The door passed before any change of this run, and it passes with the candidate's row left
/// out of the rows the confirm names: the confirm is run again under the yes and refuses a candidate that is no
/// longer ready before it asks the filler for anything.)
#[test]
fn a_candidate_marked_invalid_while_a_run_of_the_filler_is_held_is_not_run_under_the_yes() {
    let mut bed = bed_asking(true);
    let (candidate, _, sealed_cases) = crate::owed::a_ready_candidate_the_job_was_fired_for(&mut bed);
    bed.vault.confirm_the_one_open_ask();
    bed.vault.tick_after(HOUR_MS);
    assert_eq!((bed.rows_in(&kinds::EXPOSURE), bed.vault.open_asks().len()), (1, 1), "the confirm's first run waits for the Owner's yes");
    owner_confirming(&mut bed.vault, verbs::MARK_INVALID, &CandidateMark { candidate, reason: MarkReason::Withdrawn }, home());
    let _ = bed.vault.confirm_every_open_ask();
    let runs: u64 = [INCUMBENT, candidate.hash].iter().map(|version| sealed_cases.iter().map(|case| bed.runs(version, case)).sum::<u64>()).sum();
    assert_eq!((runs, bed.rows_in(&kinds::VERDICT)), (0, 0), "no run of the filler was made under the yes, and no verdict said");
}

// ---------------------------------------------------------------------------------------------
// B. A run of the filler is paid once
// ---------------------------------------------------------------------------------------------

/// How often the filler ran each version on each of these cases, the incumbent's first.
fn runs_of(bed: &mut Bed, candidate: &CandidateRef, cases: &[RowKey]) -> Vec<u64> {
    let mut runs = Vec::new();
    for version in [INCUMBENT, candidate.hash] {
        for case in cases {
            runs.push(bed.runs(&version, case));
        }
    }
    runs
}

/// Each run of the filler is kept by a commit of its own. The job's confirm is cut after two of its four runs
/// (it waits for a yes that does not come); the next act, the Owner's own confirm, asks the filler for the two
/// runs that were not made and for no run a second time, counted at the filler, and says the verdict.
#[test]
fn a_confirm_cut_after_two_of_its_four_runs_is_finished_by_the_next_act_with_two_more_runs_counted_at_the_filler() {
    let mut bed = bed_asking(true);
    let (candidate, held_out, sealed_cases) = crate::owed::a_ready_candidate_the_job_was_fired_for(&mut bed);
    bed.vault.confirm_the_one_open_ask();
    bed.vault.tick_after(HOUR_MS);
    bed.vault.confirm_the_one_open_ask();
    bed.vault.confirm_the_one_open_ask();
    assert_eq!(runs_of(&mut bed, &candidate, &sealed_cases).iter().sum::<u64>(), 2, "two of the four runs were made under two yeses");
    let confirmed: Confirmed = bed.vault.owner(verbs::CONFIRM, &ScoreArgs { candidate, cohort: held_out }, home());
    assert_eq!(confirmed.word, VerdictWord::Better);
    assert_eq!(runs_of(&mut bed, &candidate, &sealed_cases), vec![1, 1, 1, 1], "the next act asked the filler for the two runs that were not kept, and for none a second time");
}
