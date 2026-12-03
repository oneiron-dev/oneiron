//! What a second reader's lines asked of the pack, each proved once through the base host: who may cut, launch and
//! lead a team, what a team's start and a market's verdict are bound to, what a launch and a workflow's run start.

use super::harness::{Plans, cut_of, definition, project, spec};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use pack_tasks::forms::Role;
use pack_work_planning::forms::{BallotPut, BallotSort, PlanRef, PlanState, RecordArgs, Recorded, RefereeTerms, SubmitArgs, TeamRef, TeamSeen, TeamStartArgs, TeamStarted, VoteArgs};
use pack_work_planning::{PACK, receipts, verbs, words};
use proofs_host::{done, refused};

/// How many stored rows are the pack's own: a row of one of its tables, or a row of Memory's of one of its kinds.
fn pack_rows(plans: &mut Plans) -> usize {
    plans.stored().into_iter().filter(|(key, row)| key.table.as_str().starts_with("plan.") || row.kind.as_str().starts_with("plan.")).count()
}

/// The role presets are the brief's: a member reads; the cut, the launch and the team are the lead's, whose powers
/// the Owner gives by name. The Gate refuses the member before the body runs, and nothing is written.
#[test]
fn a_member_reads_a_plan_and_a_team_and_neither_cuts_applies_or_withdraws_a_plan_nor_starts_votes_in_or_decides_a_team() {
    let mut plans = Plans::open();
    let (lee, mia) = (plans.lead("Lee"), plans.member("Mia", Some(project())));
    let cut = cut_of("orchard relocation", None, vec![spec("build", "dig the trenches", &[])]);
    let plan = plans.cut(Some(&lee), &cut);
    let task = plans.task(None, "name the new variety", Role::Task);
    let owner: Id = plans.vault.owner_person().into();
    let start = TeamStartArgs { task, pattern: "vote".into(), lead_run: None, members: vec![mia.id, lee.id, owner], referee: None };
    let team = plans.done::<_, TeamStarted>(Some(&lee), verbs::TEAM_START, &start).team;
    assert_eq!(plans.plan(Some(&mia), plan).state, PlanState::Cut, "a member reads the plan");
    assert_eq!(plans.done::<_, TeamSeen>(Some(&mia), verbs::TEAM_GET, &TeamRef { task, team }).lead, lee.id, "a member reads the team");
    let before = pack_rows(&mut plans);
    let pick = RecordArgs { task, team, pick: Some(mia.id), score: None, charged: None, digest: None, candidate: None, run: None };
    let tried = [
        plans.answer(Some(&mia), verbs::CUT, &cut, project()),
        plans.answer(Some(&mia), verbs::APPLY, &PlanRef { plan }, project()),
        plans.answer(Some(&mia), verbs::WITHDRAW, &PlanRef { plan }, project()),
        plans.answer(Some(&mia), verbs::TEAM_START, &TeamStartArgs { pattern: "committee".into(), ..start.clone() }, project()),
        plans.answer(Some(&mia), verbs::TEAM_VOTE, &VoteArgs { task, team, choice: mia.id }, project()),
        plans.answer(Some(&mia), verbs::TEAM_RECORD, &pick, project()),
    ];
    for answer in tried {
        let refusal = refused(answer);
        assert!(!refusal.word.is_under(&PACK), "the Gate refuses a member with no power of the lead's, before the body: {} ({})", refusal.word, refusal.why);
    }
    assert_eq!(pack_rows(&mut plans), before, "a refused member wrote nothing");
    // The lead's own pick lands: the powers are the lead's.
    let _: pack_work_planning::forms::Recorded = plans.done(Some(&lee), verbs::TEAM_RECORD, &pick);
}

