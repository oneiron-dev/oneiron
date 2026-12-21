//! What every pack owes, and the doors the gate's sentences do not name: the reopen, the erase with the body
//! switched off, the forms this pack sends to the tasks pack, the saved workflow, the shapes.

use super::harness::{Member, Plans, cut_of, definition, need, project, spec};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{RecordId, record_key};
use pack_work_planning::forms::{self, LaunchArgs, Launched, PlanState, ShapeArgs, Shapes, WorkflowRef, WorkflowRunArgs, WorkflowSaveArgs, WorkflowSaved, WorkflowSeen};
use pack_work_planning::{PACK, keys, verbs, words};
use core_gate::types::CallAnswer;
use proofs_host::done;

#[test]
fn after_a_close_a_reopen_and_a_tick_a_plan_reads_the_same_and_holds_the_same_rows() {
    let mut plans = Plans::open();
    let mut specs = vec![spec("build", "dig the trenches", &[]), spec("test", "test the soil", &["build"])];
    specs[0].definition = Some(definition("first"));
    let plan = plans.cut(None, &cut_of("orchard relocation", None, specs));
    plans.apply(None, plan);
    let _: Launched = plans.done(None, verbs::LAUNCH, &LaunchArgs { plan, need: Name::new("dispatch.need.work") });
    let before = plans.plan(None, plan);
    let rows = |plans: &mut Plans| plans.stored().into_iter().filter(|(key, row)| key.table.as_str().starts_with("plan.") || row.kind.as_str().starts_with("plan.")).count();
    let rows_before = rows(&mut plans);
    plans.vault.close();
    plans.vault.reopen();
    plans.vault.ticks(2);
    let rows_after = rows(&mut plans);
    assert_eq!((plans.plan(None, plan), rows_after), (before.clone(), rows_before));
    assert_eq!((before.state, before.launches.len(), rows_before), (PlanState::Launched, 1, 4), "the plan, its mark, its launch's own row and the row of the child it started");
}

#[test]
fn the_owners_erase_of_a_plan_leaves_no_word_of_it_in_any_stored_row_with_the_packs_body_switched_off() {
    let mut plans = Plans::open();
    let mut specs = vec![spec("graft", "graft the medlar scions", &[])];
    specs[0].objective = "every scion of the damson row takes".into();
    specs[0].done_means = vec!["the bullace count is written down".into()];
    let plan = plans.cut(None, &cut_of("quince relocation", None, specs));
    plans.apply(None, plan);
    // Where the words sit before the erase: in the plan's record, and in the task the apply made from it.
    for words in [&b"quince"[..], b"medlar"] {
        assert!(plans.holding(words).contains(&"memory.record (plan.plan)".to_owned()), "{:?}", plans.holding(words));
    }
    assert!(plans.holding(b"medlar").contains(&"memory.entity (tasks.task)".to_owned()), "{:?}", plans.holding(b"medlar"));
    assert!(!plans.holding(b"damson").is_empty() && !plans.holding(b"bullace").is_empty());
    done(plans.vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    plans.vault.erase(&record_key(RecordId(plan)), project());
    for words in [&b"quince"[..], b"medlar", b"damson", b"bullace"] {
        let holding = plans.holding(words);
        assert!(holding.is_empty(), "rows that still hold the erased plan's words: {holding:?}");
    }
    let left: Vec<String> = plans.stored().into_iter().filter(|(key, row)| key.table.as_str().starts_with("plan.") || row.kind.as_str().starts_with("plan.")).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    assert!(left.is_empty(), "rows of the pack left of the erased plan: {left:?}");
}

/// The forms this pack sends to `tasks.create` and reads from it are byte for byte the tasks pack's own.
#[test]
fn the_forms_this_pack_sends_to_tasks_and_agent_definitions_are_byte_for_byte_those_packs_own() {
    let id = |label: &str| Id::of(core_pack_api::base::fingerprint::Purpose::new("plan.tests"), &[label.as_bytes()]);
    let key = core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, id("source"));
    let ours = forms::tasks::CreateArgs {
        line: "dig the trenches".into(),
        role: forms::tasks::Role::Task,
        brief: forms::tasks::Brief { objective: "reach".into(), intent: String::new(), limits: Vec::new(), read_first: vec!["a handle".into()], done_means: vec!["checked".into()], ask_when: Vec::new() },
        parent: Some(id("goal")),
        waits_on: vec![id("one"), id("two")],
        due: None,
        type_ref: Some(id("type")),
        assignee: Some(id("who")),
        open_to_take: None,
        watch: false,
        origin: None,
        written_from: vec![key.clone()],
        caller_key: Some(pack_work_planning::caller_key_of_a_task(id("plan"), "build")),
    };
    let theirs = pack_tasks::forms::CreateArgs {
        line: ours.line.clone(),
        role: pack_tasks::forms::Role::Task,
        brief: pack_tasks::forms::Brief { objective: "reach".into(), intent: String::new(), limits: Vec::new(), read_first: vec!["a handle".into()], done_means: vec!["checked".into()], ask_when: Vec::new() },
        parent: ours.parent,
        waits_on: ours.waits_on.clone(),
        due: None,
        type_ref: ours.type_ref,
        assignee: ours.assignee,
        open_to_take: None,
        watch: false,
        origin: None,
        written_from: vec![key],
        caller_key: ours.caller_key.clone(),
    };
    assert_eq!(postcard::to_allocvec(&ours).expect("encodes"), postcard::to_allocvec(&theirs).expect("encodes"));
    // The two reads this pack asks: the same bytes as the owning packs' own inputs.
    assert_eq!(postcard::to_allocvec(&forms::tasks::TaskRef { task: id("task") }).expect("encodes"), postcard::to_allocvec(&pack_tasks::forms::TaskRef { task: id("task") }).expect("encodes"));
    assert_eq!(postcard::to_allocvec(&forms::agentdef::GetArgs { definition: id("def"), version: None }).expect("encodes"), postcard::to_allocvec(&pack_agent_definitions::forms::GetArgs { definition: id("def"), version: None }).expect("encodes"));
    for (state, already_stood) in [(pack_tasks::forms::TaskState::Open, false), (pack_tasks::forms::TaskState::Assigned, true), (pack_tasks::forms::TaskState::Cancelled, true)] {
        let answered = postcard::to_allocvec(&pack_tasks::forms::Created { task: id("task"), state, already_stood }).expect("encodes");
        let read: forms::tasks::Created = postcard::from_bytes(&answered).expect("this pack's copy reads the tasks pack's answer");
        assert_eq!((read.task, read.already_stood, postcard::to_allocvec(&read).expect("encodes")), (id("task"), already_stood, answered));
    }
    // The pick's finish: the same bytes as the tasks pack's own input, its answer read by this pack's copy, and
    // "done" the state this pack's number names.
    let finish = |judged: bool| (forms::tasks::FinishArgs { task: id("task"), attempt: Some(id("try")), result: "the pick".into(), behind: None, judged: judged.then(|| (2, id("judge"))) }, pack_tasks::forms::FinishArgs { task: id("task"), attempt: Some(id("try")), result: "the pick".into(), behind: None, judged: judged.then(|| pack_tasks::forms::Judged { brief_revision: 2, by: id("judge") }) });
    for (ours, theirs) in [finish(false), finish(true)] {
        assert_eq!(postcard::to_allocvec(&ours).expect("encodes"), postcard::to_allocvec(&theirs).expect("encodes"));
    }
    let moved = postcard::to_allocvec(&pack_tasks::forms::Moved { task: id("task"), state: pack_tasks::forms::TaskState::Done, attempt: Some(id("try")) }).expect("encodes");
    let read: forms::tasks::Moved = postcard::from_bytes(&moved).expect("this pack's copy reads the tasks pack's answer");
    assert_eq!((read.state, postcard::to_allocvec(&read).expect("encodes")), (forms::tasks::STATE_DONE, moved));
}

