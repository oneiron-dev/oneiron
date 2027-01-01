use crate::set_up::*;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::{kinds, verbs};
use proofs_host::refused;

// The writer herself holds the scoring powers. The fixture counts reads of case sources by the target.
#[test]
fn the_writer_of_a_candidate_is_shown_no_sealed_case_and_her_own_expose_and_confirm_of_it_are_refused_and_the_packs_scoring_act_reads_the_case()
 {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("a change");
    let wren = bed.writer.key;
    let shown = |bed: &mut Bed, cohort| -> CohortShown {
        bed.vault.done_by(Some(wren), verbs::CASES_GET, &CohortRef { cohort }, home())
    };
    assert_eq!(shown(&mut bed, made.development).cases.len(), 2);
    for (servings, verb) in [(0, verbs::EXPOSE), (1, verbs::CONFIRM)] {
        if servings == 1 {
            owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
        }
        let sealed = shown(&mut bed, made.held_out);
        assert_eq!((sealed.state.servings, sealed.state.cases, sealed.state.sealed), (servings, 2, true));
        assert!(sealed.cases.is_empty() && sealed.flags.is_empty());
        for (call, why) in [(verb, "experiment.writer_may_not_score"), (verbs::MEASURE, "experiment.cohort_not_in_state")] {
            let refusal = refused(bed.vault.call_as(&wren, call, &made.serving(), home()));
            assert_eq!(refusal.word.as_str(), why, "{refusal}");
        }
        assert_eq!(bed.paired_cases(made.candidate, &made.sealed_cases), 0);
    }
    bed.vault.tick_after(HOUR_MS);
    assert_eq!(bed.paired_cases(made.candidate, &made.sealed_cases), 2, "the pack's scoring act read the sealed cases");
    assert!(matches!(&*bed.verdicts(made.candidate), [only] if only.word == VerdictWord::Better));
}

#[test]
fn after_a_close_between_the_exposure_and_the_verdict_one_tick_after_the_reopen_writes_one_verdict_and_the_cohort_counts_as_served_and_no_sealed_case_was_read_before_the_exposure_was_committed()
 {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("a change");
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    assert_eq!(bed.rows_in(&kinds::EXPOSURE), 1, "the exposure is committed");
    assert_eq!(
        bed.paired_cases(made.candidate, &made.sealed_cases),
        0,
        "no sealed case was read before the exposure was committed"
    );
    bed.vault.close();
    bed.vault.reopen();
    assert_eq!(bed.paired_cases(made.candidate, &made.sealed_cases), 0, "nor by the reopen");
    bed.vault.tick_after(HOUR_MS);
    assert_eq!(bed.cohort_shown(made.held_out).state.servings, 1, "the cohort counts as served");
    assert_eq!(bed.verdicts(made.candidate).len(), 1, "one verdict after the reopen and one tick");
    assert_eq!(
        bed.paired_cases(made.candidate, &made.sealed_cases),
        2,
        "the scoring read each sealed case once for each version, after the exposure"
    );
    bed.vault.tick_after(HOUR_MS);
    assert_eq!((bed.rows_in(&kinds::VERDICT), bed.paired_cases(made.candidate, &made.sealed_cases)), (1, 2));
}

#[test]
fn a_cohort_that_reached_its_servings_is_not_served_as_held_out_again_and_a_candidate_whose_verdict_was_unknown_is_exposed_on_a_newer_cohort_and_the_reference_cohort_is_still_there()
 {
    let mut bed = bed();
    let made = bed.ready_candidate("a change");
    let second = bed.fork(made.campaign, INCUMBENT, "another change");
    bed.measured_and_ready(second, made.development);
    let first = expose_and_confirm(&mut bed.vault, made.serving());
    assert_eq!(first.word, VerdictWord::Unknown);
    let served = bed.cohort_shown(made.held_out);
    assert_eq!((served.state.servings, served.state.retired), (1, true));
    let again =
        refused(bed.vault.owner_answer(verbs::EXPOSE, &ScoreArgs { candidate: second, cohort: made.held_out }, home()));
    assert_eq!(again.word.as_str(), "experiment.cohort_not_in_state", "{again}");
    assert!(again.why.contains("experiment.cohort.retire_after"), "the refusal names the key: {again}");
    let (reference, _) = bed.cohort(CasePurpose::Reference, "reference", 2);
    bed.vault.tick_after(1_000);
    let (newer, newer_cases) = bed.cohort(CasePurpose::HeldOut, "newer", 10);
    bed.passes(made.candidate.hash, &newer_cases);
    few_families_suffice(&mut bed, 2);
    bed.vault.tick_after(HOUR_MS);
    let verdicts = bed.verdicts(made.candidate);
    assert_eq!(
        verdicts.iter().map(|verdict| (verdict.cohort, verdict.word)).collect::<Vec<_>>(),
        vec![(made.held_out, VerdictWord::Unknown), (newer, VerdictWord::Better)],
        "the unknown candidate was served on the newer cohort"
    );
    let kept = bed.cohort_shown(reference);
    assert_eq!(
        (kept.state.sealed, kept.state.retired, kept.state.servings, kept.state.cases),
        (true, false, 0, 2),
        "the reference cohort is still there, unserved"
    );
    let retire = refused(bed.vault.owner_answer(verbs::CASES_RETIRE, &CohortRef { cohort: reference }, home()));
    assert_eq!(retire.word.as_str(), "experiment.cohort_not_in_state", "the reference cohort does not retire: {retire}");
}

#[test]
fn duplicate_fresh_source_with_second_family_does_not_mark_unused_family() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::memory::{RecordId, record_key};

    let mut bed = bed();
    let fam = |tag: &[u8]| Id::of(Purpose::new("experiment.bug038.family"), &[tag]);
    let draft = |source, family| CaseDraft { source, family, label: None };
    let unused = fam(b"unused-second");
    for (n, family) in [(1, fam(b"first")), (2, unused)] {
        let source = note(&mut bed.vault, &format!("fresh source {n}"), home());
        let mut cases = vec![draft(source.clone(), family)];
        if n == 1 {
            cases.push(draft(source.clone(), unused));
        }
        let cut = bed.author(CasePurpose::Development, cases);
        assert_eq!(cut.cases, 1);
        let shown = bed.cohort_shown(cut.cohort);
        let [case] = shown.cases.as_slice() else { panic!("expected only the first source") };
        assert_eq!((&case.source, case.family), (&source, family));
        assert_eq!(bed.rows_in(&kinds::FAMILY), n);
    }
    let parent = note(&mut bed.vault, "parent fresh source", home());
    let derived_id: Id = bed.vault.owner(Name::new("bench.derive"), &(parent.clone(), "derived child source"), home());
    let child = record_key(RecordId(derived_id));
    let cases = vec![draft(parent, fam(b"parent-fam")), draft(child, fam(b"child-other-fam"))];
    let args = AuthorArgs { thing: bed.thing.clone(), purpose: CasePurpose::Development, cases };
    denied(&mut bed.vault, verbs::CASES_AUTHOR, &args, pack_experiment_loop::words::SOURCE_HAS_ANOTHER_FAMILY);
    assert_eq!(bed.rows_in(&kinds::FAMILY), 2);
}
