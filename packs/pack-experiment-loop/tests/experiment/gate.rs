//! The sentences of the pack's gate (the brief's section 6), one test each, named as the sentence.

use crate::set_up::*;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::{kinds, verbs};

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
    assert_eq!((verdict.cases, verdict.families, verdict.cohort, verdict.axes), (2, 2, held_out, vec![AxisMeasured { name: QUALITY.into(), kind: AxisKind::Primary, before: MILLION / 2, after: MILLION }]));
    assert_eq!(bed.rows_in(&kinds::VERDICT), 1, "one verdict row");
}