#[test]
fn a_saved_workflow_keeps_its_revisions_and_its_run_makes_one_task_for_each_step_each_waiting_on_the_one_before_and_starts_the_first_steps_child() {
    let mut plans = Plans::open();
    let (draft, review, publish) = (plans.saved_definition("Drafter"), plans.saved_definition("Reviewer"), plans.saved_definition("Publisher"));
    // A step that is no agent definition at this place is refused in the owning pack's word, and nothing is saved.
    assert_eq!(plans.refused(None, verbs::WORKFLOW_SAVE, &WorkflowSaveArgs { workflow: None, expected_revision: 0, name: "a chain of nobody".into(), definitions: vec![draft, definition("nobody")], forked_from: None }).word.as_str(), "agentdef.no_such_definition");
    assert_eq!(plans.rows_of("plan.workflow"), 0);
    let save = |workflow: Option<Id>, expected_revision: u32, name: &str, definitions: Vec<Id>, forked_from: Option<Id>| WorkflowSaveArgs { workflow, expected_revision, name: name.into(), definitions, forked_from };
    let first: WorkflowSaved = plans.done(None, verbs::WORKFLOW_SAVE, &save(None, 0, "the almanac chain", vec![draft, publish], None));
    // An edit is of exactly the revision its caller read.
    assert_eq!(plans.refused(None, verbs::WORKFLOW_SAVE, &save(Some(first.workflow), 0, "the almanac chain", vec![draft], None)).word, words::WORKFLOW_REVISION_CHANGED);
    let second: WorkflowSaved = plans.done(None, verbs::WORKFLOW_SAVE, &save(Some(first.workflow), 1, "the almanac line", vec![draft, review, publish], None));
    assert_eq!((first.revision, second.workflow, second.revision), (1, first.workflow, 2));
    assert_eq!(plans.refused(None, verbs::WORKFLOW_SAVE, &save(Some(first.workflow), 1, "late", vec![draft], None)).word, words::WORKFLOW_REVISION_CHANGED, "the revision read is no longer the newest");
    let newest: WorkflowSeen = plans.done(None, verbs::WORKFLOW_GET, &WorkflowRef { workflow: first.workflow, revision: 0 });
    let earlier: WorkflowSeen = plans.done(None, verbs::WORKFLOW_GET, &WorkflowRef { workflow: first.workflow, revision: 1 });
    assert_eq!((newest.revision, newest.newest, newest.definitions.clone(), newest.name.as_str()), (2, 2, vec![draft, review, publish], "the almanac line"));
    assert_eq!((earlier.definitions, earlier.name.as_str()), (vec![draft, publish], "the almanac chain"), "an earlier revision reads as it was saved");
    assert_eq!(plans.refused(None, verbs::WORKFLOW_GET, &WorkflowRef { workflow: first.workflow, revision: 3 }).word, words::NO_SUCH_WORKFLOW);
    // A fork is a new workflow that starts as its source stands and keeps the source as its lineage for good.
    let fork: WorkflowSaved = plans.done(None, verbs::WORKFLOW_SAVE, &save(None, 0, "", Vec::new(), Some(first.workflow)));
    let forked: WorkflowSeen = plans.done(None, verbs::WORKFLOW_GET, &WorkflowRef { workflow: fork.workflow, revision: 0 });
    assert_ne!(fork.workflow, first.workflow);
    assert_eq!((forked.revision, forked.name.as_str(), forked.definitions, forked.forked_from), (1, "the almanac line", vec![draft, review, publish], Some(first.workflow)));
    assert_eq!(plans.refused(None, verbs::WORKFLOW_SAVE, &save(Some(fork.workflow), 1, "moved", vec![draft], Some(fork.workflow))).word, words::INPUT_UNREADABLE, "an edit names no lineage");
    let edited: WorkflowSaved = plans.done(None, verbs::WORKFLOW_SAVE, &save(Some(fork.workflow), 1, "the pamphlet line", vec![draft], None));
    let edited_seen: WorkflowSeen = plans.done(None, verbs::WORKFLOW_GET, &WorkflowRef { workflow: fork.workflow, revision: edited.revision });
    assert_eq!((edited_seen.forked_from, edited_seen.definitions), (Some(first.workflow), vec![draft]), "the lineage stays through an edit");
    let launched: Launched = plans.done(None, verbs::WORKFLOW_RUN, &WorkflowRunArgs { workflow: first.workflow, revision: 2, line: "print the spring issue".into(), need: Name::new("dispatch.need.work") });
    // Steps run in order: each step's task waits on the task of the step before it, and the first step's child
    // starts alone (the later steps: `reading::a_workflows_run_starts_its_first_step_alone_...`).
    let tasks = plans.plan(None, launched.plan).tasks;
    assert_eq!((tasks.len(), launched.children.len(), launched.children[0].task, launched.waiting), (3, 1, tasks[0], 2), "one task for each step, and the first step's child");
    for (step, task) in tasks.iter().enumerate() {
        let seen = plans.task_seen(*task);
        assert_eq!(seen.waits_on, if step == 0 { Vec::new() } else { vec![tasks[step - 1]] }, "step {step}");
    }
    assert_eq!((plans.rows_of("dispatch.run"), plans.rows_of("tasks.task")), (1, 3));
}

