//! What a second reader's lines asked of the pack, each proved once through the base host: who may cut, launch and
//! lead a team, what a team's start and a market's verdict are bound to, what a launch and a workflow's run start.

use super::harness::{Plans, cut_of, definition, need, project, spec};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use pack_tasks::forms::Role;
use pack_work_planning::forms::{BallotPut, BallotSort, Choices, LaunchArgs, Launched, WorkflowRef, WorkflowRunArgs, WorkflowSaveArgs, WorkflowSaved, WorkflowSeen, PlanRef, PlanState, RecordArgs, Recorded, RefereeTerms, SubmitArgs, TeamRef, TeamSeen, TeamStartArgs, TeamStarted, VoteArgs};
use pack_work_planning::{PACK, caller_key_of_a_task, keys, receipts, verbs, words};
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

/// A step starts only when the steps it waits on are done: a workflow's run starts its first step alone, and the
/// launch sent again starts a later step once the step before it has its result. The plan has one launch.
#[test]
fn a_workflows_run_starts_its_first_step_alone_and_a_later_step_only_when_the_step_before_it_has_its_result() {
    let mut plans = Plans::open();
    let (draft, review, publish) = (plans.saved_definition("Drafter"), plans.saved_definition("Reviewer"), plans.saved_definition("Publisher"));
    let saved: WorkflowSaved = plans.done(None, verbs::WORKFLOW_SAVE, &WorkflowSaveArgs { workflow: None, expected_revision: 0, name: "the almanac line".into(), definitions: vec![draft, review, publish], forked_from: None });
    let run: Launched = plans.done(None, verbs::WORKFLOW_RUN, &WorkflowRunArgs { workflow: saved.workflow, revision: saved.revision, line: "print the spring issue".into(), need: need() });
    let tasks = plans.plan(None, run.plan).tasks;
    assert_eq!((tasks.len(), run.children.iter().map(|child| child.task).collect::<Vec<_>>(), run.waiting, plans.rows_of("dispatch.run")), (3, vec![tasks[0]], 2, 1), "the first step starts alone");
    assert_eq!(plans.holds(), Vec::new(), "the run takes no hold: each child's paid call carries its own money");
    // Sent again while the first step has no result: nothing starts and no row is written.
    let rows = plans.rows_of("plan.launch_row");
    let again: Launched = plans.done(None, verbs::LAUNCH, &LaunchArgs { plan: run.plan, need: need() });
    assert_eq!((again.children.clone(), again.waiting, plans.rows_of("dispatch.run"), plans.rows_of("plan.launch_row")), (run.children.clone(), 2, 1, rows));
    // The first step ends with its result: the second starts, the third still waits on the second.
    plans.finish(tasks[0]);
    let second: Launched = plans.done(None, verbs::LAUNCH, &LaunchArgs { plan: run.plan, need: need() });
    assert_eq!((second.children.iter().map(|child| child.task).collect::<Vec<_>>(), second.waiting, plans.rows_of("dispatch.run")), (vec![tasks[0], tasks[1]], 1, 2));
    let seen = plans.plan(None, run.plan);
    assert_eq!((seen.launches.len(), seen.launches[0].launch, seen.launches[0].children.clone()), (1, run.launch, second.children), "one launch, with every child started so far");
}

