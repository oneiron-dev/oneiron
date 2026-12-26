//! The sentences of the pack's gate (the brief's section 6), one test each, named as the sentence.

use crate::set_up::*;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::{kinds, verbs};
use proofs_host::refused;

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

/// BUG-038: two draft entries for the same fresh source carrying different new families must
/// deduplicate before staging a family mark, leaving the unused second family free rather than
/// blocked by `FAMILY_ALREADY_CUT`.
#[test]
fn duplicate_fresh_source_with_second_family_does_not_mark_unused_family() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::memory::{RecordId, record_key};

    let mut bed = bed();
    let fam = |tag: &[u8]| Id::of(Purpose::new("experiment.bug038.family"), &[tag]);
    let s1 = note(&mut bed.vault, "first fresh source text", home());
    let f1 = fam(b"first");
    let f2 = fam(b"unused-second");

    let first: CohortState = bed.vault.owner(
        verbs::CASES_AUTHOR,
        &AuthorArgs {
            thing: bed.thing.clone(),
            purpose: CasePurpose::Development,
            cases: vec![
                CaseDraft {
                    source: s1.clone(),
                    family: f1,
                    label: None,
                },
                CaseDraft {
                    source: s1.clone(),
                    family: f2,
                    label: None,
                },
            ],
        },
        home(),
    );
    assert_eq!(first.cases, 1);
    let shown = bed.cohort_shown(first.cohort);
    assert_eq!(shown.cases.len(), 1);
    assert_eq!((&shown.cases[0].source, shown.cases[0].family), (&s1, f1));
    assert_eq!(
        bed.rows_in(&kinds::FAMILY),
        1,
        "only the accepted first family should be marked"
    );

    // The unused second family remains free to cut in a later cohort.
    let s2 = note(&mut bed.vault, "second fresh source text", home());
    let second: CohortState = bed.vault.owner(
        verbs::CASES_AUTHOR,
        &AuthorArgs {
            thing: bed.thing.clone(),
            purpose: CasePurpose::Development,
            cases: vec![CaseDraft {
                source: s2.clone(),
                family: f2,
                label: None,
            }],
        },
        home(),
    );
    assert_eq!(second.cases, 1);
    let second_shown = bed.cohort_shown(second.cohort);
    assert_eq!(second_shown.cases.len(), 1);
    assert_eq!(
        (&second_shown.cases[0].source, second_shown.cases[0].family),
        (&s2, f2)
    );
    assert_eq!(bed.rows_in(&kinds::FAMILY), 2);

    // A source derived from a fresh source accepted earlier in the same batch inherits its family.
    let parent = note(&mut bed.vault, "parent fresh source", home());
    let derived_id: Id = bed.vault.owner(
        Name::new("bench.derive"),
        &(parent.clone(), "derived child source".to_owned()),
        home(),
    );
    let child = record_key(RecordId(derived_id));
    let conflict = refused(bed.vault.owner_answer(
        verbs::CASES_AUTHOR,
        &AuthorArgs {
            thing: bed.thing.clone(),
            purpose: CasePurpose::Development,
            cases: vec![
                CaseDraft {
                    source: parent,
                    family: fam(b"parent-fam"),
                    label: None,
                },
                CaseDraft {
                    source: child,
                    family: fam(b"child-other-fam"),
                    label: None,
                },
            ],
        },
        home(),
    ));
    assert_eq!(
        conflict.word,
        pack_experiment_loop::words::SOURCE_HAS_ANOTHER_FAMILY,
        "{conflict}"
    );
    assert_eq!(bed.rows_in(&kinds::FAMILY), 2);
}
