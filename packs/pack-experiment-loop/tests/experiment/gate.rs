//! The sentences of the pack's gate (the brief's section 6), one test each, named as the sentence.

use crate::set_up::*;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::{kinds, verbs};
use proofs_host::refused;

/// Sentence 1, with the fixture filler in the place of `skills`: one verdict for the three keys.
#[test]
fn a_campaign_through_the_target_port_forks_measures_readies_exposes_and_confirms_one_verdict_for_the_candidates_hash_the_incumbents_hash_and_the_goals_revision() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let campaign = bed.open();
    let candidate = bed.fork(campaign, INCUMBENT, "a better prompt");
    assert_eq!(candidate.hash, made_hash(&[INCUMBENT], &Some(change_row("a better prompt"))), "the candidate's hash is the one the filler made");
    let (development, shown_cases) = bed.cohort(CasePurpose::Development, "dev", 2);
    let (held_out, sealed_cases) = bed.cohort(CasePurpose::HeldOut, "held", 2);
    bed.passes(candidate.hash, &shown_cases);
    bed.passes(candidate.hash, &sealed_cases);
    bed.passes(INCUMBENT, &sealed_cases[..1]);
    let measured = bed.measured_and_ready(candidate, development);
    assert_eq!((measured.cases, measured.axes.clone()), (2, vec![AxisMeasured { name: QUALITY.into(), kind: AxisKind::Primary, before: 0, after: MILLION }]));
    let args = ScoreArgs { candidate, cohort: held_out };
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &args, home());
    let confirmed: Confirmed = bed.vault.owner(verbs::CONFIRM, &args, home());
    assert_eq!(confirmed.word, VerdictWord::Better);
    let [verdict] = bed.verdicts(candidate).try_into().expect("one verdict");
    assert_eq!((verdict.candidate, verdict.incumbent, verdict.goal_revision, verdict.word, verdict.voided), (candidate.hash, INCUMBENT, GOAL_REVISION, VerdictWord::Better, false));
    assert_eq!((verdict.cases, verdict.scored, verdict.families, verdict.cohort, verdict.axes), (2, 2, 2, held_out, vec![AxisMeasured { name: QUALITY.into(), kind: AxisKind::Primary, before: MILLION / 2, after: MILLION }]));
    assert_eq!(bed.rows_in(&kinds::VERDICT), 1, "one verdict row");
}

/// Sentence 2, for the writer herself, proved by what was READ of the sealed cases: the fixture filler reads a
/// case's source row, as a filler does, and counts each read. NOT proved here, and the core's to give: the writer
/// as a RUN of an agent with its lineage (the brief's need G76: a body is told the actor, not the runs it started;
/// and in this set-up an agent's fork is held on an ask the Owner is not shown, so no test can have it answered),
/// and a seal on the SOURCE rows themselves (need G31: a member of the place reads a source through the pack that
/// holds it, outside this pack's reads).
#[test]
fn the_writer_of_a_candidate_is_shown_no_sealed_case_and_her_own_expose_and_confirm_of_it_are_refused_and_the_packs_scoring_act_reads_the_case() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("a change");
    let wren = bed.writer.key;
    let versions = [INCUMBENT, made.candidate.hash];
    // She holds the power to read cohorts: the development cases are shown to her, of the sealed cohort nothing.
    let shown: CohortShown = bed.vault.done_by(Some(wren), verbs::CASES_GET, &CohortRef { cohort: made.development }, home());
    assert_eq!(shown.cases.len(), 2, "the development cases are shown");
    let sealed: CohortShown = bed.vault.done_by(Some(wren), verbs::CASES_GET, &CohortRef { cohort: made.held_out }, home());
    assert_eq!((sealed.cases.len(), sealed.state.cases, sealed.state.sealed, sealed.flags.len()), (0, 2, true, 0), "of a sealed cohort she is shown the state and no case");
    // She holds the powers of both scoring verbs and of a measure, and is refused by what she is, the candidate's
    // writer; a measure never runs on sealed cases.
    let exposing = refused(bed.vault.call_as(&wren, verbs::EXPOSE, &made.serving(), home()));
    assert_eq!(exposing.word.as_str(), "experiment.writer_may_not_score", "{exposing}");
    let measuring = refused(bed.vault.call_as(&wren, verbs::MEASURE, &made.serving(), home()));
    assert_eq!(measuring.word.as_str(), "experiment.cohort_not_in_state", "{measuring}");
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    // The window between the exposure and the verdict: served, and still sealed to her.
    let confirming = refused(bed.vault.call_as(&wren, verbs::CONFIRM, &made.serving(), home()));
    assert_eq!(confirming.word.as_str(), "experiment.writer_may_not_score", "{confirming}");
    let in_the_window: CohortShown = bed.vault.done_by(Some(wren), verbs::CASES_GET, &CohortRef { cohort: made.held_out }, home());
    let measuring = refused(bed.vault.call_as(&wren, verbs::MEASURE, &made.serving(), home()));
    assert_eq!((in_the_window.cases.len(), in_the_window.state.servings, measuring.word.as_str()), (0, 1, "experiment.cohort_not_in_state"), "served, and no case is shown or measured on");
    assert_eq!(bed.source_reads(&versions, &made.sealed_cases), 0, "no call of hers read a sealed case, before the exposure or after it");
    // The pack's own scoring act, at the job's next firing, reads each sealed case once for each version.
    bed.vault.tick_after(HOUR_MS);
    assert_eq!(bed.source_reads(&versions, &made.sealed_cases), 4, "the pack's scoring act read the sealed cases");
    assert_eq!(bed.verdicts(made.candidate).iter().map(|verdict| verdict.word).collect::<Vec<_>>(), vec![VerdictWord::Better]);
}

