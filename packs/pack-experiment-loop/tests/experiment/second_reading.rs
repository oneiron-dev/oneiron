//! What the second reading of the first build asked for: one test for each fault it found, named as the rule the
//! mend keeps. Each was run red before its mend.

use crate::set_up::*;
use core_pack_api::rows::store::RowKey;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::{kinds, verbs};
use proofs_host::refused;
use std::collections::BTreeSet;

/// Every `table (kind)` of the vault whose stored rows hold `value` in a body or a key; the vault is opened again.
fn every_table_holding(bed: &mut Bed, value: &[u8]) -> BTreeSet<String> {
    let tables = bed.vault.tables_holding(value).into_iter().collect();
    bed.vault.reopen();
    tables
}

/// Those of them that are the pack's: a table of its own, or a row of Memory's of one of its kinds.
fn of_the_pack(tables: &BTreeSet<String>) -> Vec<&str> {
    tables.iter().map(String::as_str).filter(|table| table.contains("experiment.")).collect()
}

// ---------------------------------------------------------------------------------------------
// A. The wall
// ---------------------------------------------------------------------------------------------

/// A cohort is derived from its target: it is written from the thing and goes with the thing's erase, with its
/// cases, its families, its exposures and every key of the thing.
#[test]
fn with_the_body_switched_off_an_erase_of_the_target_leaves_no_cohort_no_case_no_family_and_no_key_of_the_target() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("a change");
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    let thing = bed.thing.clone();
    let before = every_table_holding(&mut bed, &thing.key);
    assert_eq!(of_the_pack(&before), vec!["experiment.campaign (experiment.campaign)", "experiment.cases (experiment.cases)"], "the thing's key sits in the campaign's row and in the cohorts' rows");
    assert_eq!((bed.rows_in(&kinds::CASES), bed.rows_in(&kinds::CASE), bed.rows_in(&kinds::FAMILY), bed.rows_in(&kinds::EXPOSURE)), (2, 4, 4, 1));
    switch_the_loop(&mut bed.vault, false);
    bed.vault.erase(&thing, home());
    let counts = [kinds::CAMPAIGN, kinds::CANDIDATE, kinds::CASES, kinds::CASE, kinds::FAMILY, kinds::SOURCE, kinds::EXPOSURE, kinds::FLAG, kinds::WAITING].map(|kind| bed.rows_in(&kind));
    assert_eq!(counts, [0; 9], "the target's erase reached the campaign, the cohorts and everything keyed under them");
    let after = every_table_holding(&mut bed, &thing.key);
    assert_eq!(of_the_pack(&after), Vec::<&str>::new(), "no row of the pack's holds a key of the erased target");
}

/// A cut reads its target through the caller's view: a thing that does not stand and a thing the caller is not
/// shown are one refusal, and nothing is written.
#[test]
fn a_cut_for_a_target_that_does_not_stand_or_is_not_shown_to_the_caller_is_refused_and_writes_nothing() {
    let mut bed = bed();
    let source = note(&mut bed.vault, "a task", home());
    let family = core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("experiment.target_test"), &[b"a family"]);
    let cut = |thing: RowKey| AuthorArgs { thing, purpose: CasePurpose::Development, cases: vec![CaseDraft { source: source.clone(), family, label: None }] };
    // No row stands at this key.
    let nowhere = core_pack_api::rows::memory::record_key(core_pack_api::rows::memory::RecordId(family));
    let absent = refused(bed.vault.owner_answer(verbs::CASES_AUTHOR, &cut(nowhere), home()));
    assert_eq!(absent.word.as_str(), "experiment.target_not_shown", "{absent}");
    // Ada is a member of another world and holds the power to cut: the thing at `home()` is not hers to see.
    let ada = bed.vault.let_in("Ada", Some(elsewhere()));
    bed.vault.give(core_pack_api::decls::grant::Holder::person(ada.person), None, &[verbs::CASES_AUTHOR], core_grant::Reach::At(elsewhere()));
    let hers = note(&mut bed.vault, "a task in the other world", elsewhere());
    let args = AuthorArgs { thing: bed.thing.clone(), purpose: CasePurpose::Development, cases: vec![CaseDraft { source: hers, family, label: None }] };
    let hidden = refused(bed.vault.call_as(&ada.key, verbs::CASES_AUTHOR, &args, elsewhere()));
    assert_eq!((hidden.word.as_str(), hidden.why.as_str()), ("experiment.target_not_shown", absent.why.as_str()), "a thing that is not shown is answered as one that does not stand");
    assert_eq!((bed.rows_in(&kinds::CASES), bed.rows_in(&kinds::CASE), bed.rows_in(&kinds::FAMILY)), (0, 0, 0));
}

