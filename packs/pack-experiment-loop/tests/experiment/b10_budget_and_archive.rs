use crate::set_up::*;
use core_pack_api::rows::memory::{RecordId, record_key};
use pack_experiment_loop::forms::*;
use pack_experiment_loop::output_archive::{ArchiveRefusal::*, CoverageFloor, OutputArchive};
use pack_experiment_loop::{verbs, words};
use proofs_host::models::id;
use proofs_test_client::forms::{ArchiveArgs, ArchiveOutput, PutArgs, PutOutput};
use proptest::prelude::*;

#[test]
fn b10_experiment_budget_halts_exploration_at_share_while_allowing_confirm_up_to_ceiling() {
    for cap in [3, 4] {
        let mut bed = bed();
        few_families_suffice(&mut bed, 2);
        let campaign = bed.open();
        let of = CampaignRef { campaign };
        let lease = |max_units, exploration_units| BudgetSetArgs { campaign, max_units, exploration_units };
        let spent = |bed: &mut Bed, total, exploration| {
            let shown: BudgetShown = bed.vault.owner(verbs::BUDGET_GET, &of, home());
            let state = shown.budget.unwrap();
            assert_eq!((state.total_spent, state.exploration_spent), (total, exploration));
        };
        let invalid = |bed: &mut Bed, args: BudgetSetArgs| {
            denied(&mut bed.vault, verbs::BUDGET_SET, &args, words::BUDGET_INVALID);
        };
        invalid(&mut bed, lease(0, 0));
        invalid(&mut bed, lease(2, 3));
        let shown: BudgetShown = bed.vault.owner(verbs::BUDGET_GET, &of, home());
        assert_eq!(shown.budget, None);
        let start: BudgetState = bed.vault.owner(verbs::BUDGET_SET, &lease(cap, 2), home());
        assert_eq!((start.total_spent, start.exploration_spent), (0, 0));

        let candidate = bed.fork(campaign, INCUMBENT, "explore");
        assert_eq!(bed.fork(campaign, INCUMBENT, "explore"), candidate);
        spent(&mut bed, 1, 1);
        let (cohort, cases) = bed.cohort(CasePurpose::Development, "practice", 2);
        bed.passes(candidate.hash, &cases);
        bed.measured_and_ready(candidate, cohort);
        spent(&mut bed, 2, 2);
        invalid(&mut bed, lease(cap, 1));

        let fork = ForkArgs { campaign, parent: candidate.hash, change: Some(change_row("another change")) };
        let why = denied(&mut bed.vault, verbs::FORK, &fork, words::EXPLORATION_BUDGET_EXHAUSTED);
        assert!(why.contains("exploration_spent") && why.contains("exploration_units"));
        let measure = ScoreArgs { candidate, cohort };
        denied(&mut bed.vault, verbs::MEASURE, &measure, words::EXPLORATION_BUDGET_EXHAUSTED);

        let mut done: Vec<(ScoreArgs, Confirmed)> = vec![];
        for total in 3..=cap {
            let (cohort, cases) = bed.cohort(CasePurpose::HeldOut, &format!("held {total}"), 2);
            bed.passes(candidate.hash, &cases);
            let args = ScoreArgs { candidate, cohort };
            let verdict = expose_and_confirm(&mut bed.vault, args);
            assert!(done.iter().all(|(_, seen)| seen.verdict != verdict.verdict));
            spent(&mut bed, total, 2);
            done.push((args, verdict));
        }
        for (args, verdict) in done {
            let replayed: Confirmed = bed.vault.owner(verbs::CONFIRM, &args, home());
            assert_eq!(replayed, verdict);
            spent(&mut bed, cap, 2);
        }
        let weave = WeaveArgs { campaign, parents: [INCUMBENT, candidate.hash], change: Some(change_row("combine")) };
        denied(&mut bed.vault, verbs::WEAVE, &weave, words::EXPLORATION_BUDGET_EXHAUSTED);

        let (cohort, _) = bed.cohort(CasePurpose::HeldOut, "next serving", 1);
        let next = ScoreArgs { candidate, cohort };
        owner_confirming(&mut bed.vault, verbs::EXPOSE, &next, home());
        let why = denied(&mut bed.vault, verbs::CONFIRM, &next, words::BUDGET_EXHAUSTED);
        assert!(why.contains("total_spent") && why.contains("max_units"));
        spent(&mut bed, cap, 2);
        invalid(&mut bed, lease(cap - 1, 2));
        let revised: BudgetState = bed.vault.owner(verbs::BUDGET_SET, &lease(cap, cap), home());
        assert_eq!((revised.total_spent, revised.exploration_spent), (cap, 2));
        denied(&mut bed.vault, verbs::FORK, &fork, words::BUDGET_EXHAUSTED);
    }
}

