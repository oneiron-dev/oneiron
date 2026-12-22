//! What the second reading of the first build asked for: one test for each fault it found, named as the rule the
//! mend keeps. Each was run red before its mend.

use crate::set_up::*;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::{verbs};

// ---------------------------------------------------------------------------------------------
// A. The wall
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// B. The seal of the held-out cases
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// C. The score is bound to what ran
// ---------------------------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------------------------
// E. The goal's pin is the goal's
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// F. The job's walk
// ---------------------------------------------------------------------------------------------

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
    // Lowering the Setting after open does not move this campaign's bar, and the older cohort
    // never served it: the job does not go back to it.
    few_families_suffice(&mut bed, 2);
    bed.vault.tick_after(HOUR_MS);
    assert_eq!((bed.verdicts(candidate).len(), bed.cohort_shown(older).state.servings), (1, 0), "an older cohort is no retry of an unknown verdict");
    // A cohort cut after it with the 10 families this campaign opened under is.
    bed.vault.tick_after(1_000);
    let (newer, newer_cases) = bed.cohort(CasePurpose::HeldOut, "newer", 10);
    bed.passes(candidate.hash, &newer_cases);
    bed.vault.tick_after(HOUR_MS);
    let verdicts: Vec<_> = bed.verdicts(candidate).iter().map(|verdict| (verdict.cohort, verdict.word)).collect();
    assert_eq!((verdicts, bed.cohort_shown(older).state.servings), (vec![(middle, VerdictWord::Unknown), (newer, VerdictWord::Better)], 0));
}

// ---------------------------------------------------------------------------------------------
// G. A call that may be held names the rows its request is made from
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// H. Lines below the heavy ones
// ---------------------------------------------------------------------------------------------