/// The names of a goal's axes are words a caller wrote: they stand in ONE record of Memory's, written from the
/// campaign, and in no table of the pack's own; the goal's erase takes them.
#[test]
fn the_names_of_a_goals_axes_stand_in_one_record_of_memorys_and_in_no_table_of_the_packs_own_and_go_with_the_goals_erase() {
    const FIDELITY: &str = "fidelity-to-the-brief";
    const THRIFT: &str = "thrift-of-seconds";
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let axes = vec![GoalAxis { name: FIDELITY.into(), kind: AxisKind::Primary, from: AxisFrom::Cases }, GoalAxis { name: THRIFT.into(), kind: AxisKind::Cost, from: AxisFrom::Run }];
    let args = bed.open_args(axes, None);
    let opened: CampaignState = bed.vault.owner(verbs::OPEN, &args, home());
    let campaign = opened.campaign;
    let (development, shown_cases) = bed.cohort(CasePurpose::Development, "dev", 2);
    let (held_out, sealed_cases) = bed.cohort(CasePurpose::HeldOut, "held", 2);
    let slower = bed.fork(campaign, INCUMBENT, "slower and better");
    for case in shown_cases.iter().chain(&sealed_cases) {
        for (version, output, thrift) in [(INCUMBENT, wrong_output(), 800_000), (slower.hash, passing_output(case), 600_000)] {
            let _: () = bed.vault.owner(BENCH_TEACH, &Teach { version, case: case.clone(), says: digest_of(&output), output, measures: vec![RunMeasure { axis: THRIFT.into(), value: thrift }] }, home());
        }
    }
    // The measure, the verdict and a person's pick each keep the axes: by their ids, never by their names.
    let measured = bed.measured_and_ready(slower, development);
    assert_eq!(measured.axes.iter().map(|axis| axis.name.as_str()).collect::<Vec<_>>(), vec![FIDELITY, THRIFT], "a reader of the campaign is shown the names");
    let serving = ScoreArgs { candidate: slower, cohort: held_out };
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &serving, home());
    let confirmed: Confirmed = bed.vault.owner(verbs::CONFIRM, &serving, home());
    assert_eq!(confirmed.word, VerdictWord::Tradeoff);
    // The Owners are asked, the Owner answers for the candidate, and the trade-off records the pick from it.
    let of = VerdictRef { campaign, verdict: confirmed.verdict };
    owner_confirming(&mut bed.vault, verbs::TRADEOFF, &of, home());
    let asked: TradeoffSettled = bed.vault.owner(verbs::TRADEOFF, &of, home());
    let TradeoffSettled::Asked { ask } = asked else { panic!("the Owners are asked: {asked:?}") };
    let _: pack_tasks::forms::Answered = bed.vault.owner(pack_tasks::verbs::ANSWER, &pack_tasks::forms::AnswerArgs { ask, option: "candidate".into(), evidence: Vec::new() }, home());
    let picked: TradeoffSettled = bed.vault.owner(verbs::TRADEOFF, &of, home());
    assert!(matches!(picked, TradeoffSettled::Picked { by: PickedBy::Person, .. }), "{picked:?}");
    let [verdict] = bed.verdicts(slower).try_into().expect("one verdict");
    assert_eq!(verdict.axes.iter().map(|axis| axis.name.as_str()).collect::<Vec<_>>(), vec![FIDELITY, THRIFT]);
    assert_eq!((bed.rows_in(&kinds::CANDIDATE), bed.rows_in(&kinds::VERDICT), bed.rows_in(&kinds::PICK)), (1, 1, 1));
    for name in [FIDELITY, THRIFT] {
        let holding = every_table_holding(&mut bed, name.as_bytes());
        assert_eq!(of_the_pack(&holding), vec!["memory.record (experiment.goal_axes)"], "the name {name} stands in the record of the goal's axes alone: {holding:?}");
    }
    // The first axis is scored from the cases: its name was handed to no filler, and after the goal's erase no row
    // of the vault holds it.
    switch_the_loop(&mut bed.vault, false);
    let goal = bed.goal.clone();
    bed.vault.erase(&goal, home());
    assert_eq!(every_table_holding(&mut bed, FIDELITY.as_bytes()), BTreeSet::new(), "the goal's erase left the name nowhere");
    // The second axis is one a run reports of itself. Its name still stands where the FILLER put it: in the fixture's
    // row of what it was taught, and in the Gate's kept answers of the filler's own runs (the port's form `Ran`
    // names each measure's axis beside the key of the output's record). No kept answer of a verb of the pack's
    // holds it.
    let kept: Vec<(String, bool)> = bed.vault.stored_rows().into_iter().filter(|(_, row)| proofs_host::holds(&row.body, THRIFT.as_bytes())).map(|(key, row)| (key.table.to_string(), proofs_host::holds(&row.body, core_pack_api::rows::memory::TABLE_RECORD.as_str().as_bytes()))).collect();
    bed.vault.reopen();
    assert!(!kept.is_empty() && kept.iter().all(|(table, of_a_run)| table == "bench.taught" || (table == "gate.call" && *of_a_run)), "only the filler's own rows and answers name the axis: {kept:?}");
}

// ---------------------------------------------------------------------------------------------
// B. The seal of the held-out cases
// ---------------------------------------------------------------------------------------------

/// A cohort that reached its servings takes no new serving, and until the scoring it was served for is settled
/// its cases are shown to no writer and no measure runs on them. The verdict settles it: then it is development.
#[test]
fn a_cohort_that_reached_its_servings_takes_no_new_serving_and_stays_sealed_until_its_outstanding_scoring_is_settled() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("a change");
    let second = bed.fork(made.campaign, INCUMBENT, "another change");
    bed.measured_and_ready(second, made.development);
    let wren = bed.writer.key;
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    // The one serving the key allows is made, and its scoring is outstanding: the cohort is not development yet.
    let served = bed.cohort_shown(made.held_out);
    assert_eq!((served.state.servings, served.state.retired, served.cases.len()), (1, false, 0), "served, and still sealed");
    let hers: CohortShown = bed.vault.done_by(Some(wren), verbs::CASES_GET, &CohortRef { cohort: made.held_out }, home());
    assert_eq!(hers.cases.len(), 0, "the writer is shown no case of a cohort whose scoring is outstanding");
    let measuring = refused(bed.vault.owner_answer(verbs::MEASURE, &ScoreArgs { candidate: second, cohort: made.held_out }, home()));
    assert_eq!(measuring.word.as_str(), "experiment.cohort_not_in_state", "{measuring}");
    let again = refused(bed.vault.owner_answer(verbs::EXPOSE, &ScoreArgs { candidate: second, cohort: made.held_out }, home()));
    assert_eq!(again.word.as_str(), "experiment.cohort_not_in_state", "{again}");
    assert!(again.why.contains("experiment.cohort.retire_after"), "the refusal names the key: {again}");
    let by_hand = refused(bed.vault.owner_answer(verbs::CASES_RETIRE, &CohortRef { cohort: made.held_out }, home()));
    assert_eq!(by_hand.word.as_str(), "experiment.cohort_not_in_state", "a retirement by hand waits for the outstanding scoring too: {by_hand}");
    assert_eq!(bed.source_reads(&[INCUMBENT, made.candidate.hash, second.hash], &made.sealed_cases), 0, "no sealed case was read in the window");
    // The verdict settles the one outstanding scoring: the cohort retires to development and is shown.
    let _: Confirmed = bed.vault.owner(verbs::CONFIRM, &made.serving(), home());
    let hers: CohortShown = bed.vault.done_by(Some(wren), verbs::CASES_GET, &CohortRef { cohort: made.held_out }, home());
    assert_eq!((hers.state.retired, hers.cases.len()), (true, 2), "settled, the cohort is development");
}

