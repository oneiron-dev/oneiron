//! What the fourth reading asked for: one door for each fault it found, named as the rule the mend keeps. Each was
//! run red before its mend.

use crate::second_reading::a_tradeoff;
use crate::set_up::*;
use crate::third_reading::asks;
use core_pack_api::rows::store::RowKey;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::{keys, kinds, verbs};

// ---------------------------------------------------------------------------------------------
// A, C. One ask for one verdict, by the pack's own key; no list of asks is read
// ---------------------------------------------------------------------------------------------

/// The job's pass runs three times before anyone answers: one ask stands, and the verdict names it. The pack asks
/// for no power to list tasks: the ask is made under the pack's own key and read by its id, so no number of asks
/// at the place, open or ended, is a ceiling for a trade-off.
#[test]
fn the_pass_run_again_before_the_settlement_makes_one_ask_and_the_pack_holds_no_power_to_list_asks() {
    let mut bed = bed();
    let (of, candidate) = a_tradeoff(&mut bed);
    bed.vault.tick_after(HOUR_MS);
    let ask = bed.verdicts(candidate)[0].asked.expect("the job asked the Owners");
    bed.vault.tick_after(HOUR_MS);
    bed.vault.tick_after(HOUR_MS);
    assert_eq!((asks(&mut bed), bed.verdicts(candidate)[0].asked), (1, Some(ask)), "the pass run again asks nothing more");
    let by_hand: TradeoffSettled = bed.vault.owner(verbs::TRADEOFF, &of, home());
    assert_eq!((by_hand, asks(&mut bed)), (TradeoffSettled::Asked { ask }, 1), "the Owner's own call answers the ask the job made");
    let asked_for = pack_experiment_loop::declaration().grant_asked.powers;
    assert!(asked_for.iter().any(|power| *power == pack_tasks::verbs::ASK) && asked_for.iter().all(|power| *power != pack_tasks::verbs::LIST), "the pack asks, and lists no asks: {asked_for:?}");
}

// ---------------------------------------------------------------------------------------------
// B. No ask is adopted by its question
// ---------------------------------------------------------------------------------------------

/// The candidate's writer opens an ask with the very question of the verdict, put to the Owner, before the pack
/// asks, and the Owner answers it for the candidate. It is not the verdict's ask: the pack makes its own, the
/// verdict names that one, nothing is picked, and only the answer on the pack's own ask becomes the pick.
#[test]
fn an_ask_another_caller_opened_first_with_the_verdicts_question_is_not_adopted_and_only_the_packs_own_asks_answer_is_the_pick() {
    let mut bed = bed();
    let (of, candidate) = a_tradeoff(&mut bed);
    let owner = bed.vault.owner_person();
    let spec = pack_experiment_loop::tasks_forms::tradeoff_ask(of.verdict, vec![owner.into()]);
    let wren = bed.writer.key;
    let theirs: pack_tasks::forms::KeyedAsked = bed.vault.done_by(Some(wren), pack_tasks::verbs::ASK, &pack_experiment_loop::tasks_forms::AskArgs { task: None, spec }, home());
    let answer = |ask, option: &str| pack_tasks::forms::AnswerArgs { ask, option: option.into(), evidence: Vec::new(), text: None };
    let answered: pack_tasks::forms::Answered = bed.vault.owner(pack_tasks::verbs::ANSWER, &answer(theirs.asked.ask, "candidate"), home());
    assert!(answered.counted);
    owner_confirming(&mut bed.vault, verbs::TRADEOFF, &of, home());
    let asked: TradeoffSettled = bed.vault.owner(verbs::TRADEOFF, &of, home());
    let TradeoffSettled::Asked { ask } = asked else { panic!("the pack asks for itself: {asked:?}") };
    assert_ne!(ask, theirs.asked.ask, "the ask another caller opened is not the verdict's");
    assert_eq!((asks(&mut bed), bed.rows_in(&kinds::PICK), bed.verdicts(candidate)[0].asked), (2, 0, Some(ask)), "the pack's own ask stands beside the other, and the other's answer picked nothing");
    let answered: pack_tasks::forms::Answered = bed.vault.owner(pack_tasks::verbs::ANSWER, &answer(ask, "incumbent"), home());
    assert!(answered.counted);
    let settled: TradeoffSettled = bed.vault.owner(verbs::TRADEOFF, &of, home());
    assert!(matches!(settled, TradeoffSettled::Picked { choice, by: PickedBy::Person, .. } if choice == INCUMBENT), "the answer on the pack's own ask is the pick: {settled:?}");
    assert_eq!(bed.rows_in(&kinds::PICK), 1);
}

