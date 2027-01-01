use crate::set_up::*;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::{ContentHash, Pin};
use pack_experiment_loop::forms::*;
use pack_experiment_loop::{verbs, words};
use proofs_host::refused;

#[test]
fn b19_visual_preview_put_and_read_enforce_visibility_and_goal_pin() {
    let mut bed = bed();
    bed.goal = write_goal(&mut bed.vault, "Make the choice clear");
    let campaign = bed.open();
    let of = bed.fork(campaign, INCUMBENT, "larger buttons");
    let v = &mut bed.vault;
    let reader = v.let_in("Editor", Some(home()));
    v.give(Holder::person(reader.person), None, &[verbs::PREVIEW_PUT], Reach::At(home()));
    let mut pair = PreviewPutArgs {
        campaign,
        candidate: of.hash,
        incumbent_artifact: note(v, "<button>Accept</button>", home()),
        candidate_artifact: note(v, "<button class='large'>Accept</button>", home()),
        media_type: "text/html".into(),
        summary: " Larger buttons ".into(),
    };
    let absent = CandidateRef { campaign: bed.writer.person.0, ..of };
    let none: Option<VisualPreviewSeen> = v.owner(verbs::PREVIEW_READ, &absent, home());
    assert_eq!(none, None);
    let unknown = PreviewPutArgs { candidate: INCUMBENT, ..pair.clone() };
    denied(v, verbs::PREVIEW_PUT, &unknown, words::NO_SUCH_CANDIDATE);
    for incumbent_artifact in [pair.candidate_artifact.clone(), change_row("absent")] {
        let invalid = PreviewPutArgs { incumbent_artifact, ..pair.clone() };
        denied(v, verbs::PREVIEW_PUT, &invalid, words::NOT_SHOWN);
    }
    for (media_type, summary) in
        [(" ".into(), String::new()), ("a".repeat(129), String::new()), ("image/png".into(), "é".repeat(513))]
    {
        let invalid = PreviewPutArgs { media_type, summary, ..pair.clone() };
        denied(v, verbs::PREVIEW_PUT, &invalid, words::INPUT_REFUSED);
    }
    let none: Option<VisualPreviewSeen> = v.owner(verbs::PREVIEW_READ, &of, home());
    assert_eq!(none, None);
    let bound: CandidateRef = v.owner(verbs::PREVIEW_PUT, &pair, home());
    assert_eq!(bound, of);
    let seen: Option<VisualPreviewSeen> = v.done_by(Some(reader.key), verbs::PREVIEW_READ, &of, home());
    let seen = seen.unwrap();
    assert_eq!((seen.campaign, seen.candidate), (campaign, of.hash));
    assert_eq!(seen.incumbent_artifact, pair.incumbent_artifact);
    assert_eq!(seen.candidate_artifact, pair.candidate_artifact);
    assert_eq!(seen.media_type, "text/html");
    assert_eq!(seen.summary, "Larger buttons");

    pair.candidate_artifact = note(v, "<button>Private draft</button>", elsewhere());
    let _: CandidateRef = v.owner(verbs::PREVIEW_PUT, &pair, home());
    let shown: Option<VisualPreviewSeen> = v.owner(verbs::PREVIEW_READ, &of, home());
    assert_eq!(shown.unwrap().candidate_artifact, pair.candidate_artifact);
    let hidden: Option<VisualPreviewSeen> = v.done_by(Some(reader.key), verbs::PREVIEW_READ, &of, home());
    assert_eq!(hidden, None);
    let err = refused(v.call_as(&reader.key, verbs::PREVIEW_PUT, &pair, home()));
    assert_eq!(err.word.as_str(), "experiment.not_shown");

    assert_eq!(write_goal(v, "Make the choice accessible"), bed.goal);
    denied(v, verbs::PREVIEW_PUT, &pair, words::GOAL_MOVED);
    denied(v, verbs::MERGE_PROPOSE, &terms(true, Some(campaign)), words::GOAL_MOVED);
    v.erase(&pair.incumbent_artifact, home());
    let gone: Option<VisualPreviewSeen> = v.owner(verbs::PREVIEW_READ, &of, home());
    assert_eq!(gone, None);
}

fn terms(non_widening: bool, campaign: Option<Id>) -> MergeProposeArgs {
    let pin =
        |content: &[u8]| Pin { name: BENCH, version: pack_experiment_loop::VERSION, hash: ContentHash::of(content) };
    MergeProposeArgs {
        parent_a: pin(b"contrast"),
        parent_b: pin(b"spacing"),
        merged_pin: pin(b"contrast and spacing"),
        intent: "Combine the layout changes".into(),
        non_widening,
        campaign,
    }
}

fn admit(proposal: Id, owner_approved: bool, verdict: Option<Id>) -> MergeDecideArgs {
    MergeDecideArgs { proposal, decision: MergeDecision::Admit { verdict, owner_approved } }
}