/// One lead has one team on a task, whatever terms are handed in again: the same start answers the team that
/// stands, other terms at the lead's slot are refused, and so is a lead's run that nothing proves. None writes.
#[test]
fn a_leads_start_sent_again_answers_the_one_team_that_stands_and_other_terms_or_a_leads_run_nothing_proves_are_refused_and_write_nothing() {
    let mut plans = Plans::open();
    let (lee, ann, bo, cy) = (plans.lead("Lee"), plans.team_member("Ann"), plans.team_member("Bo"), plans.team_member("Cy"));
    let task = plans.task(None, "name the new variety", Role::Task);
    let start = TeamStartArgs { task, pattern: "vote".into(), lead_run: None, members: vec![ann.id, bo.id, cy.id], referee: None };
    let first: TeamStarted = plans.done(Some(&lee), verbs::TEAM_START, &start);
    let again: TeamStarted = plans.done(Some(&lee), verbs::TEAM_START, &start);
    assert_eq!((first.already_stood, again.team, again.already_stood), (false, first.team, true));
    for other in [TeamStartArgs { pattern: "committee".into(), ..start.clone() }, TeamStartArgs { members: vec![ann.id, bo.id, cy.id, lee.id], ..start.clone() }] {
        let refusal = plans.refused(Some(&lee), verbs::TEAM_START, &other);
        assert_eq!(refusal.word, words::TEAM_TERMS_CHANGED, "{}", refusal.why);
    }
    // A lead's run is a word of the caller: no act names the run it belongs to, so the start refuses it.
    let unproved = plans.refused(Some(&lee), verbs::TEAM_START, &TeamStartArgs { lead_run: Some(ann.id), ..start.clone() });
    assert_eq!(unproved.word, words::LEAD_RUN_NOT_PROVED, "{}", unproved.why);
    let seen: TeamSeen = plans.done(Some(&lee), verbs::TEAM_GET, &TeamRef { task, team: first.team });
    assert_eq!((plans.rows_of("plan.team"), seen.pattern.as_str(), seen.members.len(), seen.lead, seen.lead_run), (1, "vote", 3, lee.id, None), "the one team stands as it was started");
    // Another lead on the same task leads a team of their own.
    let lou = plans.lead("Lou");
    let theirs: TeamStarted = plans.done(Some(&lou), verbs::TEAM_START, &TeamStartArgs { pattern: "committee".into(), ..start });
    assert!(theirs.team != first.team && !theirs.already_stood);
}