// ---------------------------------------------------------------------------------------------
// D. A kept run whose output went blocks no cohort
// ---------------------------------------------------------------------------------------------

/// The records the Store holds: a run's output is one.
fn records(bed: &mut Bed) -> Vec<RowKey> {
    let keys = bed.vault.stored_rows().into_iter().map(|(key, _)| key).filter(|key| key.table == core_pack_api::rows::memory::TABLE_RECORD).collect();
    bed.vault.reopen();
    keys
}

/// Two runs of a confirm are kept, then the Owner erases their outputs. The next confirm grades the kept runs from
/// the fingerprints they were kept with, asks the filler only for the runs that were not made, and says the
/// verdict: the erased outputs leave the held-out cohort neither blocked nor sealed for good.
#[test]
fn a_kept_run_whose_output_was_erased_is_graded_from_the_fingerprint_kept_with_it_and_the_confirm_finishes() {
    let mut bed = bed_asking(true);
    let (candidate, held_out, sealed_cases) = crate::owed::a_ready_candidate_the_job_was_fired_for(&mut bed);
    bed.vault.confirm_the_one_open_ask();
    let before = records(&mut bed);
    bed.vault.tick_after(HOUR_MS);
    bed.vault.confirm_the_one_open_ask();
    bed.vault.confirm_the_one_open_ask();
    let outputs: Vec<RowKey> = records(&mut bed).into_iter().filter(|key| !before.contains(key)).collect();
    assert_eq!(outputs.len(), 2, "two runs of the confirm were made and kept, each with an output of its own");
    // The erase drops the job's held confirm, which had read these rows (the core's rule for a held act): the
    // ticks that take the erase on say so, and the Owner's own confirm below is a new act.
    for output in &outputs {
        bed.vault.erase_confirmed(output, home());
        let _ = bed.vault.ticks_and_refusals(8);
    }
    assert_eq!(records(&mut bed).iter().filter(|key| outputs.contains(key)).count(), 0, "both outputs went");
    let confirmed: Confirmed = bed.vault.owner(verbs::CONFIRM, &ScoreArgs { candidate, cohort: held_out }, home());
    assert_eq!(confirmed.word, VerdictWord::Better, "the kept runs are graded as they ran");
    let runs: Vec<u64> = [INCUMBENT, candidate.hash].iter().flat_map(|version| sealed_cases.iter().map(move |case| (*version, case.clone()))).map(|(version, case)| bed.runs(&version, &case)).collect();
    assert_eq!(runs, vec![1, 1, 1, 1], "no run was made a second time for an output that went");
}

// ---------------------------------------------------------------------------------------------
// E. A closed campaign's open exposure keeps no shared cohort sealed
// ---------------------------------------------------------------------------------------------