#[test]
fn b19_merge_proposal_blocks_widening_without_owner_and_rolls_back_to_prior_parents() {
    use MergeProposalState::*;
    let mut bed = bed();
    let v = &mut bed.vault;
    let coach = bed.writer;
    v.give(Holder::person(coach.person), None, &[verbs::MERGE_PROPOSE, verbs::MERGE_DECIDE], Reach::At(home()));
    for non_widening in [true, false] {
        let args = terms(non_widening, None);
        let proposed: MergeProposalSeen = v.done_by(Some(coach.key), verbs::MERGE_PROPOSE, &args, home());
        assert_eq!(proposed.state, Proposed);
        assert_eq!(proposed.widening_requires_owner, !non_widening);
        let proposal = proposed.proposal;
        if !non_widening {
            let auto = admit(proposal, false, None);
            let err = refused(v.owner_answer(verbs::MERGE_DECIDE, &auto, home()));
            assert_eq!(err.word.as_str(), "experiment.merge_widening_needs_owner");
            let claimed = admit(proposal, true, None);
            let err = refused(v.call_as(&coach.key, verbs::MERGE_DECIDE, &claimed, home()));
            assert_eq!(err.word, words::MERGE_WIDENING_NEEDS_OWNER);
        }
        let accept = admit(proposal, !non_widening, None);
        let win: MergeProposalSeen =
            v.done_by(non_widening.then_some(coach.key), verbs::MERGE_DECIDE, &accept, home());
        assert_eq!(win.state, Admitted);
        assert_eq!(win.restore_parents, None);
        denied(v, verbs::MERGE_DECIDE, &accept, words::MERGE_STATE_INVALID);
        let undo = MergeDecideArgs { proposal, decision: MergeDecision::Rollback { reason: "regression".into() } };
        let back: MergeProposalSeen = v.owner(verbs::MERGE_DECIDE, &undo, home());
        assert_eq!(back.state, RolledBack);
        assert_eq!(back.restore_parents, Some([args.parent_a, args.parent_b]));
        denied(v, verbs::MERGE_DECIDE, &accept, words::MERGE_STATE_INVALID);
        let of = MergeProposalRef { proposal };
        let read: Option<MergeProposalSeen> = v.owner(verbs::MERGE_READ, &of, home());
        let read = read.unwrap();
        assert_eq!(read.state, RolledBack);
        assert_eq!(read.reason.as_deref(), Some("regression"));
        assert_eq!(read.owner_approved, !non_widening);
    }
    for (decision, expected) in [
        (MergeDecision::Reject { reason: "not wanted".into() }, Rejected),
        (MergeDecision::Rollback { reason: "regression".into() }, RolledBack),
    ] {
        let args = terms(false, None);
        let made: MergeProposalSeen = v.owner(verbs::MERGE_PROPOSE, &args, home());
        let proposal = made.proposal;
        let end = MergeDecideArgs { proposal, decision };
        let ended: MergeProposalSeen = v.owner(verbs::MERGE_DECIDE, &end, home());
        assert_eq!(ended.state, expected);
        assert_eq!(ended.restore_parents, Some([args.parent_a, args.parent_b]));
        denied(v, verbs::MERGE_DECIDE, &admit(proposal, true, None), words::MERGE_STATE_INVALID);
    }
}

#[test]
fn b19_merge_proposal_rejects_same_parent_or_self_merge_and_enforces_place_isolation() {
    let mut bed = bed();
    let v = &mut bed.vault;
    let args = terms(true, None);
    for invalid in [
        MergeProposeArgs { parent_b: args.parent_a.clone(), ..args.clone() },
        MergeProposeArgs { merged_pin: args.parent_a.clone(), ..args.clone() },
        MergeProposeArgs { merged_pin: args.parent_b.clone(), ..args.clone() },
        MergeProposeArgs { intent: " ".into(), ..args.clone() },
        MergeProposeArgs { intent: "é".repeat(257), ..args.clone() },
    ] {
        denied(v, verbs::MERGE_PROPOSE, &invalid, words::INPUT_REFUSED);
    }
    let made: MergeProposalSeen = v.owner(verbs::MERGE_PROPOSE, &args, home());
    let proposal = made.proposal;
    let of = MergeProposalRef { proposal };
    // Even the Owner, who sees both worlds, cannot decide from the wrong one.
    let hidden: Option<MergeProposalSeen> = v.owner(verbs::MERGE_READ, &of, elsewhere());
    assert_eq!(hidden, None);
    let accept = admit(proposal, false, None);
    let err = refused(v.owner_answer(verbs::MERGE_DECIDE, &accept, elsewhere()));
    assert_eq!(err.word, words::NOT_SHOWN);
    for decision in
        [MergeDecision::Rollback { reason: "  ".into() }, MergeDecision::Reject { reason: "x".repeat(513) }]
    {
        let invalid = MergeDecideArgs { proposal, decision };
        denied(v, verbs::MERGE_DECIDE, &invalid, words::INPUT_REFUSED);
    }
    let here: Option<MergeProposalSeen> = v.owner(verbs::MERGE_READ, &of, home());
    assert_eq!(here.unwrap().state, MergeProposalState::Proposed);
}

#[test]
fn b19_admission_checks_the_named_campaign_and_a_standing_verdict() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("combined layout");
    let mut other = bed.open_args(quality());
    other.incumbent = [42; 32];
    let v = &mut bed.vault;
    let other: CampaignState = v.owner(verbs::OPEN, &other, home());
    let win = expose_and_confirm(v, made.serving());
    let verdict = Some(win.verdict);
    let wrong = terms(true, Some(other.campaign));
    let bad: MergeProposalSeen = v.owner(verbs::MERGE_PROPOSE, &wrong, home());
    denied(v, verbs::MERGE_DECIDE, &admit(bad.proposal, false, verdict), words::NO_SUCH_VERDICT);

    let campaign = made.campaign;
    let args = terms(true, Some(campaign));
    let good: MergeProposalSeen = v.owner(verbs::MERGE_PROPOSE, &args, home());
    let choice = admit(good.proposal, false, verdict);
    let admitted: MergeProposalSeen = v.owner(verbs::MERGE_DECIDE, &choice, home());
    assert_eq!(admitted.verdict, verdict);
    let of = VerdictRef { campaign, verdict: win.verdict };
    owner_confirming(v, verbs::VERDICT_VOID, &of, home());
    let late: MergeProposalSeen = v.owner(verbs::MERGE_PROPOSE, &args, home());
    let choice = admit(late.proposal, false, verdict);
    denied(v, verbs::MERGE_DECIDE, &choice, words::VERDICT_ALREADY_VOID);
}
