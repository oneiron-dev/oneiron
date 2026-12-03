//! What a second reader's lines asked of the pack, each proved once through the base host: who may cut, launch and
//! lead a team, what a team's start and a market's verdict are bound to, what a launch and a workflow's run start.

use super::harness::{Plans, cut_of, project, spec};
use core_pack_api::base::fingerprint::Id;
use pack_tasks::forms::Role;
use pack_work_planning::forms::{PlanRef, PlanState, RecordArgs, TeamRef, TeamSeen, TeamStartArgs, TeamStarted, VoteArgs};
use pack_work_planning::{PACK, verbs, words};
use proofs_host::refused;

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
    let pick = RecordArgs { task, team, pick: Some(mia.id), score: None, charged: None, digest: None };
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