#[test]
fn plan_shape_ranks_solo_first_then_the_shipped_shapes_of_a_team_and_refuses_more_models_than_the_key() {
    let mut plans = Plans::open();
    let ask = |type_node: &str, models: Vec<String>| ShapeArgs { need: "name the new variety".into(), type_node: type_node.into(), models, count: 0 };
    let shapes: Shapes = plans.done(None, verbs::SHAPE, &ask("judge", vec!["stand-in-model".into()]));
    let seen: Vec<(&str, u32, u32, u32)> = shapes.shapes.iter().map(|shape| (shape.shape.as_str(), shape.width, shape.score, shape.runs)).collect();
    assert_eq!(seen[0], ("solo", 1, 500, 0), "solo first: at equal rate one agent costs the least");
    assert_eq!(seen.len(), 7, "solo and the six shipped shapes, each at its floor width");
    let peer = seen.iter().find(|shape| shape.0 == "peer:2").expect("peers at their floor of two");
    assert_eq!(*peer, ("peer:2", 2, 500, 0), "the peers at their floor: neutral, and no runs");
    let vote = seen.iter().find(|shape| shape.0 == "vote:3").expect("a vote of three");
    let committee = seen.iter().find(|shape| shape.0 == "committee:3").expect("a committee of three");
    assert_eq!((vote.2, committee.2), (650, 500), "on a type its line names a shape stands at the line's prior, elsewhere at the shipped one");
    let too_many = plans.refused(None, verbs::SHAPE, &ask("judge", (0..33).map(|n| format!("stand-in-model-{n}")).collect()));
    assert_eq!(too_many.word, words::INPUT_TOO_LARGE);
    assert!(too_many.why.contains(keys::SHAPE_MODELS_MAX.as_str()), "the refusal names the key: {}", too_many.why);
}

/// Plan mode: an agent's plan is answered before anything of it stands. The cut is held for the Owner and stored
/// only after his yes, as the agent's; its apply is held too and makes each task once. Every ask that a nested
/// `tasks.create` opens names the plan's row, so a yes is a yes to that plan as it stood. HOW MANY asks the apply
/// opens is not pinned here: today one for the apply and one more for each task (the notes name the need).
#[test]
fn an_agents_plan_is_stored_only_after_the_owners_yes_and_its_apply_and_launch_make_each_task_and_child_once_and_every_ask_below_them_names_the_rows_it_is_made_from() {
    let mut plans = Plans::open();
    let agent = plans.vault.let_in_agent("Planner", None);
    // The power `plan.cut` on an agent's Grant is what lets an agent plan: the Owner names the lead's powers on it.
    // The spawn of a child is judged under the caller's Grant too: it names the dispatch verb beside the lead's.
    let powers: Vec<Name> = verbs::WRITES.iter().cloned().chain([super::dispatch_fixture::SPAWN]).collect();
    plans.vault.give(core_pack_api::decls::grant::Holder::person(agent.person), Some(core_pack_api::decls::grant::roles::MEMBER), &powers, core_pack_api::decls::grant::Reach::At(project()));
    let mut cut = cut_of("orchard relocation", None, vec![spec("build", "dig the trenches", &[]), spec("test", "test the soil", &["build"]), spec("ship", "plant the saplings", &["test"])]);
    cut.specs[0].definition = Some(definition("first"));
    let held = plans.vault.call_as(&agent.key, verbs::CUT, &cut, project());
    assert!(matches!(held, CallAnswer::Held { .. }), "an agent's cut waits for the Owner: {held:?}");
    assert_eq!(plans.rows_of("plan.plan"), 0, "nothing of the plan is stored before his yes");
    plans.vault.confirm_the_one_open_ask();
    let stored = plans.stored();
    let plans_stored: Vec<Id> = stored.iter().filter(|(_, row)| row.kind.as_str() == "plan.plan").filter_map(|(key, _)| Id::from_stored(&key.key)).collect();
    let [plan] = plans_stored.as_slice() else { panic!("one plan stands after the yes: {plans_stored:?}") };
    let seen = plans.plan(None, *plan);
    assert_eq!((seen.by, seen.state, seen.specs.len()), (agent.person.into(), PlanState::Cut, 3), "the plan is the agent's, as it was cut");
    // The Owner himself does not apply the agent's plan: its tasks are made by the one who cut it.
    assert_eq!(plans.refused(None, verbs::APPLY, &forms::PlanRef { plan: *plan }).word, words::NOT_THE_PLANNER);
    let held = plans.vault.call_as(&agent.key, verbs::APPLY, &forms::PlanRef { plan: *plan }, project());
    assert!(matches!(held, CallAnswer::Held { .. }), "an agent's apply waits for the Owner: {held:?}");
    assert_eq!(plans.rows_of("tasks.task"), 0, "no task before his yes");
    let plan_row = record_key(RecordId(*plan));
    let mut asked = 0;
    loop {
        let asks = plans.vault.open_asks();
        if asks.is_empty() {
            break;
        }
        asked += asks.len();
        assert!(asked <= 8, "the asks end");
        // Below the apply's own ask, each ask is a nested create's: it names the plan's row and nothing else.
        for ask in asks.iter().filter(|_| asked > 1) {
            assert_eq!(ask.named.iter().map(|named| named.key.clone()).collect::<Vec<_>>(), [plan_row.clone()], "a held create names the row its request is made from");
        }
        plans.vault.confirm_every_open_ask();
    }
    let applied = plans.plan(None, *plan);
    assert_eq!((applied.state, applied.tasks.len(), plans.rows_of("tasks.task")), (PlanState::Applied, 3, 3), "each task exists once after {asked} ask(s)");
    assert_eq!(plans.task_seen(applied.tasks[1]).waits_on, [applied.tasks[0]]);
    // The agent's launch is held too. Below it, the launch's own row and the one spawn: every ask a nested call
    // opens names the rows its request is made from (the plan; for the spawn the plan and the task).
    let planner = super::harness::Member { id: agent.person.into(), key: agent.key };
    let held = plans.answer(Some(&planner), verbs::LAUNCH, &LaunchArgs { plan: *plan, need: Name::new("dispatch.need.work") }, project());
    assert!(matches!(held, CallAnswer::Held { .. }), "an agent's launch waits for the Owner: {held:?}");
    assert_eq!((plans.rows_of("dispatch.run"), plans.rows_of("plan.launch_row")), (0, 0), "no child and no row before his yes");
    let task_row = core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, applied.tasks[0]);
    let mut named: Vec<Vec<core_pack_api::rows::store::RowKey>> = Vec::new();
    loop {
        let asks = plans.vault.open_asks();
        if asks.is_empty() {
            break;
        }
        assert!(named.len() <= 8, "the asks end");
        named.extend(asks.iter().map(|ask| ask.named.iter().map(|named| named.key.clone()).collect()));
        plans.vault.confirm_every_open_ask();
    }
    assert_eq!((plans.rows_of("dispatch.run"), plans.plan(None, *plan).launches.len()), (1, 1), "the one child whose task waits on nothing is started once, after {} ask(s)", named.len());
    assert!(named.iter().skip(1).all(|keys| keys.contains(&plan_row)), "every ask below the launch's own names the plan's row: {named:?}");
    assert!(named.iter().any(|keys| keys.contains(&plan_row) && keys.contains(&task_row)), "the held spawn names the plan and the task: {named:?}");
}