/// An edit of a workflow found from the place around it is refused: the workflow stays at its own place.
#[test]
fn an_edit_of_a_workflow_called_from_the_place_around_it_is_refused_and_the_workflow_stays_at_its_own_place() {
    let mut plans = Plans::open();
    let inner = plans.vault.start_project("the orchard", project().world);
    let draft = plans.saved_definition_at("Drafter", inner);
    let save = |workflow: Option<Id>, expected_revision: u32, name: &str| WorkflowSaveArgs { workflow, expected_revision, name: name.into(), definitions: vec![draft], forked_from: None };
    let saved: WorkflowSaved = plans.vault.owner(verbs::WORKFLOW_SAVE, &save(None, 0, "the almanac chain"), inner);
    let place_of = |plans: &mut Plans| plans.stored().into_iter().find(|(_, row)| row.kind.as_str() == "plan.workflow").map(|(_, row)| row.place);
    assert_eq!(place_of(&mut plans), Some(inner));
    let refusal = refused(plans.vault.owner_answer(verbs::WORKFLOW_SAVE, &save(Some(saved.workflow), 1, "moved"), project()));
    assert_eq!(refusal.word, words::NOT_AT_THE_WORKFLOWS_PLACE, "{}", refusal.why);
    assert_eq!(place_of(&mut plans), Some(inner), "the workflow was not moved to the place around it");
    // At its own place the edit lands, and the workflow still reads from the place around it.
    let edited: WorkflowSaved = plans.vault.owner(verbs::WORKFLOW_SAVE, &save(Some(saved.workflow), 1, "the almanac line"), inner);
    let seen: WorkflowSeen = plans.done(None, verbs::WORKFLOW_GET, &WorkflowRef { workflow: saved.workflow, revision: 0 });
    assert_eq!((edited.revision, place_of(&mut plans), seen.name.as_str()), (2, Some(inner), "the almanac line"));
}

/// A task that stands under the key of one of the plan's tasks is adopted only when it is the one the cut
/// describes, written from the plan: else the apply stops with a word and makes nothing on it.
#[test]
fn an_apply_stops_with_a_word_at_a_task_that_stands_under_the_plans_key_and_is_not_the_one_the_cut_describes() {
    let mut plans = Plans::open();
    let plan = plans.cut(None, &cut_of("orchard relocation", None, vec![spec("build", "dig the trenches", &[]), spec("test", "test the soil", &["build"])]));
    let stray = pack_tasks::forms::CreateArgs { caller_key: Some(caller_key_of_a_task(plan, "build")), ..pack_tasks::forms::CreateArgs::line("fell the old trees") };
    let _: pack_tasks::forms::Created = plans.done(None, pack_tasks::verbs::CREATE, &stray);
    let refusal = plans.refused(None, verbs::APPLY, &PlanRef { plan });
    assert_eq!(refusal.word, words::TASK_NOT_THE_PLANS, "{}", refusal.why);
    assert_eq!((plans.rows_of("tasks.task"), plans.rows_of("plan.mark"), plans.plan(None, plan).state), (1, 0, PlanState::Cut), "no task was made on the stray one, and the plan is not applied");
}

