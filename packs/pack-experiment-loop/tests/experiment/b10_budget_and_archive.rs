//! Campaign leases, goal pins and output niches through the Gate.

use crate::set_up::*;
use core_gate::core_body::part_a::memory::{PUT_ENTITY, PutEntityInput};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::{verbs, words};
use proofs_host::refused;
use proofs_test_client::forms::{ArchiveArgs, ArchiveOutput, PutArgs, PutOutput};

#[test]
fn b10_experiment_budget_halts_exploration_at_share_while_allowing_confirm_up_to_ceiling() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let campaign = bed.open();
    let of = CampaignRef { campaign };
    let lease = |max_units, exploration_units| BudgetSetArgs {
        campaign,
        max_units,
        exploration_units,
    };
    for invalid in [lease(0, 0), lease(2, 3)] {
        let err = refused(bed.vault.owner_answer(verbs::BUDGET_SET, &invalid, home()));
        assert_eq!(err.word, words::BUDGET_INVALID);
    }
    let shown: BudgetShown = bed.vault.owner(verbs::BUDGET_GET, &of, home());
    assert_eq!(shown.budget, None);
    let initial: BudgetState = bed.vault.owner(verbs::BUDGET_SET, &lease(3, 2), home());
    assert_eq!((initial.total_spent, initial.exploration_spent), (0, 0));

    let candidate = bed.fork(campaign, INCUMBENT, "explore");
    assert_eq!(bed.fork(campaign, INCUMBENT, "explore"), candidate);
    let shown: BudgetShown = bed.vault.owner(verbs::BUDGET_GET, &of, home());
    let spent = shown.budget.unwrap();
    assert_eq!((spent.total_spent, spent.exploration_spent), (1, 1));
    let (development, cases) = bed.cohort(CasePurpose::Development, "practice", 2);
    bed.passes(candidate.hash, &cases);
    bed.measured_and_ready(candidate, development);
    let shown: BudgetShown = bed.vault.owner(verbs::BUDGET_GET, &of, home());
    let spent = shown.budget.unwrap();
    assert_eq!((spent.total_spent, spent.exploration_spent), (2, 2));
    let err = refused(
        bed.vault
            .owner_answer(verbs::BUDGET_SET, &lease(3, 1), home()),
    );
    assert_eq!(err.word, words::BUDGET_INVALID);

    let fork = ForkArgs {
        campaign,
        parent: candidate.hash,
        change: Some(change_row("another change")),
    };
    let err = refused(bed.vault.owner_answer(verbs::FORK, &fork, home()));
    assert_eq!(err.word, words::EXPLORATION_BUDGET_EXHAUSTED);
    assert!(err.why.contains("exploration_spent") && err.why.contains("exploration_units"));
    let measure = ScoreArgs {
        candidate,
        cohort: development,
    };
    let err = refused(bed.vault.owner_answer(verbs::MEASURE, &measure, home()));
    assert_eq!(err.word, words::EXPLORATION_BUDGET_EXHAUSTED);

    let (cohort, cases) = bed.cohort(CasePurpose::HeldOut, "first serving", 2);
    bed.passes(candidate.hash, &cases);
    let serving = ScoreArgs { candidate, cohort };
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &serving, home());
    let confirmed: Confirmed = bed.vault.owner(verbs::CONFIRM, &serving, home());
    let shown: BudgetShown = bed.vault.owner(verbs::BUDGET_GET, &of, home());
    let spent = shown.budget.unwrap();
    assert_eq!((spent.total_spent, spent.exploration_spent), (3, 2));
    let replayed: Confirmed = bed.vault.owner(verbs::CONFIRM, &serving, home());
    assert_eq!(replayed, confirmed);
    let shown: BudgetShown = bed.vault.owner(verbs::BUDGET_GET, &of, home());
    let spent = shown.budget.unwrap();
    assert_eq!((spent.total_spent, spent.exploration_spent), (3, 2));
    let weave = WeaveArgs {
        campaign,
        parents: [INCUMBENT, candidate.hash],
        change: Some(change_row("combine")),
    };
    let err = refused(bed.vault.owner_answer(verbs::WEAVE, &weave, home()));
    assert_eq!(err.word, words::EXPLORATION_BUDGET_EXHAUSTED);

    let (cohort, _) = bed.cohort(CasePurpose::HeldOut, "next serving", 1);
    let next = ScoreArgs { candidate, cohort };
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &next, home());
    let err = refused(bed.vault.owner_answer(verbs::CONFIRM, &next, home()));
    assert_eq!(err.word, words::BUDGET_EXHAUSTED);
    assert!(err.why.contains("total_spent") && err.why.contains("max_units"));
    let err = refused(
        bed.vault
            .owner_answer(verbs::BUDGET_SET, &lease(2, 2), home()),
    );
    assert_eq!(err.word, words::BUDGET_INVALID);
    let revised: BudgetState = bed.vault.owner(verbs::BUDGET_SET, &lease(3, 3), home());
    assert_eq!((revised.total_spent, revised.exploration_spent), (3, 2));
    let err = refused(bed.vault.owner_answer(verbs::FORK, &fork, home()));
    assert_eq!(err.word, words::BUDGET_EXHAUSTED);
}

