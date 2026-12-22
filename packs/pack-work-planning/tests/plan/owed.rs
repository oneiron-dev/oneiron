//! What every pack owes, and the doors the gate's sentences do not name: the reopen, the erase with the body
//! switched off, the forms this pack sends to the tasks pack, the saved workflow, the shapes.

use super::harness::{Plans, cut_of, definition, spec};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use pack_work_planning::forms::{self, LaunchArgs, Launched, PlanState, ShapeArgs, Shapes, WorkflowRef, WorkflowRunArgs, WorkflowSaveArgs, WorkflowSaved, WorkflowSeen};
use pack_work_planning::{keys, verbs, words};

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
