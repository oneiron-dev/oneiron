//! What a second reader's lines asked of the pack, each proved once through the base host: who may cut, launch and
//! lead a team, what a team's start and a market's verdict are bound to, what a launch and a workflow's run start.

use super::harness::{Plans, cut_of, definition, need, project, spec};
use core_pack_api::base::register::Name;
use pack_tasks::forms::Role;
use pack_work_planning::forms::{BallotPut, LaunchArgs, Launched, RecordArgs, Recorded, SubmitArgs, TeamRef, TeamSeen, TeamStartArgs, TeamStarted};
use pack_work_planning::{keys, verbs, words};
use proofs_host::{done};

/// How many stored rows are the pack's own: a row of one of its tables, or a row of Memory's of one of its kinds.
fn pack_rows(plans: &mut Plans) -> usize {
    plans.stored().into_iter().filter(|(key, row)| key.table.as_str().starts_with("plan.") || row.kind.as_str().starts_with("plan.")).count()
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

/// A nested paid call's money is the callee's: a launch declares none, so its frame carries no quote and no payer
/// and it takes no hold. The launch, and the launch sent again, charge nothing and leave the line's whole room to
/// the calls paid after it. (Those two paid calls are the TEST'S OWN, through the fixture's paid verb: no child
/// makes them, and their charge is the core's. The pack's part is that the launch took none of the room.)
#[test]
fn a_launch_of_two_children_takes_no_hold_and_charges_nothing_and_leaves_the_lines_whole_room_to_calls_paid_after_it() {
    use super::dispatch_fixture::PAID_CALL;
    use core_line::HoldStage::Spent;
    let mut plans = Plans::open();
    let mut specs = vec![spec("build", "dig the trenches", &[]), spec("docs", "draw the map", &[])];
    for (spec, label) in specs.iter_mut().zip(["first", "second"]) {
        spec.definition = Some(definition(label));
    }
    let plan = plans.cut(None, &cut_of("orchard relocation", None, specs));
    plans.apply(None, plan);
    // The line has room for exactly the two children's calls: both go only if the launch took none of it.
    let owner = plans.vault.owner_person();
    let line = plans.vault.open_line_with_cap(owner, super::harness::unit(), project(), 16_000).0;
    let launch = LaunchArgs { plan, need: need() };
    let launched: Launched = plans.done(None, verbs::LAUNCH, &launch);
    assert_eq!((launched.children.len(), plans.holds(), plans.spent(line)), (2, Vec::new(), 0), "the launch started two children, held nothing and charged nothing");
    for child in &launched.children {
        let frame = core_pack_api::ActInput { args: postcard::to_allocvec(&child.child).expect("plain data"), payer: Some(line), amount: Some(8_000), ..Default::default() };
        done(plans.vault.call(None, PAID_CALL, frame, project()), &PAID_CALL);
    }
    assert_eq!((plans.holds(), plans.spent(line)), (vec![(8_000, Spent), (8_000, Spent)], 16_000), "both calls paid after the launch go: the launch took none of the line's room");
    let again: Launched = plans.done(None, verbs::LAUNCH, &launch);
    assert_eq!((again.children, plans.holds().len(), plans.spent(line)), (launched.children, 2, 16_000), "the launch sent again charges nothing");
}

/// A team's pick becomes its task's result, written by the tasks pack's own `tasks.finish` under the lead, who
/// holds the task: the result names the picked submission and copies none of its words. A lead who does not hold
/// the task is refused in the tasks pack's own word, and no pick is written.
#[test]
fn a_leads_pick_is_written_as_the_tasks_result_naming_the_picked_submission_and_a_lead_who_does_not_hold_the_task_is_refused_and_writes_no_pick() {
    let mut plans = Plans::open();
    let (lee, ann, bo, cy) = (plans.lead("Lee"), plans.team_member("Ann"), plans.team_member("Bo"), plans.team_member("Cy"));
    let task = plans.task(None, "name the new variety", Role::Task);
    let team = plans.done::<_, TeamStarted>(Some(&lee), verbs::TEAM_START, &TeamStartArgs { task, pattern: "vote".into(), lead_run: None, members: vec![ann.id, bo.id, cy.id], referee: None }).team;
    let hand_in = |words: &str| SubmitArgs { task, team, result: words.into(), harness: String::new(), model: String::new(), bid: None };
    let of_ann: BallotPut = plans.done(Some(&ann), verbs::TEAM_SUBMIT, &hand_in("the name amber"));
    let _: BallotPut = plans.done(Some(&bo), verbs::TEAM_SUBMIT, &hand_in("the name russet"));
    let pick = RecordArgs { task, team, pick: Some(ann.id), score: None, charged: None, digest: None, candidate: None, run: None };
    let refusal = plans.refused(Some(&lee), verbs::TEAM_RECORD, &pick);
    assert_eq!(refusal.word, pack_tasks::words::NOT_HOLDER, "{}", refusal.why);
    let open: TeamSeen = plans.done(Some(&lee), verbs::TEAM_GET, &TeamRef { task, team });
    assert_eq!((open.pick, plans.task_seen(task).result), (None, None), "no pick and no result");
    plans.held_by(task, Some(&lee));
    let recorded: Recorded = plans.done(Some(&lee), verbs::TEAM_RECORD, &pick);
    let seen = plans.task_seen(task);
    let result = seen.result.expect("the task has its result");
    assert_eq!((recorded.pick, seen.state, result.by), (Some(ann.id), pack_tasks::state::TaskState::Done, lee.id), "the task is done by the lead's pick");
    assert!(result.text.contains(&of_ann.ballot.to_hex()) && result.text.contains(&ann.id.to_hex()), "the result names the picked submission and its member: {}", result.text);
    assert_eq!(plans.holding(b"the name amber"), ["memory.record (plan.submission)"], "the picked words stand once, in the submission's record");
    let again: Recorded = plans.done(Some(&lee), verbs::TEAM_RECORD, &pick);
    assert_eq!(again.pick, Some(ann.id), "the record sent again answers the pick that stands");
}

/// The Owner sets a normal key of the pack; a risky one is confirmed where the vault asks him.
fn set(plans: &mut Plans, key: Name, value: i64) {
    match plans.vault.set(None, key, core_pack_api::decls::setting::Value::Int(value)) {
        core_gate::types::CallAnswer::Done { .. } => {}
        core_gate::types::CallAnswer::Held { .. } => drop(plans.vault.confirm_the_one_open_ask()),
        other => panic!("the Owner changes the key: {other:?}"),
    }
}

/// The key `plan.wide_above` counts RUNS: a task that starts no child does not make a launch wide.
#[test]
fn a_task_that_starts_no_child_does_not_count_toward_the_width_of_a_launch() {
    use pack_work_planning::forms::{ForecastArgs, ForecastSeen};
    let mut plans = Plans::open();
    let mut specs = vec![spec("build", "dig the trenches", &[]), spec("docs", "draw the map", &[])];
    specs[0].definition = Some(definition("first"));
    let plan = plans.cut(None, &cut_of("orchard relocation", None, specs));
    set(&mut plans, keys::WIDE_ABOVE, 1);
    let quote: ForecastSeen = plans.done(None, verbs::FORECAST, &ForecastArgs { plan, unit: "tokens".into(), cap: None, left: None });
    assert_eq!((quote.runs, quote.tasks, quote.wide), (1, 2, false), "one run is not above one, whatever the count of tasks");
    plans.apply(None, plan);
    let launched: Launched = plans.done(None, verbs::LAUNCH, &LaunchArgs { plan, need: need() });
    assert!(!launched.wide);
}