/// Two campaigns on one thing are served one held-out cohort, which has its two servings. The first campaign is
/// closed with its exposure unconfirmed: that exposure can get no verdict and counts for nothing. The second
/// campaign's verdict comes, and the cohort retires with it.
#[test]
fn a_campaign_closed_with_an_unconfirmed_exposure_does_not_keep_the_cohort_it_shares_sealed_and_the_other_campaigns_verdict_retires_it() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    owner_sets(&mut bed.vault, keys::COHORT_RETIRE_AFTER, 2);
    let campaign = bed.open();
    let first = bed.fork(campaign, INCUMBENT, "a change");
    let other_goal = note(&mut bed.vault, "another goal for the same thing", home());
    let other: CampaignState = bed.vault.owner(verbs::OPEN, &OpenArgs { goal: other_goal, ..bed.open_args(quality(), None) }, home());
    let second = bed.fork(other.campaign, INCUMBENT, "another change");
    let (development, shown_cases) = bed.cohort(CasePurpose::Development, "dev", 2);
    let (held_out, sealed_cases) = bed.cohort(CasePurpose::HeldOut, "held", 2);
    for candidate in [first, second] {
        bed.passes(candidate.hash, &shown_cases);
        bed.passes(candidate.hash, &sealed_cases);
        bed.measured_and_ready(candidate, development);
        owner_confirming(&mut bed.vault, verbs::EXPOSE, &ScoreArgs { candidate, cohort: held_out }, home());
    }
    assert_eq!((bed.rows_in(&kinds::EXPOSURE), bed.cohort_shown(held_out).state.servings), (2, 2), "one cohort served both campaigns");
    owner_confirming(&mut bed.vault, verbs::CLOSE, &CampaignRef { campaign }, home());
    let confirmed: Confirmed = bed.vault.owner(verbs::CONFIRM, &ScoreArgs { candidate: second, cohort: held_out }, home());
    assert_eq!(confirmed.word, VerdictWord::Better, "the other campaign's verdict comes");
    assert!(bed.cohort_shown(held_out).state.retired, "the closed campaign's exposure does not keep the shared cohort sealed");
}

// ---------------------------------------------------------------------------------------------
// F. A confirm that waits is not asked for again when a sibling is served
// ---------------------------------------------------------------------------------------------

/// Under the asking policy a new vault starts with, the job's confirm of one candidate waits for the Owner's yes
/// to its first run. A sibling is then served the same cohort, which writes the cohort's row. The confirm that
/// waits names its campaign, its candidate and its cases, and not the cohort's row: it stays the step it was, its
/// ask stands, and no second ask is opened for it. The only new ask is the sibling's own first run.
#[test]
fn a_confirm_that_waits_for_a_yes_is_not_asked_for_again_when_a_sibling_is_served_the_same_cohort() {
    let mut bed = bed_asking(true);
    few_families_suffice(&mut bed, 2);
    owner_sets(&mut bed.vault, keys::COHORT_RETIRE_AFTER, 8);
    let campaign = bed.open();
    let mut candidates = Vec::new();
    for change in ["a first change", "a second change"] {
        let fork = ForkArgs { campaign, parent: INCUMBENT, change: Some(change_row(change)) };
        let held = held_fork_naming_the_campaign(&mut bed, &fork);
        assert!(matches!(held, core_gate::types::CallAnswer::Held { .. }), "{held:?}");
        bed.vault.confirm_the_one_open_ask();
        candidates.push(CandidateRef { campaign, hash: made_hash(&[INCUMBENT], &fork.change) });
    }
    let (development, shown_cases) = bed.cohort(CasePurpose::Development, "dev", 2);
    let (held_out, sealed_cases) = bed.cohort(CasePurpose::HeldOut, "held", 2);
    for candidate in &candidates {
        bed.passes(candidate.hash, &shown_cases);
        bed.passes(candidate.hash, &sealed_cases);
    }
    bed.measured_and_ready(candidates[0], development);
    bed.vault.tick_after(HOUR_MS);
    bed.vault.confirm_the_one_open_ask();
    bed.vault.tick_after(HOUR_MS);
    let waiting = bed.vault.open_asks();
    assert_eq!((bed.rows_in(&kinds::EXPOSURE), waiting.len()), (1, 1), "the first candidate's confirm waits for the yes to its first run");
    // The sibling is made ready and served the same cohort by the Owner's own act: the cohort's row is written.
    bed.measured_and_ready(candidates[1], development);
    let served = bed.vault.owner_answer(verbs::EXPOSE, &ScoreArgs { candidate: candidates[1], cohort: held_out }, home());
    bed.vault.done_or_confirmed(served, &verbs::EXPOSE);
    bed.vault.tick_after(HOUR_MS);
    bed.vault.tick_after(HOUR_MS);
    let open = bed.vault.open_asks();
    assert_eq!(bed.cohort_shown(held_out).state.servings, 2, "the sibling was served");
    assert!(open.iter().any(|ask| ask.ask == waiting[0].ask), "the ask of the confirm that waits stands");
    assert_eq!(open.len(), 2, "the confirm that waits and the sibling's own first run, and no second ask for the first: {open:?}");
}