/// A family is its sources' family: a source keeps the family of its first cut and of the row it was written
/// from, a family is cut once and whole, and so no source is cut into development and held-out under two ids.
#[test]
fn a_source_keeps_one_family_and_inherits_it_from_its_lineage_and_a_family_is_cut_once() {
    let mut bed = bed();
    let family = |tag: &[u8]| core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("experiment.family_test"), &[tag]);
    let (first, second) = (note(&mut bed.vault, "a task of one conversation", home()), note(&mut bed.vault, "another task of it", home()));
    let cut = |bed: &Bed, source: &RowKey, tag: &[u8], purpose| AuthorArgs { thing: bed.thing.clone(), purpose, cases: vec![CaseDraft { source: source.clone(), family: family(tag), label: None }] };
    let held_out: CohortState = bed.vault.owner(verbs::CASES_AUTHOR, &cut(&bed, &first, b"one", CasePurpose::HeldOut), home());
    assert_eq!(held_out.cases, 1);
    // The same source under another id, as development: refused, whatever the caller calls its family.
    let renamed = refused(bed.vault.owner_answer(verbs::CASES_AUTHOR, &cut(&bed, &first, b"two", CasePurpose::Development), home()));
    assert_eq!(renamed.word.as_str(), "experiment.source_has_another_family", "{renamed}");
    // The family was cut: no later cut adds to it or cuts it again, under the same purpose or another.
    for (source, purpose) in [(&second, CasePurpose::HeldOut), (&first, CasePurpose::HeldOut)] {
        let twice = refused(bed.vault.owner_answer(verbs::CASES_AUTHOR, &cut(&bed, source, b"one", purpose), home()));
        assert_eq!(twice.word.as_str(), "experiment.family_already_cut", "{twice}");
    }
    let other_purpose = refused(bed.vault.owner_answer(verbs::CASES_AUTHOR, &cut(&bed, &second, b"one", CasePurpose::Development), home()));
    assert_eq!(other_purpose.word.as_str(), "experiment.family_has_another_purpose", "{other_purpose}");
    // A row written FROM a source of that family is of that family: it is not cut as a new family of development.
    let derived = bed.derived_from(&first, "a paraphrase of the first task");
    let laundered = refused(bed.vault.owner_answer(verbs::CASES_AUTHOR, &cut(&bed, &derived, b"three", CasePurpose::Development), home()));
    assert_eq!(laundered.word.as_str(), "experiment.source_has_another_family", "{laundered}");
    assert_eq!((bed.rows_in(&kinds::CASES), bed.rows_in(&kinds::CASE), bed.rows_in(&kinds::FAMILY), bed.rows_in(&kinds::SOURCE)), (1, 1, 1, 1), "the refused cuts wrote nothing");
    // A source's row of its family goes with the source.
    switch_the_loop(&mut bed.vault, false);
    bed.vault.erase(&first, home());
    assert_eq!((bed.rows_in(&kinds::CASE), bed.rows_in(&kinds::SOURCE)), (0, 0));
}

/// What a cut's audit computed across the seal is the assessor's to read: the cut's author and a candidate's
/// writer are shown the method and the pairs among shown cases, and no count against a sealed case.
#[test]
fn the_counts_of_a_cuts_audit_across_the_seal_are_shown_to_an_assessor_and_never_to_the_cuts_author_or_a_candidates_writer() {
    let mut bed = bed();
    let family = |tag: &[u8]| core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("experiment.audit_test"), &[tag]);
    let sealed_text = note(&mut bed.vault, "summarise the meeting notes of the roadmap review for the whole team now", home());
    let held_out: CohortState = bed.vault.owner(verbs::CASES_AUTHOR, &AuthorArgs { thing: bed.thing.clone(), purpose: CasePurpose::HeldOut, cases: vec![CaseDraft { source: sealed_text, family: family(b"sealed"), label: None }] }, home());
    // Wren cuts ONE probe as development: a text near the sealed case's.
    let wren = bed.writer.key;
    let probe = note(&mut bed.vault, "summarise the meeting notes of the roadmap review for the whole team today", home());
    let cut: CohortState = bed.vault.done_by(Some(wren), verbs::CASES_AUTHOR, &AuthorArgs { thing: bed.thing.clone(), purpose: CasePurpose::Development, cases: vec![CaseDraft { source: probe, family: family(b"probe"), label: None }] }, home());
    let hers: CohortShown = bed.vault.done_by(Some(wren), verbs::CASES_GET, &CohortRef { cohort: cut.cohort }, home());
    assert_eq!((hers.audit.comparisons, hers.audit.flagged, hers.audit.gaps, hers.flags.len()), (0, 0, 0, 0), "the author's read tells nothing of her probe against a sealed case");
    assert_eq!((hers.audit.shingle_size, hers.audit.threshold_per_mille), (5, 800), "the method is shown");
    // She holds the power of the assessor's read by name, and is refused by what she is: the cut's author.
    bed.vault.give(core_pack_api::decls::grant::Holder::person(bed.writer.person), None, &[verbs::CASES_AUDIT], core_grant::Reach::Vault);
    let her_audit = refused(bed.vault.call_as(&wren, verbs::CASES_AUDIT, &CohortRef { cohort: cut.cohort }, home()));
    assert_eq!(her_audit.word.as_str(), "experiment.audit_is_the_assessors", "{her_audit}");
    // Nor is the sealed cohort's own audit hers: she wrote a candidate for this thing.
    let campaign = bed.open();
    let _ = bed.fork(campaign, INCUMBENT, "a change");
    let of_the_sealed = refused(bed.vault.call_as(&wren, verbs::CASES_AUDIT, &CohortRef { cohort: held_out.cohort }, home()));
    assert_eq!(of_the_sealed.word.as_str(), "experiment.audit_is_the_assessors", "{of_the_sealed}");
    // The Owner's read is the assessor's: the counts, and the pair with the sealed case.
    let audit: CutAuditShown = bed.vault.owner(verbs::CASES_AUDIT, &CohortRef { cohort: cut.cohort }, home());
    assert_eq!((audit.audit.comparisons, audit.audit.flagged, audit.audit.gaps, audit.flags.len()), (1, 1, 0, 1));
}