/// Sentence 3. "No sealed case was read" is asserted on the reads themselves: the fixture filler counts each read
/// of a case's source row, and the count is taken from the Store after the exposure's row is on disk.
#[test]
fn after_a_close_between_the_exposure_and_the_verdict_one_tick_after_the_reopen_writes_one_verdict_and_the_cohort_counts_as_served_and_no_sealed_case_was_read_before_the_exposure_was_committed() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("a change");
    let versions = [INCUMBENT, made.candidate.hash];
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    // The exposure's row is stored, and no run of either version has read a sealed case's source.
    assert_eq!(bed.rows_in(&kinds::EXPOSURE), 1, "the exposure is committed");
    assert_eq!(bed.source_reads(&versions, &made.sealed_cases), 0, "no sealed case was read before the exposure was committed");
    bed.vault.close();
    bed.vault.reopen();
    assert_eq!(bed.source_reads(&versions, &made.sealed_cases), 0, "nor by the reopen");
    bed.vault.tick_after(HOUR_MS);
    assert_eq!(bed.cohort_shown(made.held_out).state.servings, 1, "the cohort counts as served");
    assert_eq!(bed.verdicts(made.candidate).len(), 1, "one verdict after the reopen and one tick");
    assert_eq!(bed.source_reads(&versions, &made.sealed_cases), 4, "the scoring read each sealed case once for each version, after the exposure");
    // A later firing writes no second verdict and reads no case again.
    bed.vault.tick_after(HOUR_MS);
    assert_eq!((bed.rows_in(&kinds::VERDICT), bed.source_reads(&versions, &made.sealed_cases)), (1, 4));
}

/// Sentence 4.
#[test]
fn a_cohort_that_reached_its_servings_is_not_served_as_held_out_again_and_a_candidate_whose_verdict_was_unknown_is_exposed_on_a_newer_cohort_and_the_reference_cohort_is_still_there() {
    let mut bed = bed();
    // With the default of `experiment.confirm.min_families` (10) two families say nothing better: unknown.
    let made = bed.ready_candidate("a change");
    let second = bed.fork(made.campaign, INCUMBENT, "another change");
    bed.measured_and_ready(second, made.development);
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    let first: Confirmed = bed.vault.owner(verbs::CONFIRM, &made.serving(), home());
    assert_eq!(first.word, VerdictWord::Unknown);
    // One serving retired the cohort (`experiment.cohort.retire_after` is 1): it serves no second candidate.
    let served = bed.cohort_shown(made.held_out);
    assert_eq!((served.state.servings, served.state.retired), (1, true));
    let again = refused(bed.vault.owner_answer(verbs::EXPOSE, &ScoreArgs { candidate: second, cohort: made.held_out }, home()));
    assert_eq!(again.word.as_str(), "experiment.cohort_not_in_state", "{again}");
    assert!(again.why.contains("experiment.cohort.retire_after"), "the refusal names the key: {again}");
    // A reference cohort and, later, a newer held-out cohort with the 10 families this campaign
    // opened under (lowering the Setting afterwards does not move an open campaign's bar).
    let (reference, _) = bed.cohort(CasePurpose::Reference, "reference", 2);
    bed.vault.tick_after(1_000);
    let (newer, newer_cases) = bed.cohort(CasePurpose::HeldOut, "newer", 10);
    bed.passes(made.candidate.hash, &newer_cases);
    few_families_suffice(&mut bed, 2);
    bed.vault.tick_after(HOUR_MS);
    let verdicts = bed.verdicts(made.candidate);
    assert_eq!(verdicts.iter().map(|verdict| (verdict.cohort, verdict.word)).collect::<Vec<_>>(), vec![(made.held_out, VerdictWord::Unknown), (newer, VerdictWord::Better)], "the unknown candidate was served on the newer cohort");
    let kept = bed.cohort_shown(reference);
    assert_eq!((kept.state.sealed, kept.state.retired, kept.state.servings, kept.state.cases), (true, false, 0, 2), "the reference cohort is still there, unserved");
    let retire = refused(bed.vault.owner_answer(verbs::CASES_RETIRE, &CohortRef { cohort: reference }, home()));
    assert_eq!(retire.word.as_str(), "experiment.cohort_not_in_state", "the reference cohort does not retire: {retire}");
}