#[test]
fn b10_experiment_changed_goal_closes_campaign_on_advance() {
    let mut bed = bed();
    bed.goal = write_goal(&mut bed.vault, "Answer accurately");
    let campaign = bed.open();
    assert_eq!(write_goal(&mut bed.vault, "Answer accurately and briefly"), bed.goal);
    let advanced: Advanced = bed.vault.owner(verbs::ADVANCE, &AdvanceArgs {}, home());
    assert_eq!((advanced.confirmed, advanced.owed), (0, 0));
    let shown: Selection = bed.vault.owner(verbs::SELECT, &CampaignRef { campaign }, home());
    assert_eq!(shown.campaign.state, CampaignStateWord::Closed);
    let fork = ForkArgs { campaign, parent: INCUMBENT, change: Some(change_row("after the goal moved")) };
    denied(&mut bed.vault, verbs::FORK, &fork, words::CAMPAIGN_CLOSED);
    let mut replacement = bed.open_args(quality());
    replacement.replaces = Some(campaign);
    let opened: CampaignState = bed.vault.owner(verbs::OPEN, &replacement, home());
    assert_ne!(opened.campaign, campaign);
    assert_eq!(opened.state, CampaignStateWord::Running);
}

#[test]
fn b10_experiment_advance_skips_campaign_with_unshown_goal_without_aborting_healthy() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let ephemeral: PutOutput =
        bed.vault.owner(proofs_test_client::verbs::PUT, &PutArgs { text: "ephemeral goal".into() }, home());
    let mut args = bed.open_args(quality());
    args.goal = record_key(RecordId(ephemeral.note));
    let stalled: CampaignState = bed.vault.owner(verbs::OPEN, &args, home());

    let healthy = bed.ready_candidate("healthy campaign");
    let _: ArchiveOutput =
        bed.vault.owner(proofs_test_client::verbs::ARCHIVE, &ArchiveArgs { note: ephemeral.note }, home());

    let advanced: Advanced = bed.vault.owner(verbs::ADVANCE, &AdvanceArgs {}, home());
    assert_eq!((advanced.campaigns, advanced.confirmed, advanced.owed), (1, 1, 0));
    assert_eq!(bed.verdicts(healthy.candidate).len(), 1);
    let shown: Selection = bed.vault.owner(verbs::SELECT, &CampaignRef { campaign: stalled.campaign }, home());
    assert_eq!(shown.campaign.state, CampaignStateWord::Running);
}

fn axes() -> ArchiveDescriptor {
    let axis = |name: &str, a: &str, b: &str| ArchiveAxis { name: name.into(), bins: vec![a.into(), b.into()] };
    ArchiveDescriptor::Axes { axes: vec![axis("style", "formal", "plain"), axis("length", "brief", "long")] }
}

fn receipts(n: u8, style: &str, length: &str, quality: f64) -> (Placement, Score) {
    let output = OutputRef { entity: [7; 16], revision: n.to_string() };
    let cell = ArchiveCell::Axes { bins: vec![style.into(), length.into()] };
    let placement = Placement { output: output.clone(), cell, receipt: [n; 16], pin_version: "v1".into() };
    let score = Score { output, quality, receipt: [n + 10; 16], pin_version: "v1".into() };
    (placement, score)
}