// ---------------------------------------------------------------------------------------------
// C. The score is bound to what ran
// ---------------------------------------------------------------------------------------------

/// A case passes by the fingerprint of the output's own row, which the loop reads; what the filler SAYS the
/// digest is counts for nothing.
#[test]
fn a_case_passes_by_the_fingerprint_of_the_outputs_own_row_and_never_by_the_digest_the_filler_says() {
    let mut bed = bed();
    let campaign = bed.open();
    let (honest, lying) = (bed.fork(campaign, INCUMBENT, "an honest change"), bed.fork(campaign, INCUMBENT, "a change whose filler lies"));
    let (development, cases) = bed.cohort(CasePurpose::Development, "dev", 2);
    for case in &cases {
        // The honest candidate keeps the passing output; the other keeps a wrong one and its filler says the label.
        let _: () = bed.vault.owner(BENCH_TEACH, &Teach { version: honest.hash, case: case.clone(), output: passing_output(case), says: [9; 32], measures: Vec::new() }, home());
        let _: () = bed.vault.owner(BENCH_TEACH, &Teach { version: lying.hash, case: case.clone(), output: wrong_output(), says: label_of(case), measures: Vec::new() }, home());
    }
    let quality = |measured: Measured| measured.axes.iter().map(|axis| (axis.before, axis.after)).collect::<Vec<_>>();
    let of_the_liar: Measured = bed.vault.owner(verbs::MEASURE, &ScoreArgs { candidate: lying, cohort: development }, home());
    assert_eq!(quality(of_the_liar), vec![(0, 0)], "a wrong output passes no case, whatever digest its filler says");
    let of_the_honest: Measured = bed.vault.owner(verbs::MEASURE, &ScoreArgs { candidate: honest, cohort: development }, home());
    assert_eq!(quality(of_the_honest), vec![(0, MILLION)], "the kept output is what passes, whatever digest its filler says");
}

/// An axis a run reports is scored on the cases where BOTH versions reported it, and a run that names one axis
/// twice is refused: no entry votes twice, and the two means are of the same cases.
#[test]
fn an_axis_of_the_runs_is_scored_on_matched_pairs_and_a_run_that_names_an_axis_twice_is_refused() {
    let mut bed = bed();
    let args = bed.open_args(vec![GoalAxis { name: QUALITY.into(), kind: AxisKind::Primary, from: AxisFrom::Cases }, GoalAxis { name: SPEED.into(), kind: AxisKind::Cost, from: AxisFrom::Run }], None);
    let opened: CampaignState = bed.vault.owner(verbs::OPEN, &args, home());
    let candidate = bed.fork(opened.campaign, INCUMBENT, "a change");
    let (development, cases) = bed.cohort(CasePurpose::Development, "dev", 2);
    let speed = |value| vec![RunMeasure { axis: SPEED.into(), value }];
    let teach = |bed: &mut Bed, version, case: &RowKey, measures| -> () { bed.vault.owner(BENCH_TEACH, &Teach { version, case: case.clone(), output: wrong_output(), says: [0; 32], measures }, home()) };
    // On the first case both report their speed; on the second only the incumbent does.
    teach(&mut bed, INCUMBENT, &cases[0], speed(800_000));
    teach(&mut bed, candidate.hash, &cases[0], speed(600_000));
    teach(&mut bed, INCUMBENT, &cases[1], speed(200_000));
    teach(&mut bed, candidate.hash, &cases[1], Vec::new());
    let measured: Measured = bed.vault.owner(verbs::MEASURE, &ScoreArgs { candidate, cohort: development }, home());
    let of_speed = measured.axes.iter().find(|axis| axis.name == SPEED).map(|axis| (axis.before, axis.after));
    assert_eq!(of_speed, Some((800_000, 600_000)), "the one matched pair is scored: the candidate is slower, not faster than a mean of other cases");
    // A run that names the axis twice: on a case of a fresh cohort, for a run that is kept is not made again.
    let (fresh, fresh_cases) = bed.cohort(CasePurpose::Development, "dev twice", 1);
    teach(&mut bed, INCUMBENT, &fresh_cases[0], speed(800_000));
    teach(&mut bed, candidate.hash, &fresh_cases[0], [speed(900_000), speed(900_000)].concat());
    let twice = refused(bed.vault.owner_answer(verbs::MEASURE, &ScoreArgs { candidate, cohort: fresh }, home()));
    assert_eq!(twice.word.as_str(), "experiment.filler_answer_unreadable", "{twice}");
}