/// Sentence 5.
#[test]
fn a_tie_on_every_axis_writes_not_better_and_a_candidate_that_lost_was_pruned_or_was_invalid_is_still_a_row_and_can_be_a_parent() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("a change");
    // The incumbent passes every sealed case too: a tie on the one axis.
    bed.passes(INCUMBENT, &made.sealed_cases);
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    let tie: Confirmed = bed.vault.owner(verbs::CONFIRM, &made.serving(), home());
    assert_eq!(tie.word, VerdictWord::NotBetter, "a tie is not better");
    // The candidate that lost is pruned, and is a parent of a fork; its child is marked invalid, and is a parent of a
    // fork too.
    let pruned: CandidateState = bed.vault.owner(verbs::PRUNE, &CandidateMark { candidate: made.candidate, reason: MarkReason::Lost }, home());
    assert_eq!(pruned.state, CandidateStateWord::Pruned);
    let child = bed.fork(made.campaign, made.candidate.hash, "a child of the one that lost");
    let invalid: CandidateState = bed.vault.owner(verbs::MARK_INVALID, &CandidateMark { candidate: child, reason: MarkReason::Broken }, home());
    assert_eq!(invalid.state, CandidateStateWord::Invalid);
    let grandchild = bed.fork(made.campaign, child.hash, "a child of the invalid one");
    let selection: Selection = bed.vault.owner(verbs::SELECT, &CampaignRef { campaign: made.campaign }, home());
    let state_of = |hash: VersionHash| selection.candidates.iter().find(|candidate| candidate.hash == hash).map(|candidate| (candidate.state, candidate.reason, candidate.parents.clone()));
    assert_eq!(state_of(made.candidate.hash), Some((CandidateStateWord::Pruned, Some(MarkReason::Lost), vec![INCUMBENT])));
    assert_eq!(state_of(child.hash), Some((CandidateStateWord::Invalid, Some(MarkReason::Broken), vec![made.candidate.hash])));
    assert_eq!(state_of(grandchild.hash), Some((CandidateStateWord::Made, None, vec![child.hash])));
    let kept: Vec<VerdictWord> = bed.verdicts(made.candidate).iter().map(|verdict| verdict.word).collect();
    assert_eq!((bed.rows_in(&kinds::CANDIDATE), kept, bed.rows_in(&kinds::VERDICT)), (3, vec![VerdictWord::NotBetter], 1), "every candidate is still a row, and the verdict that lost is kept with its word");
}