#[test]
fn b10_experiment_changed_goal_closes_campaign_on_advance() {
    let mut bed = bed();
    // A task is a Memory entity: writing the same origin revises the goal in
    // place without changing the key or the revision supplied by the caller.
    let mut goal = PutEntityInput {
        kind: pack_tasks::kinds::TASK,
        origin: b"campaign goal".to_vec(),
        label: "Answer accurately".into(),
        fields: Default::default(),
        level: level::PRIVATE,
        written_from: Vec::new(),
    };
    bed.goal = bed.vault.owner_at(PUT_ENTITY, &goal, home());
    let campaign = bed.open();
    goal.label = "Answer accurately and briefly".into();
    let revised: RowKey = bed.vault.owner_at(PUT_ENTITY, &goal, home());
    assert_eq!(revised, bed.goal);
    let advanced: Advanced = bed.vault.owner(verbs::ADVANCE, &AdvanceArgs {}, home());
    assert_eq!((advanced.confirmed, advanced.owed), (0, 0));
    let shown: Selection = bed
        .vault
        .owner(verbs::SELECT, &CampaignRef { campaign }, home());
    assert_eq!(shown.campaign.state, CampaignStateWord::Closed);
    let fork = ForkArgs {
        campaign,
        parent: INCUMBENT,
        change: Some(change_row("after the goal moved")),
    };
    let err = refused(bed.vault.owner_answer(verbs::FORK, &fork, home()));
    assert_eq!(err.word, words::CAMPAIGN_CLOSED);
    let mut replacement = bed.open_args(quality(), None);
    replacement.replaces = Some(campaign);
    let opened: CampaignState = bed.vault.owner(verbs::OPEN, &replacement, home());
    assert_ne!(opened.campaign, campaign);
    assert_eq!(opened.state, CampaignStateWord::Running);
}