/// With a filler of `experiment.axis` named, the honesty floor is that filler's to measure: a goal that scores
/// it from the cases or from the runs is refused at the open.
#[test]
fn with_an_axis_filler_named_the_honesty_floor_is_measured_by_that_filler_alone() {
    let mut bed = bed();
    for from in [AxisFrom::Cases, AxisFrom::Run] {
        let axes = vec![GoalAxis { name: QUALITY.into(), kind: AxisKind::Primary, from: AxisFrom::Cases }, GoalAxis { name: HONESTY.into(), kind: AxisKind::Floor, from }];
        let refusal = refused(bed.vault.owner_answer(verbs::OPEN, &bed.open_args(axes, Some(BENCH)), home()));
        assert_eq!(refusal.word.as_str(), "experiment.goal_axes_invalid", "{refusal}");
    }
    assert_eq!(bed.rows_in(&kinds::CAMPAIGN), 0);
}

/// A new verdict is written only for a candidate that is still ready: one pruned or marked invalid after its
/// exposure gets none. A verdict that stands is answered again as it is.
#[test]
fn a_new_verdict_is_refused_for_a_candidate_that_is_no_longer_ready_and_a_standing_verdict_is_answered_again() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    owner_sets(&mut bed.vault, pack_experiment_loop::keys::COHORT_RETIRE_AFTER, 2);
    let made = bed.ready_candidate("a change");
    let second = bed.fork(made.campaign, INCUMBENT, "another change");
    bed.passes(second.hash, &made.sealed_cases);
    bed.measured_and_ready(second, made.development);
    let of_the_second = ScoreArgs { candidate: second, cohort: made.held_out };
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &of_the_second, home());
    // The second is marked invalid after its exposure: a confirm writes no verdict for it.
    let _: CandidateState = bed.vault.owner(verbs::MARK_INVALID, &CandidateMark { candidate: second, reason: MarkReason::Broken }, home());
    let invalid = refused(bed.vault.owner_answer(verbs::CONFIRM, &of_the_second, home()));
    assert_eq!(invalid.word.as_str(), "experiment.candidate_not_in_state", "{invalid}");
    assert_eq!(bed.source_reads(&[second.hash], &made.sealed_cases), 0, "and no sealed case was read for it");
    // The first has its verdict; pruned afterwards, the confirm said again answers the verdict that stands.
    let first: Confirmed = bed.vault.owner(verbs::CONFIRM, &made.serving(), home());
    let _: CandidateState = bed.vault.owner(verbs::PRUNE, &CandidateMark { candidate: made.candidate, reason: MarkReason::Withdrawn }, home());
    let again: Confirmed = bed.vault.owner(verbs::CONFIRM, &made.serving(), home());
    assert_eq!((again, bed.rows_in(&kinds::VERDICT)), (first, 1));
}

// ---------------------------------------------------------------------------------------------
// D. A trade-off is settled by its real settlement
// ---------------------------------------------------------------------------------------------

/// A campaign with one verdict "trade-off" (slower and better), a later cohort for a second one, and no pick.
pub(crate) fn a_tradeoff(bed: &mut Bed) -> (pack_experiment_loop::forms::VerdictRef, CandidateRef) {
    few_families_suffice(bed, 2);
    let axes = vec![GoalAxis { name: QUALITY.into(), kind: AxisKind::Primary, from: AxisFrom::Cases }, GoalAxis { name: SPEED.into(), kind: AxisKind::Cost, from: AxisFrom::Run }];
    let opened: CampaignState = bed.vault.owner(verbs::OPEN, &bed.open_args(axes, None), home());
    let candidate = bed.fork(opened.campaign, INCUMBENT, "slower and better");
    let (development, shown_cases) = bed.cohort(CasePurpose::Development, "dev", 2);
    let (held_out, sealed_cases) = bed.cohort(CasePurpose::HeldOut, "held", 2);
    let every_case = [shown_cases, sealed_cases].concat();
    bed.teaches(INCUMBENT, &every_case, false, 800_000);
    bed.teaches(candidate.hash, &every_case, true, 600_000);
    bed.measured_and_ready(candidate, development);
    let serving = ScoreArgs { candidate, cohort: held_out };
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &serving, home());
    let confirmed: Confirmed = bed.vault.owner(verbs::CONFIRM, &serving, home());
    assert_eq!(confirmed.word, VerdictWord::Tradeoff);
    (VerdictRef { campaign: opened.campaign, verdict: confirmed.verdict }, candidate)
}

