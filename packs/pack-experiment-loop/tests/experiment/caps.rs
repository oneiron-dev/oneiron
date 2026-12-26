//! The caps nobody set: a call takes any number of cases and a firing of the job every step it finds, until the
//! Owner sets a number.

use crate::set_up::*;
use core_pack_api::base::fingerprint::Id;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::{keys, verbs};
use proofs_host::refused;

#[test]
fn no_filler_campaign_with_max_declared_axes_is_accepted_with_synthetic_honesty_floor() {
    use pack_experiment_loop::goal_vector::GOAL_AXES_MAX;
    use pack_experiment_loop::words::GOAL_AXES_INVALID;

    let mut bed = bed();
    let mut axes: Vec<_> = (1..GOAL_AXES_MAX)
        .map(|n| GoalAxis {
            name: format!("cost_{n}"),
            kind: AxisKind::Cost,
            from: AxisFrom::Run,
        })
        .collect();
    axes.extend(quality());
    let mut args = bed.open_args(axes, None);
    let opened: CampaignState = bed.vault.owner(verbs::OPEN, &args, home());
    assert_eq!(opened.state, CampaignStateWord::Running);

    args.axes.push(GoalAxis {
        name: "extra".into(),
        kind: AxisKind::Cost,
        from: AxisFrom::Run,
    });
    let over = refused(bed.vault.owner_answer(verbs::OPEN, &args, home()));
    assert_eq!(over.word, GOAL_AXES_INVALID);
    assert!(over.why.contains("GOAL_AXES_MAX"));

    args.axes.pop();
    args.axes[0].name = args.axes[1].name.clone();
    let duplicate = refused(bed.vault.owner_answer(verbs::OPEN, &args, home()));
    assert_eq!(duplicate.word, GOAL_AXES_INVALID);
}

#[test]
fn a_cohort_of_257_cases_has_257_distinct_families() {
    let mut bed = bed();
    let (cohort, _) = bed.cohort(CasePurpose::Development, "families", 257);
    let shown = bed.cohort_shown(cohort);
    let families: std::collections::BTreeSet<_> =
        shown.cases.iter().map(|case| case.family).collect();
    assert_eq!(families.len(), 257);
}

#[test]
fn one_call_takes_any_number_of_cases_until_the_owner_sets_one() {
    let mut bed = bed();
    // One more than the old cap of a call.
    let (cohort, _) = bed.cohort(CasePurpose::Development, "many", 257);
    assert_eq!(bed.cohort_shown(cohort).state.cases, 257);

    owner_sets(&mut bed.vault, keys::CASES_AUTHORING_MAX_CANDIDATES, 2);
    let source = bed.thing.clone();
    let case = CaseDraft {
        family: cohort,
        label: Some(label_of(&source)),
        source,
    };
    let three = AuthorArgs {
        thing: bed.thing.clone(),
        purpose: CasePurpose::Development,
        cases: vec![case; 3],
    };
    let over = refused(bed.vault.owner_answer(verbs::CASES_AUTHOR, &three, home()));
    assert_eq!(over.word.as_str(), "experiment.too_many_cases", "{over}");
}

/// A bed whose sealed cohort outlasts every serving here, and its development cohort.
fn bed_for_many() -> (Bed, Id) {
    let mut bed = bed();
    owner_sets(&mut bed.vault, keys::COHORT_RETIRE_AFTER, 100);
    let (development, _) = bed.cohort(CasePurpose::Development, "dev", 1);
    bed.cohort(CasePurpose::HeldOut, "held", 1);
    (bed, development)
}

/// How many of these new candidates, each a campaign and a change, are served once the job fired.
fn served(bed: &mut Bed, development: Id, of: &[(Id, String)]) -> usize {
    let candidates: Vec<CandidateRef> = of
        .iter()
        .map(|(campaign, change)| {
            let candidate = bed.fork(*campaign, INCUMBENT, change);
            bed.measured_and_ready(candidate, development);
            candidate
        })
        .collect();
    bed.vault.tick_after(HOUR_MS);
    let served = |candidate: &&CandidateRef| !bed.verdicts(**candidate).is_empty();
    candidates.iter().filter(served).count()
}

#[test]
fn one_firing_serves_every_ready_candidate_until_the_owner_sets_a_number() {
    let (mut bed, development) = bed_for_many();
    let campaign = bed.open();
    let of = |changes: std::ops::Range<usize>| -> Vec<(Id, String)> {
        changes.map(|n| (campaign, format!("change {n}"))).collect()
    };
    // One more than the old cap of a pass.
    assert_eq!(served(&mut bed, development, &of(0..17)), 17);

    // One step a pass: one that hears the new candidates, and the job's own. The rest stays owed.
    owner_sets(&mut bed.vault, keys::PASS_MAX_STEPS, 1);
    let some = served(&mut bed, development, &of(17..22));
    assert!((1..5).contains(&some), "{some} of 5");
}

#[test]
fn one_firing_works_in_every_campaign_until_the_owner_sets_a_number() {
    let (mut bed, development) = bed_for_many();
    // One more than the old cap of a pass, each on a goal of its own.
    let campaigns: Vec<Id> = (0..33)
        .map(|n| {
            bed.goal = note(&mut bed.vault, &format!("goal {n}"), home());
            bed.open()
        })
        .collect();
    let of = |change: &str, count: usize| -> Vec<(Id, String)> {
        let some = campaigns[..count].iter();
        some.map(|campaign| (*campaign, change.to_owned()))
            .collect()
    };
    assert_eq!(served(&mut bed, development, &of("first", 33)), 33);

    // One campaign a pass, as above. The rest stays owed.
    owner_sets(&mut bed.vault, keys::PASS_MAX_ROOTS, 1);
    let some = served(&mut bed, development, &of("second", 5));
    assert!((1..5).contains(&some), "{some} of 5");
}