#[test]
fn b10_experiment_niche_archive_configure_record_and_read_best_per_cell() {
    let mut bed = bed();
    let campaign = bed.open();
    let of = CampaignRef { campaign };
    let err = refused(bed.vault.owner_answer(verbs::ARCHIVE_READ, &of, home()));
    assert_eq!(err.word, words::ARCHIVE_NOT_CONFIGURED);
    let spec = ArchiveConfigureArgs {
        campaign,
        pin_version: "v1".into(),
        descriptor: ArchiveDescriptor::Axes {
            axes: vec![
                ArchiveAxis {
                    name: "style".into(),
                    bins: vec!["formal".into(), "plain".into()],
                },
                ArchiveAxis {
                    name: "length".into(),
                    bins: vec!["brief".into(), "long".into()],
                },
            ],
        },
    };
    for invalid in [
        ArchiveConfigureArgs {
            descriptor: ArchiveDescriptor::Axes { axes: vec![] },
            ..spec.clone()
        },
        ArchiveConfigureArgs {
            pin_version: " ".into(),
            ..spec.clone()
        },
    ] {
        let err = refused(
            bed.vault
                .owner_answer(verbs::ARCHIVE_CONFIGURE, &invalid, home()),
        );
        assert_eq!(err.word, words::ARCHIVE_INVALID);
    }
    let entry = |n: u8, style: &str, quality| {
        let output = OutputRef {
            entity: [7; 16],
            revision: n.to_string(),
        };
        ArchiveRecordArgs {
            campaign,
            placement: Placement {
                receipt: [n; 16],
                pin_version: spec.pin_version.clone(),
                output: output.clone(),
                cell: ArchiveCell::Axes {
                    bins: vec![style.into(), "brief".into()],
                },
            },
            score: Score {
                receipt: [n + 10; 16],
                pin_version: spec.pin_version.clone(),
                output,
                quality,
            },
        }
    };
    let first = entry(1, "plain", 0.5);
    let err = refused(
        bed.vault
            .owner_answer(verbs::ARCHIVE_RECORD, &first, home()),
    );
    assert_eq!(err.word, words::ARCHIVE_NOT_CONFIGURED);
    for _ in 0..2 {
        let configured: ArchiveConfigured =
            bed.vault.owner(verbs::ARCHIVE_CONFIGURE, &spec, home());
        assert_eq!(configured.pin_version, spec.pin_version);
    }
    let other = ArchiveConfigureArgs {
        pin_version: "v2".into(),
        ..spec.clone()
    };
    let err = refused(
        bed.vault
            .owner_answer(verbs::ARCHIVE_CONFIGURE, &other, home()),
    );
    assert_eq!(err.word, words::CAMPAIGN_PINNED_OTHERWISE);
    let mut wrong_pin = first.clone();
    wrong_pin.score.pin_version = "v2".into();
    let mut wrong_output = first.clone();
    wrong_output.placement.output.revision = "different".into();
    for invalid in [
        wrong_pin,
        wrong_output,
        entry(1, "unknown", 0.5),
        entry(1, "plain", 1.1),
    ] {
        let err = refused(
            bed.vault
                .owner_answer(verbs::ARCHIVE_RECORD, &invalid, home()),
        );
        assert_eq!(err.word, words::ARCHIVE_INVALID);
    }

    let plain = entry(2, "plain", 0.875);
    let formal = entry(3, "formal", 0.75);
    for (args, counts) in [
        (&first, (1, 1)),
        (&plain, (2, 1)),
        (&formal, (3, 2)),
        (&first, (3, 2)),
    ] {
        let recorded: ArchiveRecorded = bed.vault.owner(verbs::ARCHIVE_RECORD, args, home());
        assert_eq!(recorded.cell, args.placement.cell);
        assert_eq!((recorded.outputs, recorded.occupied_cells), counts);
    }
    let conflict = entry(1, "plain", 1.0);
    let err = refused(
        bed.vault
            .owner_answer(verbs::ARCHIVE_RECORD, &conflict, home()),
    );
    assert_eq!(err.word, words::ARCHIVE_INVALID);
    let view: ArchiveView = bed.vault.owner(verbs::ARCHIVE_READ, &of, home());
    assert_eq!(view.pin_version, spec.pin_version);
    assert_eq!((view.outputs, view.occupied_cells), (3, 2));
    assert!(view.needs_axes_reproposal);
    assert_eq!(view.best.len(), 2);
    for expected in [plain, formal] {
        let winner = view
            .best
            .iter()
            .find(|w| w.cell == expected.placement.cell)
            .unwrap();
        assert_eq!(winner.output, expected.score.output);
        assert_eq!(winner.quality, expected.score.quality);
    }
}