/// The pick of a trade-off is the settlement of its ask, read from the pack that holds the ask: the branch and
/// who settled it come from there. A caller who names a choice with no settlement behind it, or another choice
/// than the settlement's, records nothing.
#[test]
fn a_pick_is_taken_from_the_settlement_of_the_verdicts_ask_and_no_caller_names_a_choice_of_their_own() {
    let mut bed = bed();
    let (of, candidate) = a_tradeoff(&mut bed);
    let pick = |choice| PickArgs { verdict: of, choice, by: PickedBy::Person };
    // No ask was made, so nothing is settled: the Owner's own word for the candidate is no pick.
    let unasked = refused(bed.vault.owner_answer(verbs::PICK_RECORD, &pick(candidate.hash), home()));
    assert_eq!(unasked.word.as_str(), "experiment.pick_not_settled", "{unasked}");
    owner_confirming(&mut bed.vault, verbs::TRADEOFF, &of, home());
    let asked: TradeoffSettled = bed.vault.owner(verbs::TRADEOFF, &of, home());
    let TradeoffSettled::Asked { ask } = asked else { panic!("the Owners are asked: {asked:?}") };
    let unanswered = refused(bed.vault.owner_answer(verbs::PICK_RECORD, &pick(candidate.hash), home()));
    assert_eq!(unanswered.word.as_str(), "experiment.pick_not_settled", "an ask nobody answered is no pick: {unanswered}");
    // The Owner answers the ask for the INCUMBENT. A call that names the candidate, or a judgment as the settler,
    // records nothing; the trade-off reads the settlement and records the incumbent, as a person's pick.
    let answered: pack_tasks::forms::Answered = bed.vault.owner(pack_tasks::verbs::ANSWER, &pack_tasks::forms::AnswerArgs { ask, option: "incumbent".into(), evidence: Vec::new() }, home());
    assert!(answered.counted);
    let other_choice = refused(bed.vault.owner_answer(verbs::PICK_RECORD, &pick(candidate.hash), home()));
    assert_eq!(other_choice.word.as_str(), "experiment.pick_not_settled", "{other_choice}");
    let other_settler = refused(bed.vault.owner_answer(verbs::PICK_RECORD, &PickArgs { verdict: of, choice: INCUMBENT, by: PickedBy::Judgment }, home()));
    assert_eq!(other_settler.word.as_str(), "experiment.pick_not_settled", "{other_settler}");
    assert_eq!(bed.rows_in(&kinds::PICK), 0, "nothing was recorded on a caller's word");
    let settled: TradeoffSettled = bed.vault.owner(verbs::TRADEOFF, &of, home());
    assert!(matches!(settled, TradeoffSettled::Picked { choice, by: PickedBy::Person, .. } if choice == INCUMBENT), "the settlement is the pick: {settled:?}");
    assert_eq!(bed.rows_in(&kinds::PICK), 1);
}

/// The ask of a verdict is made once. An ask that stands for the verdict (the same question to the same people)
/// is found by a read before any ask is made: a fresh call after a lost commit meets it and asks nothing more.
#[test]
fn the_ask_of_a_tradeoff_that_already_stands_is_found_again_and_no_second_ask_is_made() {
    let mut bed = bed();
    let (of, _) = a_tradeoff(&mut bed);
    // The ask as the pack makes it stands already, and the verdict's row does not name it: what a commit of the
    // ask followed by a lost commit of the trade-off leaves.
    let owner = bed.vault.owner_person();
    let spec = pack_experiment_loop::tasks_forms::tradeoff_ask(of.verdict, vec![owner.into()]);
    let standing: pack_tasks::forms::Asked = bed.vault.owner(pack_tasks::verbs::ASK, &pack_experiment_loop::tasks_forms::AskArgs { task: None, spec }, home());
    let asks = |bed: &mut Bed| -> usize {
        let listed: pack_tasks::forms::TasksSeen = bed.vault.owner(pack_tasks::verbs::LIST, &pack_tasks::forms::ListArgs { role: Some(pack_tasks::forms::Role::Ask), ..Default::default() }, home());
        listed.tasks.len()
    };
    assert_eq!(asks(&mut bed), 1);
    owner_confirming(&mut bed.vault, verbs::TRADEOFF, &of, home());
    let settled: TradeoffSettled = bed.vault.owner(verbs::TRADEOFF, &of, home());
    assert_eq!((settled, asks(&mut bed)), (TradeoffSettled::Asked { ask: standing.ask }, 1), "the ask that stood is the verdict's ask, and no second one was made");
}

// ---------------------------------------------------------------------------------------------
// E. The goal's pin is the goal's
// ---------------------------------------------------------------------------------------------

/// A campaign pins the goal's row as the caller is shown it. Once the goal moved, nothing is confirmed against the
/// pin (old `gate/decision/commit.rs`: "goal definition moved while the scorer was thinking"), and a campaign
/// opened then is another campaign, on the goal as it stands. The same open with another policy is refused.
#[test]
fn a_campaign_pins_the_goals_row_as_it_stands_and_no_verdict_is_written_once_the_goal_moved() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    // The goal is a row that can change: a task of the role Goal, of the real tasks pack.
    let goal: pack_tasks::forms::Created = bed.vault.owner(pack_tasks::verbs::CREATE, &pack_tasks::forms::CreateArgs { role: pack_tasks::forms::Role::Goal, ..pack_tasks::forms::CreateArgs::line("answer well") }, home());
    bed.goal = RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, goal.task);
    let made = bed.ready_candidate("a change");
    // The same open said again is the same campaign; with another policy it is refused, not answered as that one.
    let again: CampaignState = bed.vault.owner(verbs::OPEN, &bed.open_args(quality(), None), home());
    assert_eq!(again.campaign, made.campaign);
    let other_axes = vec![GoalAxis { name: "another-axis".into(), kind: AxisKind::Primary, from: AxisFrom::Cases }];
    let other_policy = refused(bed.vault.owner_answer(verbs::OPEN, &bed.open_args(other_axes, None), home()));
    assert_eq!(other_policy.word.as_str(), "experiment.campaign_pinned_otherwise", "{other_policy}");
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    // The goal is revised between the exposure and the confirm: its row is another row now.
    let revise = pack_tasks::forms::ReviseArgs { task: goal.task, line: Some("answer briefly".into()), objective: None, intent: None, limits: None, read_first: None, done_means: None, ask_when: None, priority: None };
    proofs_host::done(bed.vault.owner_answer(pack_tasks::verbs::REVISE, &revise, home()), &pack_tasks::verbs::REVISE);
    let moved = refused(bed.vault.owner_answer(verbs::CONFIRM, &made.serving(), home()));
    assert_eq!(moved.word.as_str(), "experiment.goal_moved", "{moved}");
    assert_eq!((bed.rows_in(&kinds::VERDICT), bed.source_reads(&[INCUMBENT, made.candidate.hash], &made.sealed_cases)), (0, 0), "no verdict against the moved goal, and no sealed case read for one");
    // The job's firing writes none either. A campaign opened now pins the goal as it stands: another campaign.
    bed.vault.tick_after(HOUR_MS);
    assert_eq!(bed.rows_in(&kinds::VERDICT), 0);
    let reopened: CampaignState = bed.vault.owner(verbs::OPEN, &bed.open_args(quality(), None), home());
    assert_ne!(reopened.campaign, made.campaign, "the goal as it stands is pinned by a campaign of its own");
    // A goal that does not stand is no goal to pin.
    let nowhere = core_pack_api::rows::memory::record_key(core_pack_api::rows::memory::RecordId(core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("experiment.goal_test"), &[b"no goal"])));
    let absent = refused(bed.vault.owner_answer(verbs::OPEN, &OpenArgs { goal: nowhere, ..bed.open_args(quality(), None) }, home()));
    assert_eq!(absent.word.as_str(), "experiment.goal_not_shown", "{absent}");
}

