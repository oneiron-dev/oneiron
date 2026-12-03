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
        for (version, digest, thrift) in [(INCUMBENT, [0; 32], 800_000), (slower.hash, label_of(case), 600_000)] {
            let _: () = bed.vault.owner(BENCH_TEACH, &Teach { version, case: case.clone(), digest, measures: vec![RunMeasure { axis: THRIFT.into(), value: thrift }] }, home());
        }
    }
    // The measure, the verdict and a person's pick each keep the axes: by their ids, never by their names.
    let measured = bed.measured_and_ready(slower, development);
    assert_eq!(measured.axes.iter().map(|axis| axis.name.as_str()).collect::<Vec<_>>(), vec![FIDELITY, THRIFT], "a reader of the campaign is shown the names");
    let serving = ScoreArgs { candidate: slower, cohort: held_out };
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &serving, home());
    let confirmed: Confirmed = bed.vault.owner(verbs::CONFIRM, &serving, home());
    assert_eq!(confirmed.word, VerdictWord::Tradeoff);
    let _: Picked = bed.vault.owner(verbs::PICK_RECORD, &PickArgs { verdict: VerdictRef { campaign, verdict: confirmed.verdict }, choice: slower.hash, by: PickedBy::Person }, home());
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
    // names each measure's axis). No kept answer of a verb of the pack's holds it.
    let kept: Vec<(String, bool)> = bed.vault.stored_rows().into_iter().filter(|(_, row)| proofs_host::holds(&row.body, THRIFT.as_bytes())).map(|(key, row)| (key.table.to_string(), proofs_host::holds(&row.body, BENCH_RAN.as_str().as_bytes()))).collect();
    bed.vault.reopen();
    assert!(!kept.is_empty() && kept.iter().all(|(table, of_a_run)| table == "bench.taught" || (table == "gate.call" && *of_a_run)), "only the filler's own rows and answers name the axis: {kept:?}");
}