#[test]
fn a_withdrawn_plan_is_not_applied_an_applied_plan_is_not_withdrawn_and_a_cut_over_a_keys_bound_is_refused_and_names_the_key() {
    let mut plans = Plans::open();
    let bea = plans.lead("Bea");
    let cut = |title: &str| cut_of(title, None, vec![spec("build", "dig the trenches", &[])]);
    let withdrawn = plans.cut(Some(&bea), &cut("the first try"));
    let _: forms::Withdrawn = plans.done(Some(&bea), verbs::WITHDRAW, &forms::PlanRef { plan: withdrawn });
    let _: forms::Withdrawn = plans.done(Some(&bea), verbs::WITHDRAW, &forms::PlanRef { plan: withdrawn });
    assert_eq!((plans.plan(None, withdrawn).state, plans.rows_of("plan.mark")), (PlanState::Withdrawn, 1), "a second withdraw writes nothing");
    assert_eq!(plans.refused(Some(&bea), verbs::APPLY, &forms::PlanRef { plan: withdrawn }).word, words::PLAN_WITHDRAWN);
    assert_eq!(plans.rows_of("tasks.task"), 0);
    let applied = plans.cut(Some(&bea), &cut("the second try"));
    plans.apply(Some(&bea), applied);
    assert_eq!(plans.refused(Some(&bea), verbs::WITHDRAW, &forms::PlanRef { plan: applied }).word, words::PLAN_APPLIED);
    // A launch needs the apply first.
    let not_applied = plans.cut(Some(&bea), &cut("the third try"));
    assert_eq!(plans.refused(Some(&bea), verbs::LAUNCH, &LaunchArgs { plan: not_applied, need: Name::new("dispatch.need.work") }).word, words::PLAN_NOT_APPLIED);
    // The old composer's bounds are keys: a line over the key's value is refused, and the refusal names the key.
    let mut long = cut("a long line");
    long.specs[0].line = "x".repeat(2_001);
    let refusal = plans.refused(Some(&bea), verbs::CUT, &long);
    assert_eq!(refusal.word, words::INPUT_TOO_LARGE);
    assert!(refusal.why.contains(keys::LINE_BYTES_MAX.as_str()), "{}", refusal.why);
    // A line the tasks pack would refuse at the apply is refused at the cut, before anything is stored.
    long.specs[0].line = "x".repeat(1_025);
    let refusal = plans.refused(Some(&bea), verbs::CUT, &long);
    assert!(refusal.word == words::INPUT_TOO_LARGE && refusal.why.contains("1024"), "{}", refusal.why);
    let mut many = cut("many handles");
    many.specs[0].read_first = (0..17).map(|n| format!("handle-{n}")).collect();
    assert!(plans.refused(Some(&bea), verbs::CUT, &many).why.contains(keys::READ_FIRST_MAX.as_str()));
    // The choices of a cut hold together: a shape that reads back, at a width it admits.
    for (shape, width) in [("vote:2", 2), ("vote:3", 4), ("solo:1", 1), ("parliament:5", 5)] {
        let mut odd = cut("an odd shape");
        odd.choices = forms::Choices { shape: shape.into(), models: Vec::new(), width };
        assert_eq!(plans.refused(Some(&bea), verbs::CUT, &odd).word, words::INPUT_UNREADABLE, "{shape} at {width}");
    }
    let mut voted = cut("a vote of three");
    voted.choices = forms::Choices { shape: "vote:3".into(), models: vec!["stand-in-model".into()], width: 3 };
    plans.cut(Some(&bea), &voted);
    // A goal that is no task at this place is refused in the tasks pack's own word, and nothing is stored.
    let before = plans.rows_of("plan.plan");
    let stranger = cut_of("a plan of nothing", Some(Id::of(core_pack_api::base::fingerprint::Purpose::new("plan.tests"), &[b"no task"])), vec![spec("build", "dig the trenches", &[])]);
    assert_eq!(plans.refused(Some(&bea), verbs::CUT, &stranger).word.as_str(), "tasks.no_such_task");
    assert_eq!(plans.rows_of("plan.plan"), before);
}