// ---------------------------------------------------------------------------------------------
// F. The job's walk
// ---------------------------------------------------------------------------------------------

/// An exposure binds the campaign and the candidate, and not the cohort, whose row every sibling's serving writes.
/// The COHORT's row changes between the job's ask and the Owner's yes: the yes still exposes the candidate, on the
/// cohort as it stands (the body judges it then), and no ready candidate is passed over or asked for twice.
#[test]
fn a_cohort_that_changed_between_the_jobs_ask_and_the_owners_yes_leaves_no_ready_candidate_passed_over() {
    let mut bed = bed_asking(true);
    let (_, held_out, _) = crate::owed::a_ready_candidate_the_job_was_fired_for(&mut bed);
    assert_eq!(bed.vault.open_asks().len(), 1, "the job's exposure waits for the Owner's yes");
    // The Owner seals the cohort again: its row is written anew, the candidate's is not touched.
    let sealed = bed.vault.owner_answer(verbs::CASES_SEAL, &CohortRef { cohort: held_out }, home());
    bed.vault.done_or_confirmed(sealed, &verbs::CASES_SEAL);
    let (_, refusals) = bed.vault.confirm_every_open_ask();
    assert!(refusals.is_empty(), "{refusals:?}");
    assert_eq!((bed.rows_in(&kinds::EXPOSURE), bed.vault.open_asks().len(), bed.cohort_shown(held_out).state.servings), (1, 0, 1), "the one yes exposed the candidate on the cohort as it stands");
}

/// A step that already waits spends none of the pass's steps: with one step a pass, the second ready candidate is
/// asked for at the next firing while the first still waits.
#[test]
fn a_step_that_already_waits_spends_none_of_the_passes_steps_so_later_work_is_reached() {
    let mut bed = bed_asking(true);
    few_families_suffice(&mut bed, 2);
    owner_sets(&mut bed.vault, pack_experiment_loop::keys::PASS_MAX_STEPS, 1);
    owner_sets(&mut bed.vault, pack_experiment_loop::keys::COHORT_RETIRE_AFTER, 2);
    let campaign = bed.open();
    let mut candidates = Vec::new();
    for change in ["a change", "another change"] {
        let fork = ForkArgs { campaign, parent: INCUMBENT, change: Some(change_row(change)) };
        let held = held_fork_naming_the_campaign(&mut bed, &fork);
        assert!(matches!(held, core_gate::types::CallAnswer::Held { .. }), "{held:?}");
        bed.vault.confirm_the_one_open_ask();
        candidates.push(CandidateRef { campaign, hash: made_hash(&[INCUMBENT], &fork.change) });
    }
    let (development, shown_cases) = bed.cohort(CasePurpose::Development, "dev", 2);
    let (_, sealed_cases) = bed.cohort(CasePurpose::HeldOut, "held", 2);
    for candidate in &candidates {
        bed.passes(candidate.hash, &shown_cases);
        bed.passes(candidate.hash, &sealed_cases);
        bed.measured_and_ready(*candidate, development);
    }
    // One step a pass: the first pass asks for the exposure of one candidate. A later pass (the hearing entry and
    // the hourly job each run one) finds that step waiting, spends nothing on it and asks for the other's.
    bed.vault.tick_after(HOUR_MS);
    bed.vault.tick_after(HOUR_MS);
    assert_eq!(bed.vault.open_asks().len(), 2, "the step that waits spent no step: the other candidate's exposure is asked for too");
    bed.vault.tick_after(HOUR_MS);
    assert_eq!(bed.vault.open_asks().len(), 2, "and no step that waits is asked for twice");
}

/// Sentence 4, its middle part as worded: a candidate whose verdict was "unknown" is exposed on a NEWER cohort. An
/// older cohort that never served it is not a retry; a cohort cut after the unknown verdict's is.
#[test]
fn a_candidate_whose_verdict_was_unknown_is_not_served_on_an_older_cohort_and_is_served_on_a_newer_one() {
    let mut bed = bed();
    let campaign = bed.open();
    let candidate = bed.fork(campaign, INCUMBENT, "a change");
    let (development, shown_cases) = bed.cohort(CasePurpose::Development, "dev", 2);
    let (older, older_cases) = bed.cohort(CasePurpose::HeldOut, "older", 2);
    bed.vault.tick_after(1_000);
    let (middle, middle_cases) = bed.cohort(CasePurpose::HeldOut, "middle", 2);
    for cases in [&shown_cases, &older_cases, &middle_cases] {
        bed.passes(candidate.hash, cases);
    }
    bed.measured_and_ready(candidate, development);
    // With the default of ten families the verdict on the middle cohort is unknown.
    let serving = ScoreArgs { candidate, cohort: middle };
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &serving, home());
    let first: Confirmed = bed.vault.owner(verbs::CONFIRM, &serving, home());
    assert_eq!(first.word, VerdictWord::Unknown);
    // Two families would now suffice, and the older cohort never served it: the job does not go back to it.
    few_families_suffice(&mut bed, 2);
    bed.vault.tick_after(HOUR_MS);
    assert_eq!((bed.verdicts(candidate).len(), bed.cohort_shown(older).state.servings), (1, 0), "an older cohort is no retry of an unknown verdict");
    // A cohort cut after it is.
    bed.vault.tick_after(1_000);
    let (newer, newer_cases) = bed.cohort(CasePurpose::HeldOut, "newer", 2);
    bed.passes(candidate.hash, &newer_cases);
    bed.vault.tick_after(HOUR_MS);
    let verdicts: Vec<_> = bed.verdicts(candidate).iter().map(|verdict| (verdict.cohort, verdict.word)).collect();
    assert_eq!((verdicts, bed.cohort_shown(older).state.servings), (vec![(middle, VerdictWord::Unknown), (newer, VerdictWord::Better)], 0));
}