/// The market closes: every submission stands as a candidate of its own until its lead settles the market, once.
/// After that a submission, a verdict and an override are refused, and the settled row stands. Only the close ends
/// in the word "finished".
#[test]
fn a_market_is_closed_once_by_its_lead_and_after_it_a_submission_a_verdict_and_an_override_are_refused_and_the_settled_row_stands() {
    let mut plans = Plans::open();
    let (lee, ann, bo, referee) = (plans.lead("Lee"), plans.team_member("Ann"), plans.team_member("Bo"), plans.member_with("Ref", &[verbs::TEAM_RECORD]));
    let task = plans.task(None, "breed the hardier stock", Role::Task);
    let terms = RefereeTerms { kind: Name::new("referee.test_suite"), rule: "suite/hardiness".into(), digest: "stand-in-digest-0001".into(), referee: referee.id, pool: 1_000 };
    let team = plans.done::<_, TeamStarted>(Some(&lee), verbs::TEAM_START, &TeamStartArgs { task, pattern: "market".into(), lead_run: None, members: vec![ann.id, bo.id], referee: Some(terms.clone()) }).team;
    let hand_in = |what: &str| SubmitArgs { task, team, result: what.into(), harness: String::new(), model: String::new(), bid: None };
    let first: BallotPut = plans.done(Some(&ann), verbs::TEAM_SUBMIT, &hand_in("the stock from the north slope"));
    let second: BallotPut = plans.done(Some(&ann), verbs::TEAM_SUBMIT, &hand_in("the stock from the south slope"));
    let open: TeamSeen = plans.done(Some(&lee), verbs::TEAM_GET, &TeamRef { task, team });
    let candidates: Vec<(Id, bool)> = open.ballots.iter().filter(|ballot| ballot.sort == BallotSort::Submission).map(|ballot| (ballot.ballot, ballot.archived)).collect();
    assert!(first.ballot != second.ballot && candidates.len() == 2 && candidates.contains(&(first.ballot, false)) && candidates.contains(&(second.ballot, false)), "each submission of a market is a candidate of its own: {candidates:?}");
    let record = |pick: Option<Id>| RecordArgs { task, team, pick, score: None, charged: None, digest: None, candidate: None, run: None };
    // An override before the close is logged and ends in its own word, never in "finished".
    let (_, receipt) = done(plans.answer(Some(&lee), verbs::TEAM_RECORD, &record(Some(bo.id)), project()), &verbs::TEAM_RECORD);
    assert_eq!(receipt.word, Some(receipts::OVERRIDE_LOGGED));
    // Only the team's lead closes its market.
    assert_eq!(plans.refused(Some(&referee), verbs::TEAM_RECORD, &record(None)).word, words::NOT_OF_THE_TEAM);
    let (output, receipt) = done(plans.answer(Some(&lee), verbs::TEAM_RECORD, &record(None), project()), &verbs::TEAM_RECORD);
    let closed: Recorded = proofs_host::decode(&output);
    assert_eq!((closed.closed, closed.pick, receipt.word), (true, None, Some(receipts::FINISHED)), "the referee scored no candidate: the market closes with no winner");
    let rows = plans.rows_of("plan.ballot");
    let again: Recorded = plans.done(Some(&lee), verbs::TEAM_RECORD, &record(None));
    assert_eq!((again, plans.rows_of("plan.ballot")), (closed, rows), "a close sent again answers the settled row and writes nothing");
    // After the close: no submission, no verdict, no override.
    assert_eq!(plans.refused(Some(&bo), verbs::TEAM_SUBMIT, &hand_in("the stock from the river field")).word, words::TEAM_FINISHED);
    let verdict = RecordArgs { digest: Some(terms.digest.clone()), candidate: Some(first.ballot), run: Some(definition("a run of the referee")), score: Some(900), charged: Some(1), ..record(Some(ann.id)) };
    assert_eq!(plans.refused(Some(&referee), verbs::TEAM_RECORD, &verdict).word, words::TEAM_FINISHED);
    assert_eq!(plans.refused(Some(&lee), verbs::TEAM_RECORD, &record(Some(ann.id))).word, words::TEAM_FINISHED);
    let seen: TeamSeen = plans.done(Some(&lee), verbs::TEAM_GET, &TeamRef { task, team });
    assert_eq!((seen.closed, seen.pick, seen.ballots.iter().filter(|ballot| ballot.sort == BallotSort::Settled).count(), plans.rows_of("plan.ballot")), (true, None, 1, rows), "the settled row stands and nothing was written after it");
}

/// The old fix 10660: the harness and the model behind a submission are read from the seat's own rows, never
/// stated by the member. Nothing hands them to a body yet, so a stated one is refused and none is stored.
#[test]
fn a_submission_that_states_its_own_harness_or_model_is_refused_and_writes_nothing_and_one_that_states_none_stands() {
    let mut plans = Plans::open();
    let (lee, ann, bo, cy) = (plans.lead("Lee"), plans.team_member("Ann"), plans.team_member("Bo"), plans.team_member("Cy"));
    let task = plans.task(None, "name the new variety", Role::Task);
    let team = plans.done::<_, TeamStarted>(Some(&lee), verbs::TEAM_START, &TeamStartArgs { task, pattern: "vote".into(), lead_run: None, members: vec![ann.id, bo.id, cy.id], referee: None }).team;
    let hand_in = |harness: &str, model: &str| SubmitArgs { task, team, result: "the name amber".into(), harness: harness.into(), model: model.into(), bid: None };
    for stated in [hand_in("stand-in-harness", ""), hand_in("", "stand-in-model")] {
        let refusal = plans.refused(Some(&ann), verbs::TEAM_SUBMIT, &stated);
        assert_eq!(refusal.word, words::PROVENANCE_NOT_PROVED, "{}", refusal.why);
    }
    assert_eq!((plans.rows_of("plan.submission"), plans.rows_of("plan.ballot")), (0, 0), "a refused submission wrote nothing");
    let _: BallotPut = plans.done(Some(&ann), verbs::TEAM_SUBMIT, &hand_in("", ""));
    let seen: TeamSeen = plans.done(Some(&lee), verbs::TEAM_GET, &TeamRef { task, team });
    assert_eq!((seen.ballots.len(), seen.ballots[0].harness.as_str(), seen.ballots[0].model.as_str(), seen.ballots[0].result.as_deref()), (1, "", "", Some("the name amber")));
}