#[test]
fn a_plan_cut_at_a_project_is_read_from_the_world_around_it_applied_only_at_its_own_place_and_erased_with_the_project_with_its_launch_rows() {
    let mut plans = Plans::open();
    let inner = plans.vault.start_project("the orchard", project().world);
    assert!(inner.is_inside(&project()) && inner != project(), "a project sits inside its world");
    let mut cut = cut_of("orchard relocation", None, vec![spec("build", "dig the trenches", &[])]);
    cut.specs[0].definition = Some(definition("first"));
    let made: forms::Cut = plans.vault.owner(verbs::CUT, &cut, inner);
    // Read from the world around it: the plan is there, at its own place.
    let seen = plans.plan(None, made.plan);
    assert_eq!((seen.place, seen.state), (inner, PlanState::Cut));
    // Applied from the world around it: refused, so that no task lands outside the plan's place.
    let refusal = proofs_host::refused(plans.vault.owner_answer(verbs::APPLY, &forms::PlanRef { plan: made.plan }, project()));
    assert_eq!(refusal.word, words::NOT_AT_THE_PLANS_PLACE, "{}", refusal.why);
    assert_eq!(plans.rows_of("tasks.task"), 0);
    let applied: forms::Applied = plans.vault.owner(verbs::APPLY, &forms::PlanRef { plan: made.plan }, inner);
    let task: pack_tasks::forms::TaskSeen = plans.vault.owner(pack_tasks::verbs::GET, &pack_tasks::forms::TaskRef { task: applied.tasks[0] }, inner);
    assert_eq!((applied.made, task.line.as_str()), (1, "dig the trenches"), "the task stands at the plan's own place");
    // Sentence 9, the project's half: the plan is written from the project's own row and goes with its erase, with
    // its mark and the rows of its launch, which stand at the project before the erase.
    let launched: Launched = proofs_host::decode(&done(plans.answer(None, verbs::LAUNCH, &LaunchArgs { plan: made.plan, need: Name::new("dispatch.need.work") }, inner), &verbs::LAUNCH).0);
    let launch_rows: Vec<_> = plans.stored().into_iter().filter(|(_, row)| row.kind.as_str() == "plan.launch_row").map(|(_, row)| row.place).collect();
    assert_eq!((launched.children.len(), launch_rows, plans.rows_of("plan.mark")), (1, vec![inner, inner], 1), "the launch's own row and the row of its child stand at the project");
    let core_pack_api::rows::scope::Axis::One(project_id) = inner.project else { panic!("a started project's place names it") };
    assert!(plans.holding(b"orchard relocation").contains(&"memory.record (plan.plan)".to_owned()));
    plans.vault.erase(&core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, project_id), inner);
    let left: Vec<String> = plans.stored().into_iter().filter(|(key, row)| key.table.as_str().starts_with("plan.") || row.kind.as_str().starts_with("plan.")).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    assert!(left.is_empty(), "rows of the pack left after the project's erase: {left:?}");
    for words in [&b"orchard relocation"[..], b"dig the trenches"] {
        let holding = plans.holding(words);
        assert!(holding.is_empty(), "rows that still hold the erased project's plan: {holding:?}");
    }
}

/// The peers' shape is ranked through the ordinary quotes, never put after the cut of the count: success per unit
/// of spend, then the narrower, then the candidate's id. It is quoted once for each distinct model, at its floor.
#[test]
fn plan_shape_ranks_the_peers_shape_with_the_other_shapes_for_each_distinct_model_and_the_count_cuts_that_ranking() {
    let mut plans = Plans::open();
    let ask = |models: &[&str], count: u32| ShapeArgs {
        need: "pack the crates".into(),
        type_node: "judge".into(),
        models: models.iter().map(|model| (*model).to_owned()).collect(),
        count,
    };
    let tokens = |shapes: Shapes| -> Vec<String> {
        shapes.shapes.into_iter().map(|shape| shape.shape).collect()
    };
    let order =
        ["solo", "ceo_decides:2", "market:2", "peer:2", "vote:3", "committee:3", "rotation:3"];
    let all: Shapes = plans.done(None, verbs::SHAPE, &ask(&["stand-in-model"], 0));
    assert_eq!(tokens(all), order, "one agent first, then two, then three");
    // A count answers a prefix of that ranking: three leave the peers out, four end with them.
    for count in 1..=7 {
        let cut: Shapes = plans.done(None, verbs::SHAPE, &ask(&["stand-in-model"], count));
        assert_eq!(tokens(cut), order[..count as usize], "the first {count}");
    }
    let twice = ask(&["stand-in-b", "stand-in-a", "stand-in-b"], 0);
    let two: Shapes = plans.done(None, verbs::SHAPE, &twice);
    let peers: Vec<(String, u32, String, u32, u32)> = two
        .shapes
        .into_iter()
        .filter(|shape| shape.pattern == "peer")
        .map(|shape| (shape.shape, shape.width, shape.model, shape.score, shape.runs))
        .collect();
    let quote = |model: &str| ("peer:2".to_owned(), 2, model.to_owned(), 500, 0);
    assert_eq!(peers, [quote("stand-in-a"), quote("stand-in-b")], "one for each model");
}

/// The lead cuts with the peers' shape at its width and reads the choices back; a new cut with another shape leaves
/// the earlier cut as it was cut. A launch starts no team: the cut of peers is refused at its launch, which starts
/// no child and writes no row of a launch.
#[test]
fn a_cut_of_peers_reads_back_as_it_was_cut_and_its_launch_is_refused_and_starts_nothing() {
    let mut plans = Plans::open();
    let lee = plans.lead("Lee");
    let mut specs = vec![spec("north", "pack the north crates", &[])];
    specs[0].definition = Some(definition("packer"));
    let alone = plans.cut(Some(&lee), &cut_of("the harvest, alone", None, specs.clone()));
    let mut peers = cut_of("the harvest, by peers", None, specs);
    peers.choices = forms::Choices { shape: "peer:2".into(), models: Vec::new(), width: 2 };
    let plan = plans.cut(Some(&lee), &peers);
    assert_eq!(plans.plan(Some(&lee), plan).choices, peers.choices);
    assert_eq!(plans.plan(Some(&lee), alone).choices.shape, "solo", "the earlier cut stands");
    // Peers are two or more, and spelt as the token writes them.
    for (shape, width) in [("peer:1", 1), ("peer", 1), ("peer:2", 3), ("peers:2", 2), ("team-peer:2", 2)] {
        let mut odd = peers.clone();
        odd.choices = forms::Choices { shape: shape.into(), models: Vec::new(), width };
        let refusal = plans.refused(Some(&lee), verbs::CUT, &odd);
        assert_eq!(refusal.word, words::INPUT_UNREADABLE, "{shape} at {width}");
    }
    let mut wider = peers.clone();
    wider.choices = forms::Choices { shape: "peer:5".into(), models: Vec::new(), width: 5 };
    plans.cut(Some(&lee), &wider);
    plans.apply(Some(&lee), plan);
    let refusal = plans.refused(Some(&lee), verbs::LAUNCH, &LaunchArgs { plan, need: need() });
    assert_eq!(refusal.word, words::LAUNCH_NOT_AS_REVIEWED, "{}", refusal.why);
    assert_eq!((plans.rows_of("plan.launch_row"), plans.rows_of("dispatch.run")), (0, 0));
}