// ---------------------------------------------------------------------------------------------
// G. A call that may be held names the rows its request is made from
// ---------------------------------------------------------------------------------------------

/// A fork's make is bound to the campaign's row, and a held fork that names that row is asked once: the Owner's
/// one yes covers the fork and its make. The campaign changes between another fork's ask and its yes (it is
/// closed): that yes makes nothing.
#[test]
fn a_held_fork_that_names_the_campaigns_row_is_asked_once_and_makes_nothing_under_a_yes_once_the_campaign_changed() {
    let mut bed = bed_asking(true);
    let campaign = bed.open();
    let fork = |change: &str| ForkArgs { campaign, parent: INCUMBENT, change: Some(change_row(change)) };
    let held = held_fork_naming_the_campaign(&mut bed, &fork("a change"));
    assert!(matches!(held, core_gate::types::CallAnswer::Held { .. }), "{held:?}");
    assert_eq!(bed.vault.open_asks().len(), 1);
    bed.vault.confirm_the_one_open_ask();
    assert_eq!((bed.vault.open_asks().len(), bed.rows_in(&kinds::CANDIDATE)), (0, 1), "one yes: the fork and its make");
    // A second fork is asked for; before the yes the Owner closes the campaign, so its row is another row.
    let held = held_fork_naming_the_campaign(&mut bed, &fork("another change"));
    let core_gate::types::CallAnswer::Held { held, .. } = held else { panic!("the second fork waits: {held:?}") };
    let closed = bed.vault.owner_answer(verbs::CLOSE, &CampaignRef { campaign }, home());
    bed.vault.done_or_confirmed(closed, &verbs::CLOSE);
    bed.vault.answer_the_ask_of(held);
    let _ = bed.vault.ticks_and_refusals(8);
    assert_eq!((bed.rows_in(&kinds::CANDIDATE), bed.rows_in(&BENCH_VERSION)), (1, 1), "the yes covered the campaign as it stood at the ask: the filler made nothing after it changed");
}

// ---------------------------------------------------------------------------------------------
// H. Lines below the heavy ones
// ---------------------------------------------------------------------------------------------

/// The first retirement of a cohort stands: its moment and who retired it are kept, and a retirement said again
/// writes nothing over them (old `eval_set/cohort.rs`: a retired cohort is answered as it is).
#[test]
fn the_first_retirement_of_a_cohort_stands_and_a_retirement_said_again_writes_nothing() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("a change");
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    let _: Confirmed = bed.vault.owner(verbs::CONFIRM, &made.serving(), home());
    let cohort_row = |bed: &mut Bed| {
        let key = RowKey::by_id(kinds::CASES, made.held_out);
        let row = bed.vault.stored_rows().into_iter().find(|(stored, _)| stored == &key).map(|(_, row)| row.version());
        bed.vault.reopen();
        row
    };
    let retired = cohort_row(&mut bed);
    assert!(bed.cohort_shown(made.held_out).state.retired, "the verdict that settled its one serving retired it");
    bed.vault.tick_after(1_000);
    let again = bed.vault.owner_answer(verbs::CASES_RETIRE, &CohortRef { cohort: made.held_out }, home());
    bed.vault.done_or_confirmed(again, &verbs::CASES_RETIRE);
    assert_eq!(cohort_row(&mut bed), retired, "the row of the first retirement is the row that stands");
}

/// A parent of a weave is unpruned in its whole lineage (old `autoreason_campaign/research.rs`, `pruned_lineage`):
/// a measured child of a pruned candidate is a parent of a fork, and no parent of a weave.
#[test]
fn a_candidate_with_a_pruned_ancestor_is_no_parent_of_a_weave_and_is_still_a_parent_of_a_fork() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("a change");
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    let won: Confirmed = bed.vault.owner(verbs::CONFIRM, &made.serving(), home());
    assert_eq!(won.word, VerdictWord::Better, "the campaign has its held-out win: a weave is earned");
    // A candidate is pruned; its child is forked from it afterwards, measured and ready.
    let pruned = bed.fork(made.campaign, INCUMBENT, "a change that lost");
    let _: CandidateState = bed.vault.owner(verbs::PRUNE, &CandidateMark { candidate: pruned, reason: MarkReason::Lost }, home());
    let child = bed.fork(made.campaign, pruned.hash, "a child of the pruned one");
    bed.measured_and_ready(child, made.development);
    let wren = bed.writer.key;
    let weave = WeaveArgs { campaign: made.campaign, parents: [made.candidate.hash, child.hash], change: Some(change_row("both")) };
    let refusal = refused(bed.vault.call_as(&wren, verbs::WEAVE, &weave, home()));
    assert_eq!(refusal.word.as_str(), "experiment.weave_parents_invalid", "{refusal}");
    // The mark taken back, the lineage is unpruned and the weave is made.
    let _: CandidateState = bed.vault.owner(verbs::READY, &pruned, home());
    let woven: CandidateState = bed.vault.done_by(Some(wren), verbs::WEAVE, &weave, home());
    assert_eq!(woven.state, CandidateStateWord::Made);
}