#[test]
fn archive_requires_pinned_receipts_and_retains_the_best_per_cell_after_close() {
    let mut bed = bed();
    let campaign = bed.open();
    let v = &mut bed.vault;
    let of = CampaignRef { campaign };
    denied(v, verbs::ARCHIVE_READ, &CampaignRef { campaign: id("missing") }, words::NO_SUCH_CAMPAIGN);
    denied(v, verbs::ARCHIVE_READ, &of, words::ARCHIVE_NOT_CONFIGURED);
    let spec = ArchiveConfigureArgs { campaign, pin_version: "v1".into(), descriptor: axes() };
    for invalid in [
        ArchiveConfigureArgs { descriptor: ArchiveDescriptor::Axes { axes: vec![] }, ..spec.clone() },
        ArchiveConfigureArgs { pin_version: " ".into(), ..spec.clone() },
    ] {
        denied(v, verbs::ARCHIVE_CONFIGURE, &invalid, words::ARCHIVE_INVALID);
    }
    let entry = |n, style: &str, quality| {
        let (placement, score) = receipts(n, style, "brief", quality);
        ArchiveRecordArgs { campaign, placement, score }
    };
    let first = entry(1, "plain", 0.5);
    denied(v, verbs::ARCHIVE_RECORD, &first, words::ARCHIVE_NOT_CONFIGURED);
    for _ in 0..2 {
        let bound: ArchiveConfigured = v.owner(verbs::ARCHIVE_CONFIGURE, &spec, home());
        assert_eq!((bound.campaign, bound.pin_version.as_str()), (campaign, "v1"));
    }
    let other = ArchiveConfigureArgs { pin_version: "v2".into(), ..spec };
    denied(v, verbs::ARCHIVE_CONFIGURE, &other, words::CAMPAIGN_PINNED_OTHERWISE);
    let mut wrong_pin = first.clone();
    wrong_pin.score.pin_version = "v2".into();
    let mut wrong_output = first.clone();
    wrong_output.placement.output.revision = "different".into();
    for invalid in [wrong_pin, wrong_output, entry(1, "unknown", 0.5), entry(1, "plain", 1.1)] {
        denied(v, verbs::ARCHIVE_RECORD, &invalid, words::ARCHIVE_INVALID);
    }
    let plain = entry(2, "plain", 0.875);
    let formal = entry(3, "formal", 0.75);
    for (args, counts) in [(&first, (1, 1)), (&plain, (2, 1)), (&formal, (3, 2)), (&first, (3, 2))] {
        let recorded: ArchiveRecorded = v.owner(verbs::ARCHIVE_RECORD, args, home());
        assert_eq!(recorded.cell, args.placement.cell);
        assert_eq!((recorded.outputs, recorded.occupied_cells), counts);
    }
    denied(v, verbs::ARCHIVE_RECORD, &entry(1, "plain", 1.0), words::ARCHIVE_INVALID);
    let view: ArchiveView = v.owner(verbs::ARCHIVE_READ, &of, home());
    assert_eq!((view.campaign, view.pin_version.as_str()), (campaign, "v1"));
    assert_eq!((view.outputs, view.occupied_cells, view.best.len()), (3, 2, 2));
    assert!(view.needs_axes_reproposal);
    for expected in [plain, formal] {
        let best = view.best.iter().find(|w| w.cell == expected.placement.cell).unwrap();
        assert_eq!(best.output, expected.score.output);
        assert_eq!(best.quality, expected.score.quality);
    }
    let closed: CampaignState = v.owner(verbs::CLOSE, &of, home());
    assert_eq!(closed.state, CampaignStateWord::Closed);
    let archived: ArchiveView = v.owner(verbs::ARCHIVE_READ, &of, home());
    assert_eq!(archived, view);
}