/// The peers' board, through the Gate: the lead registers a roster of peers on a milestone and opens its task
/// children, assigned to nobody, to take. Each peer finds the ready work under the milestone, takes a task of it,
/// finishes it by its exact try and reads the other's result, all through the tasks pack: a second take loses, and
/// a try that is not the one that stands finishes nothing. The team has no ballot, no count and no pick: a vote, a
/// submission and a record are refused and write nothing. The lead checks the results and closes the milestone on
/// the board, not by picking a peer, and the team reads as closed while the milestone reads as ended.
#[test]
fn a_team_of_peers_works_the_open_tasks_of_its_milestone_each_by_its_own_try_and_is_closed_with_the_milestone() {
    use pack_tasks::forms::{AssignArgs, CreateArgs, Created, FinishArgs, ListArgs, Moved, NoteArgs};
    use pack_tasks::forms::{Role, TaskRef, TaskSeen, TasksSeen};
    use pack_tasks::verbs as tasks;
    let mut plans = Plans::open();
    let (lee, ann, bo) = (plans.lead("Lee"), plans.team_member("Ann"), plans.team_member("Bo"));
    // The board: a milestone of the lead's, and its task children, assigned to nobody and open to take.
    let milestone = plans.task(Some(&lee), "pack the harvest", Role::Milestone);
    let open_child = |plans: &mut Plans, line: &str| {
        let args = CreateArgs {
            parent: Some(milestone),
            open_to_take: Some(true),
            ..CreateArgs::line(line)
        };
        plans.done::<_, Created>(Some(&lee), tasks::CREATE, &args).task
    };
    let north = open_child(&mut plans, "pack the north crates");
    let south = open_child(&mut plans, "pack the south crates");
    // The roster on the milestone: two peers, the floor of the shape. The same start answers the same team, and
    // another shape at the lead's slot is refused.
    let start = forms::TeamStartArgs {
        task: milestone,
        pattern: "peer".into(),
        lead_run: None,
        members: vec![ann.id, bo.id],
        referee: None,
    };
    let first: forms::TeamStarted = plans.done(Some(&lee), verbs::TEAM_START, &start);
    let again: forms::TeamStarted = plans.done(Some(&lee), verbs::TEAM_START, &start);
    assert_eq!((first.already_stood, again.team, again.already_stood), (false, first.team, true));
    let other = forms::TeamStartArgs { pattern: "ceo_decides".into(), ..start.clone() };
    let changed = plans.refused(Some(&lee), verbs::TEAM_START, &other);
    assert_eq!(changed.word, words::TEAM_TERMS_CHANGED, "{}", changed.why);
    assert_eq!(plans.rows_of("plan.team"), 1, "one roster");
    let team = first.team;
    let read = |plans: &mut Plans, who: &Member| -> forms::TeamSeen {
        plans.done(Some(who), verbs::TEAM_GET, &forms::TeamRef { task: milestone, team })
    };
    let open = read(&mut plans, &ann);
    assert_eq!(
        (open.pattern.as_str(), open.lead, open.started_by, open.members.clone(), open.closed),
        ("peer", lee.id, lee.id, vec![ann.id, bo.id], false)
    );
    let nothing = (open.ballots.is_empty(), open.count.clone(), open.pick, open.referee.clone());
    assert_eq!(nothing, (true, None, None, None), "no ballot, no tally, no pick, no referee");
    // No ballot and no pick, for the members and the lead who may cast them in another team: each is refused in
    // the pack's word and writes nothing.
    let vote = forms::VoteArgs { task: milestone, team, choice: ann.id };
    let hand_in = forms::SubmitArgs {
        task: milestone,
        team,
        result: "the north crates are packed".into(),
        harness: String::new(),
        model: String::new(),
        bid: None,
    };
    let pick = forms::RecordArgs {
        task: milestone,
        team,
        pick: Some(ann.id),
        score: None,
        charged: None,
        digest: None,
        candidate: None,
        run: None,
    };
    let refused = [
        plans.refused(Some(&ann), verbs::TEAM_VOTE, &vote).word,
        plans.refused(Some(&lee), verbs::TEAM_VOTE, &vote).word,
        plans.refused(Some(&bo), verbs::TEAM_SUBMIT, &hand_in).word,
        plans.refused(Some(&lee), verbs::TEAM_RECORD, &pick).word,
        plans.refused(Some(&lee), verbs::TEAM_RECORD, &forms::RecordArgs { pick: None, ..pick.clone() }).word,
    ];
    assert_eq!(refused, [words::TEAM_MALFORMED; 5]);
    assert_eq!((plans.rows_of("plan.ballot"), plans.rows_of("plan.submission")), (0, 0));
    // Each peer finds the same ready work under the milestone.
    let ready = |plans: &mut Plans, who: &Member| -> Vec<Id> {
        let list = ListArgs { role: Some(Role::Task), ready_only: true, ..ListArgs::default() };
        let seen: TasksSeen = plans.done(Some(who), tasks::LIST, &list);
        let under = seen.tasks.into_iter().filter(|(_, task)| task.parent == Some(milestone));
        under.map(|(_, task)| task.task).collect()
    };
    let seen_by_ann = ready(&mut plans, &ann);
    assert!(seen_by_ann.len() == 2 && seen_by_ann.contains(&north) && seen_by_ann.contains(&south));
    assert_eq!(ready(&mut plans, &bo), seen_by_ann, "the same ready work for both peers");
    // Ann takes one; what she took is no peer's ready work any more, and a second take of it loses.
    let ann_task = seen_by_ann[0];
    let ann_try: Moved = plans.done(Some(&ann), tasks::TAKE, &TaskRef { task: ann_task });
    let bo_task = if ann_task == north { south } else { north };
    assert_eq!(ready(&mut plans, &bo), [bo_task], "Bo finds the task Ann did not take");
    let late = plans.refused(Some(&bo), tasks::TAKE, &TaskRef { task: ann_task });
    assert_eq!(late.word, pack_tasks::words::NOT_HOLDER, "{}", late.why);
    let bo_first: Moved = plans.done(Some(&bo), tasks::TAKE, &TaskRef { task: bo_task });
    // A try that is not the one that stands finishes nothing: Bo gives his first try back and takes the task
    // again, and a finish named for the first try is refused.
    let mut give_back = NoteArgs::new(bo_task, "the south crates were wet");
    give_back.attempt = bo_first.attempt;
    let _: Moved = plans.done(Some(&bo), tasks::GIVE_BACK, &give_back);
    let bo_second: Moved = plans.done(Some(&bo), tasks::TAKE, &TaskRef { task: bo_task });
    assert_ne!(bo_first.attempt, bo_second.attempt);
    let finish = |task: Id, attempt: Option<Id>, result: &str| FinishArgs {
        task,
        attempt,
        result: result.into(),
        behind: None,
        judged: None,
    };
    let (of_ann, of_bo) = ("forty crates packed by Ann", "thirty crates packed by Bo");
    let stale = plans.refused(Some(&bo), tasks::FINISH, &finish(bo_task, bo_first.attempt, of_bo));
    assert_eq!(stale.word, pack_tasks::words::CLOSED_TRY, "{}", stale.why);
    // Each finishes by the exact try it holds, and reads the other's result.
    let by_ann = finish(ann_task, ann_try.attempt, of_ann);
    let _: Moved = plans.done(Some(&ann), tasks::FINISH, &by_ann);
    let by_bo = finish(bo_task, bo_second.attempt, of_bo);
    let _: Moved = plans.done(Some(&bo), tasks::FINISH, &by_bo);
    let result_of = |plans: &mut Plans, who: &Member, task: Id| -> Option<String> {
        let seen: TaskSeen = plans.done(Some(who), tasks::GET, &TaskRef { task });
        seen.result.map(|result| result.text)
    };
    assert_eq!(result_of(&mut plans, &ann, bo_task).as_deref(), Some(of_bo));
    assert_eq!(result_of(&mut plans, &bo, ann_task).as_deref(), Some(of_ann));
    assert!(!read(&mut plans, &bo).closed, "the tasks of the board are done; the milestone is not");
    // The lead checks both results and closes the milestone on the board, by the tasks pack's own moves.
    for task in [north, south] {
        assert!(result_of(&mut plans, &lee, task).is_some(), "the lead reads each result");
    }
    let to_the_lead = AssignArgs { task: milestone, to: lee.id };
    let _: Moved = plans.done(Some(&lee), tasks::ASSIGN, &to_the_lead);
    let held: Moved = plans.done(Some(&lee), tasks::ACCEPT, &TaskRef { task: milestone });
    let checked = finish(milestone, held.attempt, "both rows of crates are checked");
    let _: Moved = plans.done(Some(&lee), tasks::FINISH, &checked);
    let closed = read(&mut plans, &ann);
    let after = (closed.closed, closed.pick, closed.ballots.len(), closed.count);
    assert_eq!(after, (true, None, 0, None), "closed with the milestone, with no pick");
    // Closed is read from the milestone as it stands now: a redo opens it again, and the team with it.
    let _: Moved = plans.done(Some(&lee), tasks::REDO, &NoteArgs::new(milestone, "one more row"));
    assert!(!read(&mut plans, &bo).closed, "the milestone is open again");
    assert_eq!((plans.rows_of("plan.ballot"), plans.rows_of("plan.submission")), (0, 0));
}

