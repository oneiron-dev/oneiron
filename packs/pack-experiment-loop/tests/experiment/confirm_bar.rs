//! A campaign's confirmation bar (`experiment.confirm.min_families`) is pinned at `experiment.open`
//! and exposed on `experiment.select`: changing the Setting afterwards does not move the goalposts
//! for an already-opened campaign, while any campaign opened afterwards pins the new number.

use crate::set_up::*;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::verbs;

#[test]
fn lowering_confirm_min_families_after_open_does_not_lower_open_campaigns_bar_and_select_reports_pinned_bar()
 {
    let mut bed = bed();
    // Opened under the default confirmation bar (10 families).
    let open_args = bed.open_args(quality(), None);
    let opened: CampaignState = bed.vault.owner(verbs::OPEN, &open_args, home());
    let campaign = opened.campaign;

    // Lower the live Setting afterwards to 2 families.
    few_families_suffice(&mut bed, 2);

    // An idempotent `experiment.open` after lowering the Setting keeps the original pinned bar.
    let reopened: CampaignState = bed.vault.owner(verbs::OPEN, &open_args, home());
    assert_eq!(reopened.campaign, campaign);

    // Both the Owner and another authorized campaign reader observe the pinned bar (10), not 2.
    let owner_seen: Selection = bed
        .vault
        .owner(verbs::SELECT, &CampaignRef { campaign }, home());
    assert_eq!(owner_seen.confirm_min_families, Some(10));
    let reader = bed.vault.let_in("Reader", Some(home()));
    let reader_seen: Selection = bed.vault.done_by(
        Some(reader.key),
        verbs::SELECT,
        &CampaignRef { campaign },
        home(),
    );
    assert_eq!(reader_seen.confirm_min_families, Some(10));

    // A candidate passing 2 families (meets lowered M = 2, fails pinned N = 10) gets Unknown.
    let candidate = bed.fork(campaign, INCUMBENT, "passes two families");
    let (development, dev_cases) = bed.cohort(CasePurpose::Development, "dev pin", 2);
    let (small_held_out, small_cases) = bed.cohort(CasePurpose::HeldOut, "held small", 2);
    bed.passes(candidate.hash, &dev_cases);
    bed.passes(candidate.hash, &small_cases);
    bed.measured_and_ready(candidate, development);

    let small_serving = ScoreArgs {
        candidate,
        cohort: small_held_out,
    };
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &small_serving, home());
    let small_verdict: Confirmed = bed.vault.owner(verbs::CONFIRM, &small_serving, home());
    assert_eq!(small_verdict.word, VerdictWord::Unknown);

    // On a newer held-out cohort meeting the pinned bar of 10 families, the verdict is Better.
    let (full_held_out, full_cases) = bed.cohort(CasePurpose::HeldOut, "held full", 10);
    bed.passes(candidate.hash, &full_cases);
    let full_serving = ScoreArgs {
        candidate,
        cohort: full_held_out,
    };
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &full_serving, home());
    let full_verdict: Confirmed = bed.vault.owner(verbs::CONFIRM, &full_serving, home());
    assert_eq!(full_verdict.word, VerdictWord::Better);
}

#[test]
fn campaign_opened_after_changing_confirm_min_families_pins_and_is_judged_at_new_bar() {
    let mut bed = bed();
    // Open campaign 1 while the Setting is a custom N = 5.
    few_families_suffice(&mut bed, 5);
    let campaign_one = bed.open();

    // Lower the Setting to M = 2 afterwards.
    few_families_suffice(&mut bed, 2);

    // Campaign 1 stays pinned at 5 and judges a 3-family cohort (3 >= 2, 3 < 5) as Unknown.
    let selected_one: Selection = bed.vault.owner(
        verbs::SELECT,
        &CampaignRef {
            campaign: campaign_one,
        },
        home(),
    );
    assert_eq!(selected_one.confirm_min_families, Some(5));
    let candidate_one = bed.fork(campaign_one, INCUMBENT, "passes three");
    let (development, dev_cases) = bed.cohort(CasePurpose::Development, "dev custom", 2);
    let (three_held_out, three_cases) = bed.cohort(CasePurpose::HeldOut, "held three", 3);
    bed.passes(candidate_one.hash, &dev_cases);
    bed.passes(candidate_one.hash, &three_cases);
    bed.measured_and_ready(candidate_one, development);
    let serving_one = ScoreArgs {
        candidate: candidate_one,
        cohort: three_held_out,
    };
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &serving_one, home());
    let verdict_one: Confirmed = bed.vault.owner(verbs::CONFIRM, &serving_one, home());
    assert_eq!(verdict_one.word, VerdictWord::Unknown);

    // Open campaign 2 AFTER lowering the Setting to 2: its Selection reports 2 and 2 families win.
    let second_goal = note(
        &mut bed.vault,
        "the second goal: answer well at bar 2",
        home(),
    );
    let open_two = OpenArgs {
        goal: second_goal,
        ..bed.open_args(quality(), None)
    };
    let campaign_two = bed
        .vault
        .owner::<_, CampaignState>(verbs::OPEN, &open_two, home())
        .campaign;
    let selected_two: Selection = bed.vault.owner(
        verbs::SELECT,
        &CampaignRef {
            campaign: campaign_two,
        },
        home(),
    );
    assert_eq!(selected_two.confirm_min_families, Some(2));

    let candidate_two = bed.fork(campaign_two, INCUMBENT, "passes two");
    let (two_held_out, two_cases) = bed.cohort(CasePurpose::HeldOut, "held two", 2);
    bed.passes(candidate_two.hash, &dev_cases);
    bed.passes(candidate_two.hash, &two_cases);
    bed.measured_and_ready(candidate_two, development);
    let serving_two = ScoreArgs {
        candidate: candidate_two,
        cohort: two_held_out,
    };
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &serving_two, home());
    let verdict_two: Confirmed = bed.vault.owner(verbs::CONFIRM, &serving_two, home());
    assert_eq!(verdict_two.word, VerdictWord::Better);

    // Raising the Setting afterwards does not move campaign 2's pinned bar either.
    few_families_suffice(&mut bed, 10);
    let selected_two_after: Selection = bed.vault.owner(
        verbs::SELECT,
        &CampaignRef {
            campaign: campaign_two,
        },
        home(),
    );
    assert_eq!(selected_two_after.confirm_min_families, Some(2));
    let candidate_three = bed.fork(campaign_two, INCUMBENT, "passes two after raise");
    let (two_more, two_more_cases) = bed.cohort(CasePurpose::HeldOut, "held two more", 2);
    bed.passes(candidate_three.hash, &dev_cases);
    bed.passes(candidate_three.hash, &two_more_cases);
    bed.measured_and_ready(candidate_three, development);
    let serving_three = ScoreArgs {
        candidate: candidate_three,
        cohort: two_more,
    };
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &serving_three, home());
    let verdict_three: Confirmed = bed.vault.owner(verbs::CONFIRM, &serving_three, home());
    assert_eq!(verdict_three.word, VerdictWord::Better);
}
