//! Candidate order, early pruning and confirmation through the same vault as the campaign gate.

use crate::set_up::*;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::live_give_up::INCONCLUSIVE_GIVE_UP_PASSES;
use pack_experiment_loop::{keys, verbs};

#[test]
fn experiment_campaign_uses_parent_selection_and_live_give_up() {
    let mut bed = bed();
    owner_sets(&mut bed.vault, keys::PASS_MAX_STEPS, 1);
    bed.cohort(CasePurpose::HeldOut, "one serving", 1);
    let mut axes = quality();
    axes.push(GoalAxis {
        name: SPEED.into(),
        kind: AxisKind::Cost,
        from: AxisFrom::Run,
    });
    let opened: CampaignState = bed
        .vault
        .owner(verbs::OPEN, &bed.open_args(axes, None), home());
    let campaign = opened.campaign;
    let of = CampaignRef { campaign };
    let (dev, cases) = bed.cohort(CasePurpose::Development, "search", 2);
    bed.teaches(INCUMBENT, &cases, false, 0);
    // The older perfect answer is strictly dominated. The other two trade speed for quality.
    let slow = bed.fork(campaign, INCUMBENT, "slow");
    let accurate = bed.fork(campaign, INCUMBENT, "accurate");
    let fast = bed.fork(campaign, INCUMBENT, "fast");
    bed.teaches(slow.hash, &cases, true, 250_000);
    bed.teaches(accurate.hash, &cases, true, 500_000);
    bed.teaches(fast.hash, &cases[..1], true, MILLION);
    bed.teaches(fast.hash, &cases[1..], false, MILLION);
    for candidate in [slow, accurate, fast] {
        bed.measured_and_ready(candidate, dev);
    }
    let first: Selection = bed.vault.owner(verbs::SELECT, &of, home());
    assert_eq!(first.candidates[0].hash, accurate.hash);

    // A successful child adds evidence to the accurate branch. UCB now explores the less
    // sampled frontier branch, even though the equally unexplored slow one passes more cases.
    let child = bed.fork(campaign, accurate.hash, "another accurate answer");
    bed.teaches(child.hash, &cases, true, 100_000);
    let _: Measured = bed.vault.owner(
        verbs::MEASURE,
        &ScoreArgs {
            candidate: child,
            cohort: dev,
        },
        home(),
    );
    let next: Selection = bed.vault.owner(verbs::SELECT, &of, home());
    assert_eq!(next.candidates[0].hash, fast.hash);
    let pass: Advanced = bed.vault.owner(verbs::ADVANCE, &AdvanceArgs {}, home());
    assert_eq!((pass.confirmed, pass.owed), (1, 2));
    assert_eq!(bed.verdicts(fast).len(), 1);

    let lost = bed.fork(campaign, INCUMBENT, "always wrong and slower");
    let (cohort, cases) = bed.cohort(CasePurpose::Development, "lost", 8);
    bed.teaches(INCUMBENT, &cases, true, MILLION);
    bed.teaches(lost.hash, &cases, false, 0);
    let measured: Measured = bed.vault.owner(
        verbs::MEASURE,
        &ScoreArgs {
            candidate: lost,
            cohort,
        },
        home(),
    );
    assert_eq!(measured.cases, INCONCLUSIVE_GIVE_UP_PASSES);
    assert!(measured.cases < cases.len() as u32);
    assert_eq!(
        bed.source_reads(&[INCUMBENT, lost.hash], &cases),
        2 * u64::from(measured.cases)
    );
    let selection: Selection = bed.vault.owner(verbs::SELECT, &of, home());
    let kept = selection
        .candidates
        .iter()
        .find(|c| c.hash == lost.hash)
        .unwrap();
    assert_eq!(
        (kept.state, kept.reason),
        (CandidateStateWord::Pruned, Some(MarkReason::Lost))
    );
    let undone: CandidateState = bed.vault.owner(verbs::READY, &lost, home());
    assert_eq!(
        undone.state,
        CandidateStateWord::Made,
        "a partial measure cannot qualify"
    );
}

#[test]
fn experiment_scoring_verdict_uses_paired_estimate_intervals() {
    let mut bed = bed();
    let campaign = bed.open();
    let (dev, _) = bed.cohort(CasePurpose::Development, "development", 1);
    let (cohort, cases) = bed.cohort(CasePurpose::Reference, "paired", 10);
    let steady = bed.fork(campaign, INCUMBENT, "steady");
    let noisy = bed.fork(campaign, INCUMBENT, "noisy");
    // Identical arm averages, even identical marginal distributions. Four gains and no losses
    // put the paired interval above zero; six gains and two losses leave zero inside it.
    bed.passes(INCUMBENT, &cases[..4]);
    bed.passes(steady.hash, &cases[..8]);
    bed.passes(noisy.hash, &cases[2..]);
    for (candidate, expected) in [(steady, VerdictWord::Better), (noisy, VerdictWord::Unknown)] {
        bed.measured_and_ready(candidate, dev);
        let args = ScoreArgs { candidate, cohort };
        owner_confirming(&mut bed.vault, verbs::EXPOSE, &args, home());
        let confirmed: Confirmed = bed.vault.owner(verbs::CONFIRM, &args, home());
        assert_eq!(confirmed.word, expected);
        let shown = &bed.verdicts(candidate)[0];
        let axis = &shown.axes[0];
        assert_eq!(
            (axis.before, axis.after, shown.word),
            (400_000, 800_000, expected)
        );
    }
}