#[test]
fn archive_rebuild_rejects_unjoined_receipts_and_a_lost_cell_even_when_the_total_stays_equal() {
    let [(a, sa), (b, sb), (c, sc)] =
        [receipts(1, "formal", "brief", 0.4), receipts(2, "plain", "brief", 0.6), receipts(3, "plain", "long", 0.9)];
    let rebuild = |p: &[Placement], s: &[Score]| OutputArchive::rebuild("v1", &axes(), p, s);
    let conflict = Placement { cell: c.cell.clone(), ..a.clone() };
    assert_eq!(rebuild(&[a.clone(), conflict], &[sa.clone()]), Err(ConflictingReceipts));
    assert_eq!(rebuild(&[a.clone()], &[]), Err(UnjoinedReceipt));
    let (invalid, score) = receipts(1, "formal", "missing", 0.5);
    assert_eq!(OutputArchive::rebuild("v2", &axes(), &[invalid.clone()], &[score.clone()]), Err(ReceiptNotOfPin));
    assert_eq!(rebuild(&[invalid], &[score]), Err(CellNotOfDescriptor));
    assert_eq!(rebuild(&[a.clone()], &[Score { quality: 1.5, ..sa.clone() }]), Err(ReceiptNotOfPin));
    let lost = a.cell.clone();
    let before = [a.output.clone(), b.output.clone()];
    let after = [b.output.clone(), c.output.clone()];
    let archive = rebuild(&[a, b, c], &[sa, sb, sc]).unwrap();
    let floor = CoverageFloor::project(&archive, &before, &after, false).unwrap();
    assert!(!floor.preserves_coverage());
    assert_eq!(floor.lost_cells().collect::<Vec<_>>(), [&lost]);
    assert_eq!(floor.axis_score().after, 0.0);
    assert_eq!(CoverageFloor::project(&archive, &[], &before[..1], false), Err(IncumbentCoverageUnknown));
    assert_eq!(CoverageFloor::project(&archive, &before[..1], &after[..1], true), Err(ConflictingArmCoverage));
    assert_eq!(archive.coverage(&[before[0].clone(), before[0].clone()]), Err(DuplicateOutput));
}

proptest! {
    #[test]
    fn every_output_remains_evidence_and_only_a_strict_majority_reopens_axes(
        plain in 1u8..16, formal in 1u8..16, quality in 1u16..=1000, reverse in any::<bool>(),
    ) {
        let (placements, mut scores): (Vec<_>, Vec<_>) = (1..=plain + formal).map(|n| {
            let style = if n <= plain { "plain" } else { "formal" };
            let q = f64::from(if reverse { 32 - n } else { n }) * f64::from(quality) / 32_000.0;
            receipts(n, style, "brief", q)
        }).unzip();
        scores.reverse();
        let archive = OutputArchive::rebuild("v1", &axes(), &placements, &scores).unwrap();
        for placement in &placements {
            prop_assert_eq!(&archive.output(&placement.output).unwrap().placement, placement);
        }
        let winners: Vec<_> = archive.best_of_each_cell().map(|entry| &entry.score.output).collect();
        let last = placements.len() - 1;
        let split = usize::from(plain);
        let best = if reverse { [split, 0] } else { [last, split - 1] };
        prop_assert_eq!(winners, best.map(|n| &placements[n].output).to_vec());
        prop_assert_eq!(archive.needs_axes_reproposal(), plain != formal);
    }
}

#[test]
fn nearest_centre_uses_the_first_tie_and_rejects_wrong_models_and_signed_zero_duplicates() {
    let clusters = |centers| ArchiveDescriptor::EmbeddingClusters { model_revision: "m@1".into(), centers };
    assert_eq!(clusters(vec![vec![1.0, 0.0], vec![1.0, -0.0]]).validate(), Err(ClustersInvalid));
    let two = clusters(vec![vec![0.0], vec![2.0]]);
    for (x, index) in [(1.0, 0), (1.6, 1)] {
        assert_eq!(two.nearest_cluster("m@1", &[x]), Ok(ArchiveCell::Cluster { index }));
    }
    assert_eq!(two.nearest_cluster("m@2", &[1.0]), Err(EmbeddingMismatch));
    assert_eq!(axes().nearest_cluster("m@1", &[1.0]), Err(EmbeddingMismatch));
}