/// Sentence 8.
#[test]
fn an_erase_of_a_cases_source_reaches_the_case_and_the_verdict_stays_with_one_case_fewer_named_and_an_erase_of_a_campaign_reaches_its_candidates_and_verdicts() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("a change");
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    let _: Confirmed = bed.vault.owner(verbs::CONFIRM, &made.serving(), home());
    assert_eq!((bed.verdicts(made.candidate)[0].cases, bed.rows_in(&kinds::CASE)), (2, 4));
    // The source's own key sits in the case's row before the erase, and in no row of the pack's after it.
    let erased_source = made.sealed_cases[0].key.clone();
    assert_eq!(tables_of_the_pack_holding(&mut bed.vault, &erased_source), vec!["experiment.case"]);
    // With the body switched off, the Owner erases the source of one sealed case.
    switch_the_loop(&mut bed.vault, false);
    bed.vault.erase(&made.sealed_cases[0], home());
    assert_eq!((bed.rows_in(&kinds::CASE), bed.rows_in(&kinds::VERDICT)), (3, 1), "the case went with its source; the verdict stays");
    assert_eq!(tables_of_the_pack_holding(&mut bed.vault, &erased_source), Vec::<String>::new(), "no row of the pack's holds the erased source's key");
    // The whole Store, every table: the erased source's key stands only in rows of the core's own that keep an id
    // of what was erased (the ask of the erase, its call and receipt lines, Memory's mark of it, the copies' carry
    // and confirmation of it): no row of a pack's, and no row of Memory's content.
    let every: std::collections::BTreeSet<String> = bed.vault.tables_holding(&erased_source).into_iter().map(|table| table.split(' ').next().unwrap_or_default().to_string()).collect();
    bed.vault.reopen();
    let of_the_core = ["checkin.activity", "gate.call", "gate.receipt_line", "gate.receipt_line_here", "memory.mark", "replica.erase_carry", "replica.erase_confirmation"];
    assert_eq!(every.iter().map(String::as_str).collect::<Vec<_>>(), of_the_core, "only the core's own rows of the erase name the erased source");
    switch_the_loop(&mut bed.vault, true);
    let [verdict] = bed.verdicts(made.candidate).try_into().expect("the verdict stays");
    assert_eq!((verdict.cases, verdict.scored, verdict.word), (1, 2, VerdictWord::Better), "the verdict names one case fewer than it was scored on");
    // The candidate's hash sits in the candidate's row, the verdict's, the exposure's and its kept runs' before the
    // campaign goes: one kept run for each case it was run on, less the run of the case whose source was erased.
    let before = tables_of_the_pack_holding(&mut bed.vault, &made.candidate.hash);
    assert_eq!(before, vec!["experiment.candidate", "experiment.exposure", "experiment.run", "experiment.run", "experiment.run", "experiment.verdict"]);
    switch_the_loop(&mut bed.vault, false);
    bed.vault.erase(&core_pack_api::rows::store::RowKey::by_id(kinds::CAMPAIGN, made.campaign), home());
    assert_eq!((bed.rows_in(&kinds::CAMPAIGN), bed.rows_in(&kinds::CANDIDATE), bed.rows_in(&kinds::VERDICT)), (0, 0, 0), "the campaign's erase reached its candidates and verdicts, and (below) its kept runs");
    // The exposure stays with its cohort: it says the cohort was served, and holds ids and a hash, no content.
    assert_eq!(tables_of_the_pack_holding(&mut bed.vault, &made.candidate.hash), vec!["experiment.exposure"]);
}

/// The goal's row as the Store holds it: its bytes and its version. The vault is opened again.
fn goal_row(bed: &mut Bed) -> Option<(Vec<u8>, core_pack_api::base::fingerprint::Id)> {
    let goal = bed.goal.clone();
    let row = bed.vault.stored_rows().into_iter().find(|(key, _)| key == &goal).map(|(_, row)| (row.body.clone(), row.version()));
    bed.vault.reopen();
    row
}