#[test]
fn b10_experiment_fix_hold_confirm_replay_at_ceiling_and_archive_unknown_campaign() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let campaign = bed.open();
    let of = CampaignRef { campaign };
    let initial: BudgetState = bed.vault.owner(
        verbs::BUDGET_SET,
        &BudgetSetArgs {
            campaign,
            max_units: 4,
            exploration_units: 2,
        },
        home(),
    );
    assert_eq!((initial.total_spent, initial.exploration_spent), (0, 0));

    let candidate = bed.fork(campaign, INCUMBENT, "explore");
    let (development, dev_cases) = bed.cohort(CasePurpose::Development, "dev", 2);
    bed.passes(candidate.hash, &dev_cases);
    bed.measured_and_ready(candidate, development);
    let shown: BudgetShown = bed.vault.owner(verbs::BUDGET_GET, &of, home());
    let spent = shown.budget.unwrap();
    assert_eq!((spent.total_spent, spent.exploration_spent), (2, 2));

    let (cohort1, cases1) = bed.cohort(CasePurpose::HeldOut, "held 1", 2);
    bed.passes(candidate.hash, &cases1);
    let serving1 = ScoreArgs {
        candidate,
        cohort: cohort1,
    };
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &serving1, home());
    let c1: Confirmed = bed.vault.owner(verbs::CONFIRM, &serving1, home());
    let shown: BudgetShown = bed.vault.owner(verbs::BUDGET_GET, &of, home());
    let spent = shown.budget.unwrap();
    assert_eq!((spent.total_spent, spent.exploration_spent), (3, 2));

    let (cohort2, cases2) = bed.cohort(CasePurpose::HeldOut, "held 2", 2);
    bed.passes(candidate.hash, &cases2);
    let serving2 = ScoreArgs {
        candidate,
        cohort: cohort2,
    };
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &serving2, home());
    let c2: Confirmed = bed.vault.owner(verbs::CONFIRM, &serving2, home());
    assert_ne!(c1.verdict, c2.verdict);
    let shown: BudgetShown = bed.vault.owner(verbs::BUDGET_GET, &of, home());
    let spent = shown.budget.unwrap();
    assert_eq!((spent.total_spent, spent.exploration_spent), (4, 2));

    let replay1: Confirmed = bed.vault.owner(verbs::CONFIRM, &serving1, home());
    assert_eq!(replay1, c1);
    let replay2: Confirmed = bed.vault.owner(verbs::CONFIRM, &serving2, home());
    assert_eq!(replay2, c2);
    let shown: BudgetShown = bed.vault.owner(verbs::BUDGET_GET, &of, home());
    let spent = shown.budget.unwrap();
    assert_eq!((spent.total_spent, spent.exploration_spent), (4, 2));

    let (cohort3, _) = bed.cohort(CasePurpose::HeldOut, "held 3", 1);
    let serving3 = ScoreArgs {
        candidate,
        cohort: cohort3,
    };
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &serving3, home());
    let err = refused(bed.vault.owner_answer(verbs::CONFIRM, &serving3, home()));
    assert_eq!(err.word, words::BUDGET_EXHAUSTED);
    let shown: BudgetShown = bed.vault.owner(verbs::BUDGET_GET, &of, home());
    let spent = shown.budget.unwrap();
    assert_eq!((spent.total_spent, spent.exploration_spent), (4, 2));

    let unknown = Id::of(Purpose::new("experiment.b10.unknown"), &[b"missing"]);
    let err = refused(bed.vault.owner_answer(
        verbs::ARCHIVE_READ,
        &CampaignRef { campaign: unknown },
        home(),
    ));
    assert_eq!(err.word, words::NO_SUCH_CAMPAIGN);

    let spec = ArchiveConfigureArgs {
        campaign,
        pin_version: "v1".into(),
        descriptor: ArchiveDescriptor::Axes {
            axes: vec![
                ArchiveAxis {
                    name: "style".into(),
                    bins: vec!["formal".into(), "plain".into()],
                },
                ArchiveAxis {
                    name: "length".into(),
                    bins: vec!["brief".into(), "long".into()],
                },
            ],
        },
    };
    let _: ArchiveConfigured = bed.vault.owner(verbs::ARCHIVE_CONFIGURE, &spec, home());
    let closed: CampaignState = bed.vault.owner(verbs::CLOSE, &of, home());
    assert_eq!(closed.state, CampaignStateWord::Closed);
    let view: ArchiveView = bed.vault.owner(verbs::ARCHIVE_READ, &of, home());
    assert_eq!(view.campaign, campaign);
    assert_eq!(view.pin_version, "v1");
}

#[test]
fn b10_experiment_advance_skips_campaign_with_unshown_goal_without_aborting_healthy() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let ephemeral: PutOutput = bed.vault.owner(
        proofs_test_client::verbs::PUT,
        &PutArgs {
            text: "ephemeral goal".into(),
        },
        home(),
    );
    let mut args = bed.open_args(quality(), None);
    args.goal = record_key(RecordId(ephemeral.note));
    let stalled: CampaignState = bed.vault.owner(verbs::OPEN, &args, home());

    let healthy = bed.ready_candidate("healthy campaign");
    let _: ArchiveOutput = bed.vault.owner(
        proofs_test_client::verbs::ARCHIVE,
        &ArchiveArgs {
            note: ephemeral.note,
        },
        home(),
    );

    let advanced: Advanced = bed.vault.owner(verbs::ADVANCE, &AdvanceArgs {}, home());
    assert_eq!(
        (advanced.campaigns, advanced.confirmed, advanced.owed),
        (1, 1, 0)
    );
    assert_eq!(bed.verdicts(healthy.candidate).len(), 1);
    let shown: Selection = bed.vault.owner(
        verbs::SELECT,
        &CampaignRef {
            campaign: stalled.campaign,
        },
        home(),
    );
    assert_eq!(shown.campaign.state, CampaignStateWord::Running);
}
