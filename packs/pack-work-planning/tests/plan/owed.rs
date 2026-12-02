//! What every pack owes, and the doors the gate's sentences do not name: the reopen, the erase with the body
//! switched off, the forms this pack sends to the tasks pack, the saved workflow, the shapes.

use super::harness::{Plans, cut_of, definition, project, spec};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{RecordId, record_key};
use pack_work_planning::forms::{self, LaunchArgs, Launched, PlanState, ShapeArgs, Shapes, WorkflowRef, WorkflowRunArgs, WorkflowSaveArgs, WorkflowSaved, WorkflowSeen};
use pack_work_planning::{PACK, keys, verbs, words};
use proofs_host::done;

#[test]
fn after_a_close_a_reopen_and_a_tick_a_plan_reads_the_same_and_holds_the_same_rows() {
    let mut plans = Plans::open();
    let mut specs = vec![spec("build", "dig the trenches", &[]), spec("test", "test the soil", &["build"])];
    specs[1].definition = Some(definition("first"));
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
    assert_eq!((before.state, before.launches.len(), rows_before), (PlanState::Launched, 1, 3), "the plan, its mark and its launch");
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
fn the_request_and_the_answer_of_tasks_create_are_byte_for_byte_those_of_the_tasks_pack() {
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
    for (state, already_stood) in [(pack_tasks::forms::TaskState::Open, false), (pack_tasks::forms::TaskState::Assigned, true), (pack_tasks::forms::TaskState::Cancelled, true)] {
        let answered = postcard::to_allocvec(&pack_tasks::forms::Created { task: id("task"), state, already_stood }).expect("encodes");
        let read: forms::tasks::Created = postcard::from_bytes(&answered).expect("this pack's copy reads the tasks pack's answer");
        assert_eq!((read.task, read.already_stood, postcard::to_allocvec(&read).expect("encodes")), (id("task"), already_stood, answered));
    }
}

#[test]
fn a_saved_workflow_keeps_its_revisions_and_its_run_makes_one_task_for_each_step_each_waiting_on_the_one_before_and_starts_their_children() {
    let mut plans = Plans::open();
    let (draft, review, publish) = (definition("draft"), definition("review"), definition("publish"));
    let first: WorkflowSaved = plans.done(None, verbs::WORKFLOW_SAVE, &WorkflowSaveArgs { workflow: None, name: "the almanac chain".into(), definitions: vec![draft, publish], forked_from: None });
    let second: WorkflowSaved = plans.done(None, verbs::WORKFLOW_SAVE, &WorkflowSaveArgs { workflow: Some(first.workflow), name: "the almanac chain".into(), definitions: vec![draft, review, publish], forked_from: None });
    assert_eq!((first.revision, second.workflow, second.revision), (1, first.workflow, 2));
    let newest: WorkflowSeen = plans.done(None, verbs::WORKFLOW_GET, &WorkflowRef { workflow: first.workflow, revision: 0 });
    let earlier: WorkflowSeen = plans.done(None, verbs::WORKFLOW_GET, &WorkflowRef { workflow: first.workflow, revision: 1 });
    assert_eq!((newest.revision, newest.newest, newest.definitions.clone(), earlier.definitions, newest.name.as_str()), (2, 2, vec![draft, review, publish], vec![draft, publish], "the almanac chain"));
    assert_eq!(plans.refused(None, verbs::WORKFLOW_GET, &WorkflowRef { workflow: first.workflow, revision: 3 }).word, words::NO_SUCH_WORKFLOW);
    let launched: Launched = plans.done(None, verbs::WORKFLOW_RUN, &WorkflowRunArgs { workflow: first.workflow, revision: 0, line: "print the spring issue".into(), need: Name::new("dispatch.need.work") });
    assert_eq!(launched.children.len(), 3, "one child for each step");
    // Steps run in order: each step's task waits on the task of the step before it.
    let tasks: Vec<Id> = launched.children.iter().map(|child| child.task).collect();
    for (step, task) in tasks.iter().enumerate() {
        let seen = plans.task_seen(*task);
        assert_eq!(seen.waits_on, if step == 0 { Vec::new() } else { vec![tasks[step - 1]] }, "step {step}");
    }
    assert_eq!((plans.rows_of("dispatch.run"), plans.rows_of("tasks.task")), (3, 3));
}

#[test]
fn plan_shape_answers_the_solo_seats_first_with_the_rung_that_would_answer_and_refuses_more_models_than_the_key() {
    let mut plans = Plans::open();
    let ask = |models: Vec<String>| ShapeArgs { need: "name the new variety".into(), type_node: "root".into(), models, count: 0 };
    let shapes: Shapes = plans.done(None, verbs::SHAPE, &ask(vec!["stand-in-model-b".into(), "stand-in-model-a".into()]));
    assert_eq!(shapes.shapes.iter().map(|shape| (shape.shape.as_str(), shape.width, shape.model.as_str(), shape.score, shape.runs)).collect::<Vec<_>>(), [("solo", 1, "stand-in-model-a", 500, 0), ("solo", 1, "stand-in-model-b", 500, 0)], "solo first; with no record every seat stands at the shipped prior, in the order of its name");
    assert_eq!(shapes.rung, "cheap_classifier");
    let too_many = plans.refused(None, verbs::SHAPE, &ask((0..33).map(|n| format!("stand-in-model-{n}")).collect()));
    assert_eq!(too_many.word, words::INPUT_TOO_LARGE);
    assert!(too_many.why.contains(keys::SHAPE_MODELS_MAX.as_str()), "the refusal names the key: {}", too_many.why);
}
