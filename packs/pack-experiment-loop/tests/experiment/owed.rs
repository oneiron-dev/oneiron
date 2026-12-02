//! What every pack owes, beside its gate.

use crate::set_up::*;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::{kinds, verbs};
use proofs_host::refused;

/// The second reader: without the power in the same place, and with it in another place.
#[test]
fn a_reader_without_the_power_is_refused_in_the_same_place_and_one_with_it_in_another_place_is_shown_no_campaign_no_cohort_and_no_verdict() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("a change");
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    let _: Confirmed = bed.vault.owner(verbs::CONFIRM, &made.serving(), home());
    let (of_campaign, of_cohort, of_candidate) = (CampaignRef { campaign: made.campaign }, CohortRef { cohort: made.development }, VerdictAsk::OfCandidate(made.candidate));
    let at_row = VerdictAsk::AtRow(core_pack_api::rows::store::RowKey::new(kinds::VERDICT, Vec::new()));
    // Gil holds no Grant: the Gate refuses him in the place where the rows stand.
    let gil = bed.vault.let_in("Gil", None);
    for word in [refused(bed.vault.call_as(&gil.key, verbs::SELECT, &of_campaign, home())), refused(bed.vault.call_as(&gil.key, verbs::CASES_GET, &of_cohort, home())), refused(bed.vault.call_as(&gil.key, verbs::VERDICT_GET, &of_candidate, home()))] {
        assert_eq!(word.word.as_str(), "grant.missing_power", "{word}");
    }
    // Ada is a member of another world and holds the read verbs there: no row of the first world is hers to see.
    let ada = bed.vault.let_in("Ada", Some(elsewhere()));
    let none = [
        (refused(bed.vault.call_as(&ada.key, verbs::SELECT, &of_campaign, elsewhere())), "experiment.no_such_campaign"),
        (refused(bed.vault.call_as(&ada.key, verbs::CASES_GET, &of_cohort, elsewhere())), "experiment.no_such_cohort"),
        (refused(bed.vault.call_as(&ada.key, verbs::VERDICT_GET, &of_candidate, elsewhere())), "experiment.no_such_campaign"),
        (refused(bed.vault.call_as(&ada.key, verbs::VERDICT_GET, &at_row, elsewhere())), "experiment.no_such_verdict"),
    ];
    for (refusal, word) in none {
        assert_eq!(refusal.word.as_str(), word, "{refusal}");
    }
    // Wren, a member of the first world, reads the campaign and its verdict there.
    let seen: Verdicts = bed.vault.done_by(Some(bed.writer.key), verbs::VERDICT_GET, &of_candidate, home());
    assert_eq!(seen.verdicts.len(), 1);
}

/// The erase that reaches everything: the goal's erase takes the campaign written from it, with the body off.
#[test]
fn with_the_body_switched_off_an_erase_of_the_goal_takes_the_campaign_its_candidates_and_its_verdicts() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("a change");
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    let _: Confirmed = bed.vault.owner(verbs::CONFIRM, &made.serving(), home());
    assert_eq!((bed.rows_in(&kinds::CAMPAIGN), bed.rows_in(&kinds::CANDIDATE), bed.rows_in(&kinds::VERDICT)), (1, 1, 1));
    switch_the_loop(&mut bed.vault, false);
    let goal = bed.goal.clone();
    bed.vault.erase(&goal, home());
    assert_eq!((bed.rows_in(&kinds::CAMPAIGN), bed.rows_in(&kinds::CANDIDATE), bed.rows_in(&kinds::VERDICT)), (0, 0, 0), "the goal's erase reached the campaign and what goes with it");
}

/// Proposed test RLE-003 of the brief's added designs, where the mechanism exists: a case is never scored for a
/// verdict on the cohort its candidate was measured and selected on, and a measure never runs on sealed cases.
#[test]
fn a_case_is_never_scored_for_a_verdict_on_the_cohort_that_selected_its_candidate_and_a_measure_never_runs_on_sealed_cases() {
    let mut bed = bed();
    let made = bed.ready_candidate("a change");
    let on_development = ScoreArgs { candidate: made.candidate, cohort: made.development };
    let exposing = refused(bed.vault.owner_answer(verbs::EXPOSE, &on_development, home()));
    assert_eq!(exposing.word.as_str(), "experiment.cohort_not_in_state", "{exposing}");
    let confirming = refused(bed.vault.owner_answer(verbs::CONFIRM, &on_development, home()));
    assert_eq!(confirming.word.as_str(), "experiment.no_exposure", "{confirming}");
    let measuring = refused(bed.vault.owner_answer(verbs::MEASURE, &made.serving(), home()));
    assert_eq!(measuring.word.as_str(), "experiment.cohort_not_in_state", "{measuring}");
    assert_eq!(bed.runs(&made.candidate.hash, &made.sealed_cases[0]), 0, "no sealed case was run by the refused measure");
    assert_eq!(bed.rows_in(&kinds::VERDICT), 0);
}

/// What the target protects is no target: the filler refuses, and the loop passes its word on and keeps no row.
#[test]
fn a_fork_the_targets_filler_refuses_is_refused_with_the_fillers_word_and_leaves_no_candidate() {
    let mut bed = bed();
    let campaign = bed.open();
    let protected = refused(bed.vault.call_as(&bed.writer.key.clone(), verbs::FORK, &ForkArgs { campaign, parent: INCUMBENT, change: Some(change_row("the protected part")) }, home()));
    assert_eq!(protected.word.as_str(), "bench.protected", "{protected}");
    // A candidate with the incumbent's bytes is no candidate; nor is a parent the campaign does not hold.
    let same = refused(bed.vault.call_as(&bed.writer.key.clone(), verbs::FORK, &ForkArgs { campaign, parent: INCUMBENT, change: None }, home()));
    assert_eq!(same.word.as_str(), "experiment.candidate_not_new", "{same}");
    let orphan = refused(bed.vault.call_as(&bed.writer.key.clone(), verbs::FORK, &ForkArgs { campaign, parent: [9; 32], change: None }, home()));
    assert_eq!(orphan.word.as_str(), "experiment.no_such_parent", "{orphan}");
    assert_eq!(bed.rows_in(&kinds::CANDIDATE), 0);
}