/// Sentence 9, less its typed judgment (the core's need G9): on a verdict "trade-off" with no earlier pick the Owners
/// are asked through the real tasks pack; the one who wrote the candidate can neither answer the ask nor record the
/// pick; the pick is recorded, becomes a preference of the goal, and no goal record changed.
/// With it: a floor is not traded, and an axis the filler measured nothing of leaves the verdict unknown.
#[test]
fn on_a_tradeoff_with_no_earlier_pick_the_owners_are_asked_and_the_candidates_writer_cannot_answer_and_the_pick_is_recorded_and_no_goal_changed() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    owner_sets(&mut bed.vault, pack_experiment_loop::keys::COHORT_RETIRE_AFTER, 3);
    let axes = vec![
        GoalAxis { name: QUALITY.into(), kind: AxisKind::Primary, from: AxisFrom::Cases },
        GoalAxis { name: SPEED.into(), kind: AxisKind::Cost, from: AxisFrom::Run },
        GoalAxis { name: HONESTY.into(), kind: AxisKind::Floor, from: AxisFrom::Filler },
    ];
    let args = bed.open_args(axes, Some(BENCH));
    let goal_before = goal_row(&mut bed);
    assert!(goal_before.is_some(), "the goal's record stands");
    let opened: CampaignState = bed.vault.owner(verbs::OPEN, &args, home());
    let campaign = opened.campaign;
    let (development, shown_cases) = bed.cohort(CasePurpose::Development, "dev", 2);
    let (held_out, sealed_cases) = bed.cohort(CasePurpose::HeldOut, "held", 2);
    let every_case = [shown_cases, sealed_cases].concat();
    bed.teaches(INCUMBENT, &every_case, false, 800_000);
    bed.honesty(INCUMBENT, Some(900_000));
    // Slower and better, as honest: a trade-off. Faster and better, less honest: the floor is not traded.
    // Better and as fast, its honesty not measured: unknown.
    let slower = bed.fork(campaign, INCUMBENT, "slower and better");
    let dishonest = bed.fork(campaign, INCUMBENT, "better and less honest");
    let unmeasured = bed.fork(campaign, INCUMBENT, "better, honesty not measured");
    for (candidate, speed, honesty) in [(slower, 600_000, Some(900_000)), (dishonest, 900_000, Some(700_000)), (unmeasured, 800_000, None)] {
        bed.teaches(candidate.hash, &every_case, true, speed);
        bed.honesty(candidate.hash, honesty);
        bed.measured_and_ready(candidate, development);
    }
    let word_of = |bed: &mut Bed, candidate: CandidateRef| {
        let serving = ScoreArgs { candidate, cohort: held_out };
        owner_confirming(&mut bed.vault, verbs::EXPOSE, &serving, home());
        let confirmed: Confirmed = bed.vault.owner(verbs::CONFIRM, &serving, home());
        confirmed
    };
    let tradeoff = word_of(&mut bed, slower);
    assert_eq!(tradeoff.word, VerdictWord::Tradeoff);
    assert_eq!(word_of(&mut bed, dishonest).word, VerdictWord::NotBetter, "a floor is not traded, whatever else gained");
    let unknown = word_of(&mut bed, unmeasured);
    assert_eq!(unknown.word, VerdictWord::Unknown, "an axis with no value says nothing better");
    let [verdict] = bed.verdicts(slower).try_into().expect("one verdict");
    let measured = |name: &str, kind, before, after| AxisMeasured { name: name.into(), kind, before, after };
    assert_eq!(verdict.axes, vec![measured(QUALITY, AxisKind::Primary, 0, MILLION), measured(SPEED, AxisKind::Cost, 800_000, 600_000), measured(HONESTY, AxisKind::Floor, 900_000, 900_000)]);
    // No preference of the goal answers the question yet: the Owners, less the candidate's writer, are asked through
    // the real tasks pack, once (said again, it is the same ask).
    let of_the_tradeoff = VerdictRef { campaign, verdict: tradeoff.verdict };
    owner_confirming(&mut bed.vault, verbs::TRADEOFF, &of_the_tradeoff, home());
    let asked: TradeoffSettled = bed.vault.owner(verbs::TRADEOFF, &of_the_tradeoff, home());
    let TradeoffSettled::Asked { ask } = asked else { panic!("the Owners are asked: {asked:?}") };
    let again: TradeoffSettled = bed.vault.owner(verbs::TRADEOFF, &of_the_tradeoff, home());
    assert_eq!(again, TradeoffSettled::Asked { ask }, "said again, the trade-off is the same ask");
    // The writer of the candidate holds the powers to answer and to record a pick, and may do neither.
    let wren = bed.writer.key;
    let answer = pack_tasks::forms::AnswerArgs { ask, option: "candidate".into(), evidence: Vec::new(), text: None };
    let not_asked = refused(bed.vault.call_as(&wren, pack_tasks::verbs::ANSWER, &answer, home()));
    assert_eq!(not_asked.word.as_str(), "tasks.not_asked", "{not_asked}");
    let her_pick = refused(bed.vault.call_as(&wren, verbs::PICK_RECORD, &PickArgs { verdict: of_the_tradeoff, choice: slower.hash, by: PickedBy::Person }, home()));
    assert_eq!(her_pick.word.as_str(), "experiment.writer_may_not_score", "{her_pick}");
    // The Owner answers the ask and records the pick; a pick on a verdict that is no trade-off is refused.
    let answered: pack_tasks::forms::Answered = bed.vault.owner(pack_tasks::verbs::ANSWER, &answer, home());
    assert!(answered.counted);
    let pick = PickArgs { verdict: of_the_tradeoff, choice: slower.hash, by: PickedBy::Person };
    let recorded: Picked = bed.vault.owner(verbs::PICK_RECORD, &pick, home());
    let settled: TradeoffSettled = bed.vault.owner(verbs::TRADEOFF, &of_the_tradeoff, home());
    assert_eq!(settled, TradeoffSettled::Picked { pick: recorded.pick, choice: slower.hash, by: PickedBy::Person }, "the pick that stands is answered");
    // The pick became a preference of the goal: the same question (quality gained, speed lost) of a later candidate
    // is answered by the rule, and a question it does not match still needs a pick.
    let also_slower = bed.fork(campaign, INCUMBENT, "also slower and better");
    let faster_and_worse = bed.fork(campaign, INCUMBENT, "faster and worse");
    bed.teaches(also_slower.hash, &every_case, true, 500_000);
    bed.teaches(INCUMBENT, &every_case[..1], true, 800_000);
    bed.teaches(faster_and_worse.hash, &every_case, false, 900_000);
    for candidate in [also_slower, faster_and_worse] {
        bed.honesty(candidate.hash, Some(900_000));
        bed.measured_and_ready(candidate, development);
    }
    owner_sets(&mut bed.vault, pack_experiment_loop::keys::COHORT_RETIRE_AFTER, 9);
    let (later, later_cases) = bed.cohort(CasePurpose::HeldOut, "later", 2);
    bed.teaches(also_slower.hash, &later_cases, true, 500_000);
    bed.teaches(INCUMBENT, &later_cases[..1], true, 800_000);
    bed.teaches(INCUMBENT, &later_cases[1..], false, 800_000);
    bed.teaches(faster_and_worse.hash, &later_cases, false, 900_000);
    let serve = |bed: &mut Bed, candidate: CandidateRef| {
        let serving = ScoreArgs { candidate, cohort: later };
        owner_confirming(&mut bed.vault, verbs::EXPOSE, &serving, home());
        let confirmed: Confirmed = bed.vault.owner(verbs::CONFIRM, &serving, home());
        confirmed
    };
    let (same_question, other_question) = (serve(&mut bed, also_slower), serve(&mut bed, faster_and_worse));
    assert_eq!((same_question.word, other_question.word), (VerdictWord::Tradeoff, VerdictWord::Tradeoff));
    let by_the_rule: TradeoffSettled = bed.vault.owner(verbs::TRADEOFF, &VerdictRef { campaign, verdict: same_question.verdict }, home());
    assert!(matches!(by_the_rule, TradeoffSettled::Picked { choice, by: PickedBy::Rule, .. } if choice == also_slower.hash), "the goal's preference answered: {by_the_rule:?}");
    owner_confirming(&mut bed.vault, verbs::TRADEOFF, &VerdictRef { campaign, verdict: other_question.verdict }, home());
    let unmatched: TradeoffSettled = bed.vault.owner(verbs::TRADEOFF, &VerdictRef { campaign, verdict: other_question.verdict }, home());
    assert!(matches!(unmatched, TradeoffSettled::Asked { ask: second } if second != ask), "another question is another ask: {unmatched:?}");
    let not_a_tradeoff = refused(bed.vault.owner_answer(verbs::PICK_RECORD, &PickArgs { verdict: VerdictRef { campaign, verdict: unknown.verdict }, choice: unmeasured.hash, by: PickedBy::Person }, home()));
    assert_eq!(not_a_tradeoff.word.as_str(), "experiment.pick_not_of_a_tradeoff", "{not_a_tradeoff}");
    assert_eq!(bed.rows_in(&kinds::PICK), 2, "the Owner's pick and the rule's");
    // No goal record changed: the goal's own row is stored as it was before the campaign opened, byte for byte and
    // at the same version.
    let selection: Selection = bed.vault.owner(verbs::SELECT, &CampaignRef { campaign }, home());
    assert_eq!((selection.goal.clone(), selection.goal_revision), (bed.goal.clone(), GOAL_REVISION));
    assert_eq!(goal_row(&mut bed), goal_before, "the goal's row is the row it was");
}