/// Design ruling 20261219-1239: a peer roster that names its starter registers cleanly, the starter stays its lead,
/// and the starter's own vote, submission and record are refused all the same and write nothing. One who is no
/// member of the team is still told so.
#[test]
fn a_peer_roster_that_names_its_starter_registers_and_the_starters_vote_submission_and_record_are_refused() {
    let mut plans = Plans::open();
    let (lou, ann, dee) = (plans.lead("Lou"), plans.team_member("Ann"), plans.team_member("Dee"));
    let task = plans.task(Some(&lou), "pack the harvest", pack_tasks::forms::Role::Milestone);
    let start = forms::TeamStartArgs {
        task,
        pattern: " Peer ".into(),
        lead_run: None,
        members: vec![lou.id, ann.id],
        referee: None,
    };
    let team = plans.done::<_, forms::TeamStarted>(Some(&lou), verbs::TEAM_START, &start).team;
    let team_ref = forms::TeamRef { task, team };
    let seen: forms::TeamSeen = plans.done(Some(&lou), verbs::TEAM_GET, &team_ref);
    let roster = (seen.pattern.as_str(), seen.lead, seen.members, seen.closed);
    assert_eq!(roster, ("peer", lou.id, vec![lou.id, ann.id], false), "lead and peer");
    let vote = forms::VoteArgs { task, team, choice: ann.id };
    let hand_in = forms::SubmitArgs {
        task,
        team,
        result: "the crates are packed".into(),
        harness: String::new(),
        model: String::new(),
        bid: None,
    };
    let pick = forms::RecordArgs {
        task,
        team,
        pick: Some(lou.id),
        score: None,
        charged: None,
        digest: None,
        candidate: None,
        run: None,
    };
    let refused = [
        plans.refused(Some(&lou), verbs::TEAM_VOTE, &vote).word,
        plans.refused(Some(&lou), verbs::TEAM_SUBMIT, &hand_in).word,
        plans.refused(Some(&lou), verbs::TEAM_RECORD, &pick).word,
    ];
    assert_eq!(refused, [words::TEAM_MALFORMED; 3]);
    let outsider = plans.refused(Some(&dee), verbs::TEAM_SUBMIT, &hand_in);
    assert_eq!(outsider.word, words::NOT_OF_THE_TEAM, "{}", outsider.why);
    assert_eq!((plans.rows_of("plan.ballot"), plans.rows_of("plan.submission")), (0, 0));
    // A peer roster names each peer once, two at the least, no referee and no lead's run that nothing proves.
    let terms = forms::RefereeTerms {
        kind: Name::new("referee.test_suite"),
        rule: "suite/packing".into(),
        digest: "stand-in-digest-0001".into(),
        referee: dee.id,
        pool: 1_000,
    };
    let with = |members: Vec<Id>, referee: Option<forms::RefereeTerms>, lead_run: Option<Id>| {
        forms::TeamStartArgs { members, referee, lead_run, ..start.clone() }
    };
    let odd = [
        (with(vec![ann.id, ann.id], None, None), words::TEAM_MALFORMED),
        (with(vec![ann.id], None, None), words::TEAM_MALFORMED),
        (with(vec![lou.id, ann.id], Some(terms), None), words::TEAM_MALFORMED),
        (with(vec![lou.id, ann.id], None, Some(ann.id)), words::LEAD_RUN_NOT_PROVED),
    ];
    for (args, word) in odd {
        let refusal = plans.refused(None, verbs::TEAM_START, &args);
        assert_eq!(refusal.word, word, "{}", refusal.why);
    }
    // A roster is registered at its task's own place: from the world around that place it is refused.
    let orchard = plans.vault.start_project("the orchard", project().world);
    let create = pack_tasks::forms::CreateArgs::line("pack the orchard crates");
    let made = pack_tasks::verbs::CREATE;
    let inner: pack_tasks::forms::Created = plans.vault.owner(made, &create, orchard);
    let around = forms::TeamStartArgs { task: inner.task, ..start.clone() };
    let refusal = plans.refused(None, verbs::TEAM_START, &around);
    assert_eq!(refusal.word, words::NOT_AT_THE_TASKS_PLACE, "{}", refusal.why);
    assert_eq!(plans.rows_of("plan.team"), 1, "only the roster that registered");
}

