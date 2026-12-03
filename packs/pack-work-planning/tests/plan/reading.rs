//! What a second reader's lines asked of the pack, each proved once through the base host: who may cut, launch and
//! lead a team, what a team's start and a market's verdict are bound to, what a launch and a workflow's run start.

use super::harness::{Plans, cut_of, project, spec};
use core_pack_api::base::fingerprint::Id;
use pack_tasks::forms::Role;
use pack_work_planning::forms::{PlanRef, PlanState, RecordArgs, TeamRef, TeamSeen, TeamStartArgs, TeamStarted, VoteArgs};
use pack_work_planning::{PACK, verbs};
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