/// A launch starts what the cut froze, or nothing: another need than the cut's, a cut that froze none, and choices
/// a spawn cannot carry (models, a team's shape) are refused and start no child. (The budget the cut asked stops
/// no launch: its own door below.)
#[test]
fn a_launch_starts_what_the_cut_froze_or_nothing_another_need_or_choices_a_spawn_cannot_carry_are_refused_and_start_no_child() {
    let mut plans = Plans::open();
    let cut = |title: &str| {
        let mut cut = cut_of(title, None, vec![spec("build", "dig the trenches", &[])]);
        cut.specs[0].definition = Some(definition("first"));
        cut
    };
    let launched = |plans: &mut Plans, args: pack_work_planning::forms::CutArgs, need: Name| {
        let plan = plans.cut(None, &args);
        plans.apply(None, plan);
        (plan, plans.answer(None, verbs::LAUNCH, &LaunchArgs { plan, need }, project()))
    };
    let (reviewed, other_need) = launched(&mut plans, cut("as reviewed"), Name::new("dispatch.need.other"));
    assert_eq!(refused(other_need).word, words::LAUNCH_NOT_AS_REVIEWED);
    let odd = [
        pack_work_planning::forms::CutArgs { need: None, ..cut("no need frozen") },
        pack_work_planning::forms::CutArgs { choices: Choices { shape: "solo".into(), models: vec!["stand-in-model".into()], width: 1 }, ..cut("a model chosen") },
        pack_work_planning::forms::CutArgs { choices: Choices { shape: "vote:3".into(), models: Vec::new(), width: 3 }, ..cut("a team's shape") },
    ];
    for args in odd {
        let title = args.title.clone();
        let refusal = refused(launched(&mut plans, args, need()).1);
        assert_eq!(refusal.word, words::LAUNCH_NOT_AS_REVIEWED, "{title}: {}", refusal.why);
    }
    assert_eq!((plans.rows_of("dispatch.run"), plans.rows_of("plan.launch_row")), (0, 0), "a refused launch started no child and opened nothing");
    let done: Launched = plans.done(None, verbs::LAUNCH, &LaunchArgs { plan: reviewed, need: need() });
    assert_eq!((done.children.len(), plans.rows_of("dispatch.run")), (1, 1), "the launch as reviewed goes");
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

/// The forecast is a quote and not a second cap: a launch whose forecast is above what the cut asked for the whole
/// plan (`budget_ask`) is not refused by the pack and starts every child. What the cut asked stays a field of the
/// plan, read back as it was cut. (Nothing but the cap of its line stops a launch, and that cap is a hold of the
/// core's the children draw from: the need G55, the gate's sentence 3.)
#[test]
fn a_launch_whose_forecast_is_above_what_the_cut_asked_for_the_plan_is_not_refused_by_the_pack_and_starts_every_child() {
    let mut plans = Plans::open();
    // Three children at the forecast's prior of 8,000 are forecast at 24,000; the cut asked 16,000.
    let mut specs = vec![spec("build", "dig the trenches", &[]), spec("docs", "draw the map", &[]), spec("ship", "plant the saplings", &[])];
    for (spec, label) in specs.iter_mut().zip(["first", "second", "third"]) {
        spec.definition = Some(definition(label));
    }
    let plan = plans.cut(None, &pack_work_planning::forms::CutArgs { budget_ask: Some(16_000), ..cut_of("orchard relocation", None, specs) });
    plans.apply(None, plan);
    let launched: Launched = plans.done(None, verbs::LAUNCH, &LaunchArgs { plan, need: need() });
    let seen = plans.plan(None, plan);
    assert_eq!((launched.children.len(), plans.rows_of("dispatch.run"), plans.holds()), (3, 3, Vec::new()), "every child is started and the launch holds nothing");
    assert_eq!((seen.budget_ask, seen.launches[0].expected_units), (Some(16_000), 24_000), "the plan says what the cut asked and the launch says its forecast: neither stopped the other");
}

/// The launch's own row is written only inside `plan.launch` of the plan: its verb called by itself, by one who
/// holds its power, is refused and writes nothing, and the launch then opens its own row.
#[test]
fn the_launchs_own_row_is_written_only_inside_a_launch_and_its_verb_called_by_itself_is_refused_and_writes_nothing() {
    let mut plans = Plans::open();
    let mut cut = cut_of("orchard relocation", None, vec![spec("build", "dig the trenches", &[])]);
    cut.specs[0].definition = Some(definition("first"));
    let plan = plans.cut(None, &cut);
    plans.apply(None, plan);
    let refusal = plans.refused(None, verbs::LAUNCH_OPEN, &PlanRef { plan });
    assert_eq!(refusal.word, words::NOT_INSIDE_A_LAUNCH, "{}", refusal.why);
    assert_eq!((plans.rows_of("plan.launch_row"), plans.plan(None, plan).state), (0, PlanState::Applied), "nothing says the plan was launched");
    let launched: Launched = plans.done(None, verbs::LAUNCH, &LaunchArgs { plan, need: need() });
    assert_eq!((launched.children.len(), plans.plan(None, plan).launches.len()), (1, 1), "the launch itself opens its row and starts its child");
}

/// Who launches or withdraws a plan is the Gate's to judge (the verb's power at the plan's place), not the cut's
/// author: another lead launches a plan and withdraws one. A launch stays with the one who opened it, because a
/// child's id is made from its asker; the apply stays the cut author's, because a task's id is made from its maker.
#[test]
fn another_lead_launches_and_withdraws_a_plan_and_the_launch_stays_with_the_one_who_opened_it_and_the_apply_with_the_one_who_cut_it() {
    let mut plans = Plans::open();
    let powers: Vec<Name> = verbs::WRITES.iter().cloned().chain([super::dispatch_fixture::SPAWN]).collect();
    let (lee, lou) = (plans.member_with("Lee", &powers), plans.member_with("Lou", &powers));
    let mut cut = cut_of("orchard relocation", None, vec![spec("build", "dig the trenches", &[])]);
    cut.specs[0].definition = Some(definition("first"));
    let plan = plans.cut(Some(&lee), &cut);
    assert_eq!(plans.refused(Some(&lou), verbs::APPLY, &PlanRef { plan }).word, words::NOT_THE_PLANNER, "the apply is the cut author's");
    plans.apply(Some(&lee), plan);
    let launched: Launched = plans.done(Some(&lou), verbs::LAUNCH, &LaunchArgs { plan, need: need() });
    assert_eq!((launched.children.len(), plans.rows_of("dispatch.run")), (1, 1), "another lead launches the plan");
    let refusal = plans.refused(Some(&lee), verbs::LAUNCH, &LaunchArgs { plan, need: need() });
    assert_eq!((refusal.word, plans.rows_of("dispatch.run")), (words::NOT_THE_LAUNCHER, 1), "the launch is the one's who opened it, and no child exists twice: {}", refusal.why);
    let other = plans.cut(Some(&lee), &cut_of("a second plan", None, vec![spec("build", "dig the trenches", &[])]));
    let _: pack_work_planning::forms::Withdrawn = plans.done(Some(&lou), verbs::WITHDRAW, &PlanRef { plan: other });
    assert_eq!(plans.plan(Some(&lee), other).state, PlanState::Withdrawn, "another lead withdraws a plan");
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

/// A team's pick never disagrees with its task's result. The task is done and no pick stands (the state a record
/// leaves when the finish it nests has landed and its own rows have not; here the lead finished the task, in the
/// words a pick of Ann's submission writes): a record that names another member is refused and writes nothing,
/// and the record that names the result's member writes the pick. A task its lead finished in other words names no
/// submission, and takes no member's pick.
#[test]
fn a_record_whose_pick_the_done_tasks_result_does_not_name_is_refused_and_writes_nothing_and_the_pick_the_result_names_is_written() {
    use pack_tasks::forms::{FinishArgs, Moved};
    use pack_work_planning::result_of_a_pick;
    let mut plans = Plans::open();
    let (lee, ann, bo, cy) = (plans.lead("Lee"), plans.team_member("Ann"), plans.team_member("Bo"), plans.team_member("Cy"));
    // A team of the three on a new task, with a submission of Ann's and one of Bo's: the task, the team, Ann's ballot.
    let team_on = |plans: &mut Plans, line: &str| {
        let task = plans.task(None, line, Role::Task);
        let team = plans.done::<_, TeamStarted>(Some(&lee), verbs::TEAM_START, &TeamStartArgs { task, pattern: "vote".into(), lead_run: None, members: vec![ann.id, bo.id, cy.id], referee: None }).team;
        let hand_in = |words: &str| SubmitArgs { task, team, result: words.into(), harness: String::new(), model: String::new(), bid: None };
        let of_ann: BallotPut = plans.done(Some(&ann), verbs::TEAM_SUBMIT, &hand_in("the name amber"));
        let _: BallotPut = plans.done(Some(&bo), verbs::TEAM_SUBMIT, &hand_in("the name russet"));
        (task, team, of_ann.ballot)
    };
    let finished_by_the_lead = |plans: &mut Plans, task: Id, result: String| {
        plans.held_by(task, Some(&lee));
        let _: Moved = plans.done(Some(&lee), pack_tasks::verbs::FINISH, &FinishArgs { task, attempt: None, result, behind: None, judged: None });
    };
    let pick = |task: Id, team: Id, member: Id| RecordArgs { task, team, pick: Some(member), score: None, charged: None, digest: None, candidate: None, run: None };
    let (task, team, of_ann) = team_on(&mut plans, "name the new variety");
    finished_by_the_lead(&mut plans, task, result_of_a_pick(of_ann, ann.id));
    let rows = plans.rows_of("plan.ballot");
    let other = plans.answer(Some(&lee), verbs::TEAM_RECORD, &pick(task, team, bo.id), project());
    let open: TeamSeen = plans.done(Some(&lee), verbs::TEAM_GET, &TeamRef { task, team });
    assert_eq!((open.pick, plans.rows_of("plan.ballot"), open.ballots.iter().filter(|ballot| ballot.archived).count()), (None, rows, 0), "a record of another member than the result's wrote no pick and archived nothing: {other:?}");
    let refusal = refused(other);
    assert_eq!(refusal.word, words::PICK_NOT_THE_TASKS_RESULT, "{}", refusal.why);
    let recorded: Recorded = plans.done(Some(&lee), verbs::TEAM_RECORD, &pick(task, team, ann.id));
    let result = plans.task_seen(task).result.expect("the task has its result");
    assert_eq!((recorded.pick, result.text), (Some(ann.id), result_of_a_pick(of_ann, ann.id)), "the pick and the task's result name the same submission");
    // Finished in other words: the result names no submission, so no member's pick agrees with it.
    let (task, team, _) = team_on(&mut plans, "name the second variety");
    finished_by_the_lead(&mut plans, task, "named by hand".into());
    for member in [ann.id, bo.id, cy.id] {
        let refusal = plans.refused(Some(&lee), verbs::TEAM_RECORD, &pick(task, team, member));
        assert_eq!(refusal.word, words::PICK_NOT_THE_TASKS_RESULT, "{}", refusal.why);
    }
    assert_eq!(plans.done::<_, TeamSeen>(Some(&lee), verbs::TEAM_GET, &TeamRef { task, team }).pick, None, "a task finished in other words has no pick");
}

/// A loser's submission the Owner erased before the record does not stop the pick: the record is done in one act,
/// the pick stands with the task's result that names it, and a later record of another member is refused. (The
/// record's own rows are drafted before the finish it nests, and a loser's record that is not shown is left.)
#[test]
fn a_record_made_after_a_losers_submission_was_erased_writes_the_pick_the_tasks_result_names_and_no_later_record_moves_it() {
    use core_pack_api::rows::memory::{RecordId, record_key};
    let mut plans = Plans::open();
    let (lee, ann, bo, cy) = (plans.lead("Lee"), plans.team_member("Ann"), plans.team_member("Bo"), plans.team_member("Cy"));
    let task = plans.task(None, "name the new variety", Role::Task);
    let team = plans.done::<_, TeamStarted>(Some(&lee), verbs::TEAM_START, &TeamStartArgs { task, pattern: "vote".into(), lead_run: None, members: vec![ann.id, bo.id, cy.id], referee: None }).team;
    let hand_in = |words: &str| SubmitArgs { task, team, result: words.into(), harness: String::new(), model: String::new(), bid: None };
    let _: BallotPut = plans.done(Some(&bo), verbs::TEAM_SUBMIT, &hand_in("the name russet"));
    let records = record_key(RecordId(task)).table;
    let of_bo = plans.stored().into_iter().find(|(key, row)| key.table == records && row.kind.as_str() == "plan.submission").map(|(key, _)| key).expect("Bo's submission stands");
    let of_ann: BallotPut = plans.done(Some(&ann), verbs::TEAM_SUBMIT, &hand_in("the name amber"));
    plans.vault.erase(&of_bo, project());
    plans.held_by(task, Some(&lee));
    let pick = |member: Id| RecordArgs { task, team, pick: Some(member), score: None, charged: None, digest: None, candidate: None, run: None };
    let first = plans.answer(Some(&lee), verbs::TEAM_RECORD, &pick(ann.id), project());
    let second = plans.answer(Some(&lee), verbs::TEAM_RECORD, &pick(bo.id), project());
    let seen: TeamSeen = plans.done(Some(&lee), verbs::TEAM_GET, &TeamRef { task, team });
    let result = plans.task_seen(task).result.expect("the task has its result");
    assert_eq!((seen.pick, result.text), (Some(ann.id), pack_work_planning::result_of_a_pick(of_ann.ballot, ann.id)), "the pick and the task's result name the same submission: {first:?} then {second:?}");
    let recorded: Recorded = proofs_host::decode(&done(first, &verbs::TEAM_RECORD).0);
    assert_eq!((recorded.pick, recorded.archived, refused(second).word), (Some(ann.id), 0, words::TEAM_FINISHED), "the first record is done with nothing left to archive, and the second is refused");
}

/// Every override of a market is kept in the log beside the referee's result: a lead's second override stands
/// beside the first.
#[test]
fn a_leads_second_override_of_a_market_is_logged_beside_the_first() {
    let mut plans = Plans::open();
    let (lee, ann, bo, referee) = (plans.lead("Lee"), plans.team_member("Ann"), plans.team_member("Bo"), plans.member_with("Ref", &[verbs::TEAM_RECORD]));
    let task = plans.task(None, "breed the hardier stock", Role::Task);
    let terms = RefereeTerms { kind: Name::new("referee.test_suite"), rule: "suite/hardiness".into(), digest: "stand-in-digest-0001".into(), referee: referee.id, pool: 1_000 };
    let team = plans.done::<_, TeamStarted>(Some(&lee), verbs::TEAM_START, &TeamStartArgs { task, pattern: "market".into(), lead_run: None, members: vec![ann.id, bo.id], referee: Some(terms) }).team;
    for pick in [bo.id, ann.id] {
        let _: Recorded = plans.done(Some(&lee), verbs::TEAM_RECORD, &RecordArgs { task, team, pick: Some(pick), score: None, charged: None, digest: None, candidate: None, run: None });
    }
    let seen: TeamSeen = plans.done(Some(&lee), verbs::TEAM_GET, &TeamRef { task, team });
    let mut logged: Vec<Id> = seen.ballots.iter().filter(|ballot| ballot.sort == BallotSort::Override).map(|ballot| ballot.member).collect();
    let mut both = vec![ann.id, bo.id];
    logged.sort();
    both.sort();
    assert_eq!(logged, both, "both overrides stand in the log");
}

/// The Owner sets a normal key of the pack; a risky one is confirmed where the vault asks him.
fn set(plans: &mut Plans, key: Name, value: i64) {
    match plans.vault.set(None, key, core_pack_api::decls::setting::Value::Int(value)) {
        core_gate::types::CallAnswer::Done { .. } => {}
        core_gate::types::CallAnswer::Held { .. } => drop(plans.vault.confirm_the_one_open_ask()),
        other => panic!("the Owner changes the key: {other:?}"),
    }
}

/// A cut is held to what the tasks pack refuses of a brief, whatever the pack's own keys are raised to: no apply
/// stops half-way at a task the tasks pack refuses for its size.
#[test]
fn a_cut_whose_brief_the_tasks_pack_would_refuse_for_its_size_is_refused_at_the_cut_though_the_packs_own_keys_allow_it() {
    let mut plans = Plans::open();
    set(&mut plans, keys::BRIEF_BYTES_MAX, 20_000);
    set(&mut plans, keys::READ_FIRST_MAX, 100);
    let mut long = cut_of("a long brief", None, vec![spec("build", "dig the trenches", &[])]);
    long.specs[0].objective = "x".repeat(9_000);
    long.specs[0].read_first = vec!["y".repeat(9_000)];
    let refusal = plans.refused(None, verbs::CUT, &long);
    assert!(refusal.word == words::INPUT_TOO_LARGE && refusal.why.contains("16384"), "each part fits the raised key, and together they pass the tasks pack's ceiling: {}", refusal.why);
    let mut many = cut_of("many handles", None, vec![spec("build", "dig the trenches", &[])]);
    many.specs[0].read_first = (0..65).map(|n| format!("handle-{n}")).collect();
    let refusal = plans.refused(None, verbs::CUT, &many);
    assert!(refusal.word == words::INPUT_TOO_LARGE && refusal.why.contains("64"), "{}", refusal.why);
    assert_eq!(plans.rows_of("plan.plan"), 0);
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

/// A team's rows stand where its task stands: a start called from the place around the task's is refused, so
/// that the team is found from the task's own project.
#[test]
fn a_team_is_started_at_its_tasks_own_place_and_a_start_from_the_place_around_it_is_refused() {
    let mut plans = Plans::open();
    let inner = plans.vault.start_project("the orchard", project().world);
    let (ann, bo, cy) = (plans.team_member("Ann"), plans.team_member("Bo"), plans.team_member("Cy"));
    let task = plans.vault.owner::<_, pack_tasks::forms::Created>(pack_tasks::verbs::CREATE, &pack_tasks::forms::CreateArgs::line("name the new variety"), inner).task;
    let start = TeamStartArgs { task, pattern: "vote".into(), lead_run: None, members: vec![ann.id, bo.id, cy.id], referee: None };
    let refusal = refused(plans.vault.owner_answer(verbs::TEAM_START, &start, project()));
    assert_eq!(refusal.word, words::NOT_AT_THE_TASKS_PLACE, "{}", refusal.why);
    assert_eq!(plans.rows_of("plan.team"), 0);
    let team = plans.vault.owner::<_, TeamStarted>(verbs::TEAM_START, &start, inner).team;
    let seen: TeamSeen = plans.vault.owner(verbs::TEAM_GET, &TeamRef { task, team }, inner);
    assert_eq!(seen.members.len(), 3, "the team is found from its task's own project");
}

/// A run names the revision it runs: "the newest" would be resolved again when a held run goes on, and another
/// revision saved in between would change the steps under tasks already made.
#[test]
fn a_run_of_a_workflow_that_names_no_revision_is_refused_and_makes_nothing() {
    let mut plans = Plans::open();
    let draft = plans.saved_definition("Drafter");
    let saved: WorkflowSaved = plans.done(None, verbs::WORKFLOW_SAVE, &WorkflowSaveArgs { workflow: None, expected_revision: 0, name: "the almanac line".into(), definitions: vec![draft], forked_from: None });
    let refusal = plans.refused(None, verbs::WORKFLOW_RUN, &WorkflowRunArgs { workflow: saved.workflow, revision: 0, line: "print the spring issue".into(), need: need() });
    assert_eq!(refusal.word, words::INPUT_UNREADABLE, "{}", refusal.why);
    assert_eq!((plans.rows_of("plan.plan"), plans.rows_of("tasks.task")), (0, 0));
}

/// A workflow's run declares no money and nests no paid act: an agent's run waits for the Owner, the acts it nests
/// that are asked name the row their request is made from (the workflow), and no hold is taken on any line.
#[test]
fn an_agents_run_of_a_workflow_waits_for_the_owner_takes_no_hold_and_its_nested_asks_name_the_workflow() {
    use core_pack_api::decls::grant::{Holder, Reach, roles};
    use core_pack_api::rows::store::RowKey;
    let mut plans = Plans::open();
    let agent = plans.vault.let_in_agent("Runner", None);
    let powers: Vec<Name> = verbs::WRITES.iter().cloned().chain([super::dispatch_fixture::SPAWN]).collect();
    plans.vault.give(Holder::person(agent.person), Some(roles::MEMBER), &powers, Reach::At(project()));
    let runner = super::harness::Member { id: agent.person.into(), key: agent.key };
    let draft = plans.saved_definition("Drafter");
    let saved: WorkflowSaved = plans.done(None, verbs::WORKFLOW_SAVE, &WorkflowSaveArgs { workflow: None, expected_revision: 0, name: "the almanac line".into(), definitions: vec![draft], forked_from: None });
    let run = WorkflowRunArgs { workflow: saved.workflow, revision: saved.revision, line: "print the spring issue".into(), need: need() };
    let held = plans.answer(Some(&runner), verbs::WORKFLOW_RUN, &run, project());
    assert!(matches!(held, core_gate::types::CallAnswer::Held { .. }), "an agent's run waits for the Owner: {held:?}");
    assert_eq!((plans.rows_of("plan.plan"), plans.rows_of("dispatch.run")), (0, 0), "nothing before his yes");
    let workflow_row = RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, saved.workflow);
    let mut named: Vec<Vec<RowKey>> = Vec::new();
    loop {
        let asks = plans.vault.open_asks();
        if asks.is_empty() {
            break;
        }
        assert!(named.len() <= 12, "the asks end");
        named.extend(asks.iter().map(|ask| ask.named.iter().map(|named| named.key.clone()).collect()));
        plans.vault.confirm_every_open_ask();
    }
    assert_eq!((plans.rows_of("dispatch.run"), plans.holds()), (1, Vec::new()), "the one step's child is started and no hold is taken, after {} ask(s): {named:?}", named.len());
    // Below the run's own ask, one ask names the workflow's row alone: an act the run nests, asked once.
    let of_the_run: Vec<_> = named.iter().skip(1).filter(|keys| keys.as_slice() == [workflow_row.clone()]).collect();
    assert_eq!(of_the_run.len(), 1, "one act the run nests is asked, once, and names the workflow: {named:?}");
}