/// A team of peers reads as closed exactly while its task reads as ended: done, failed, cancelled, and for an ask
/// settled or withdrawn. An open task is no end.
#[test]
fn a_team_of_peers_reads_as_closed_while_its_task_is_failed_cancelled_settled_or_withdrawn_and_open_before() {
    use pack_tasks::forms::{AnswerArgs, AskArgs, AskOption, AskSpec, Asked, Decide, DefaultBranch};
    use pack_tasks::forms::{Moved, NoteArgs, Role, TaskRef};
    use pack_tasks::verbs as tasks;
    let mut plans = Plans::open();
    let (lee, ann, bo) = (plans.lead("Lee"), plans.team_member("Ann"), plans.team_member("Bo"));
    let peers_on = |plans: &mut Plans, task: Id| -> Id {
        let start = forms::TeamStartArgs {
            task,
            pattern: "peer".into(),
            lead_run: None,
            members: vec![ann.id, bo.id],
            referee: None,
        };
        plans.done::<_, forms::TeamStarted>(Some(&lee), verbs::TEAM_START, &start).team
    };
    let closed = |plans: &mut Plans, task: Id, team: Id| {
        plans.done::<_, forms::TeamSeen>(Some(&lee), verbs::TEAM_GET, &forms::TeamRef { task, team }).closed
    };
    let ask = |plans: &mut Plans, what: &str| -> Id {
        let yes = AskOption { id: "yes".into(), then: "the packing goes on".into() };
        let spec = AskSpec {
            what: what.into(),
            options: vec![yes],
            rec: None,
            who: vec![bo.id],
            need: 0,
            decide: Some(Decide::First),
            until: None,
            default: DefaultBranch::Hold,
            consult: false,
            about: None,
        };
        plans.done::<_, Asked>(Some(&lee), tasks::ASK, &AskArgs { task: None, spec }).ask
    };
    let failed = plans.task(Some(&lee), "pack the east crates", Role::Milestone);
    let cancelled = plans.task(Some(&lee), "pack the west crates", Role::Task);
    let settled = ask(&mut plans, "may the crates be stacked?");
    let withdrawn = ask(&mut plans, "may the crates be painted?");
    let teams: Vec<(Id, Id)> = [failed, cancelled, settled, withdrawn]
        .into_iter()
        .map(|task| (task, peers_on(&mut plans, task)))
        .collect();
    for (task, team) in &teams {
        assert!(!closed(&mut plans, *task, *team), "open before its task ends");
    }
    let fail = NoteArgs::new(failed, "the crates rotted");
    let _: Moved = plans.done(Some(&lee), tasks::FAIL, &fail);
    let cancel = NoteArgs::new(cancelled, "there is no west field");
    let _: Moved = plans.done(Some(&lee), tasks::CANCEL, &cancel);
    let answer = AnswerArgs { ask: settled, option: "yes".into(), evidence: Vec::new(), text: None };
    let _: pack_tasks::forms::Answered = plans.done(Some(&bo), tasks::ANSWER, &answer);
    let _: Moved = plans.done(Some(&lee), tasks::ASK_WITHDRAW, &TaskRef { task: withdrawn });
    for (task, team) in &teams {
        assert!(closed(&mut plans, *task, *team), "closed once its task ended");
    }
}

/// The states this pack reads by number from `tasks.get` are the tasks pack's own, and an end of this pack's
/// reading is the tasks pack's own end, state by state.
#[test]
fn the_state_numbers_this_pack_reads_are_the_tasks_packs_own_and_its_end_is_their_end() {
    use pack_tasks::forms::TaskState;
    let all = [
        TaskState::Open,
        TaskState::Assigned,
        TaskState::Taken,
        TaskState::Blocked,
        TaskState::Unconfirmed,
        TaskState::Done,
        TaskState::Failed,
        TaskState::Cancelled,
        TaskState::Forked,
        TaskState::Asked,
        TaskState::Settled,
        TaskState::Withdrawn,
    ];
    for (number, state) in (0u32..).zip(all) {
        let bytes = postcard::to_allocvec(&state).expect("encodes");
        let read: u32 = postcard::from_bytes(&bytes).expect("a state is its number");
        assert_eq!((read, forms::tasks::is_end(read)), (number, state.is_end()), "{state:?}");
    }
    let named = [
        (forms::tasks::STATE_DONE, TaskState::Done),
        (forms::tasks::STATE_FAILED, TaskState::Failed),
        (forms::tasks::STATE_CANCELLED, TaskState::Cancelled),
        (forms::tasks::STATE_SETTLED, TaskState::Settled),
        (forms::tasks::STATE_WITHDRAWN, TaskState::Withdrawn),
    ];
    for (number, state) in named {
        assert_eq!(all.get(number as usize), Some(&state), "{number} names {state:?}");
    }
}
