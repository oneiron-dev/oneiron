//! A workflow hands the next step a read of the previous result, not a copy of its words.

#[path = "plan/dispatch_fixture.rs"]
mod dispatch_fixture;
#[path = "plan/harness.rs"]
mod harness;

use core_pack_api::base::fingerprint::Id;
use harness::{Plans, cut_of, need, spec, task_row};
use pack_tasks::forms::Brief;
use pack_work_planning::forms::dispatch::SpawnArgs;
use pack_work_planning::forms::{
    LaunchArgs, Launched, WorkflowRunArgs, WorkflowSaveArgs, WorkflowSaved,
};
use pack_work_planning::verbs;

fn check_briefs(plans: &mut Plans, tasks: &[Id]) {
    assert_eq!(tasks.len(), 3);
    let mut previous: Option<Id> = None;
    for (step, &task) in tasks.iter().enumerate() {
        let seen = plans.task_seen(task);
        assert_eq!(seen.line, format!("edit the guide ({} of 3)", step + 1));
        assert_eq!(seen.waits_on, previous.as_slice());
        let mut brief = Brief::default();
        if let Some(id) = previous {
            brief
                .read_first
                .push(format!("tasks.get({}).result", id.to_hex()));
        }
        assert_eq!(seen.brief, Some(brief));
        previous = Some(task);
    }
}

fn check_spawns(plans: &mut Plans, started: &[Id], definitions: &[Id]) {
    let spawns: Vec<_> = plans
        .stored()
        .into_iter()
        .filter(|(_, row)| row.kind == dispatch_fixture::RUN)
        .map(|(_, row)| row.read::<SpawnArgs>().expect("stored spawn"))
        .collect();
    assert_eq!(spawns.len(), started.len());
    for (&task, &definition) in started.iter().zip(definitions) {
        let spawn = spawns
            .iter()
            .find(|spawn| spawn.definition == definition)
            .unwrap();
        assert_eq!(spawn.prompt, task_row(task));
        assert_eq!(spawn.narrowing, None);
    }
}

fn workflow(plans: &mut Plans, definitions: &[Id]) -> WorkflowRunArgs {
    let saved: WorkflowSaved = plans.done(
        None,
        verbs::WORKFLOW_SAVE,
        &WorkflowSaveArgs {
            workflow: None,
            expected_revision: 0,
            name: "Guide".into(),
            definitions: definitions.to_vec(),
            forked_from: None,
        },
    );
    WorkflowRunArgs {
        workflow: saved.workflow,
        revision: saved.revision,
        line: "edit the guide".into(),
        need: need(),
    }
}

#[test]
fn each_step_reads_only_its_predecessors_result_and_starts_once() {
    let mut plans = Plans::open();
    let definitions = ["Writer", "Editor", "Publisher"].map(|name| plans.saved_definition(name));
    let args = workflow(&mut plans, &definitions);
    let mut run: Launched = plans.done(None, verbs::WORKFLOW_RUN, &args);
    let tasks = plans.plan(None, run.plan).tasks;
    check_briefs(&mut plans, &tasks);
    let launch = LaunchArgs {
        plan: run.plan,
        need: need(),
    };
    for started in 1..=tasks.len() {
        let children: Vec<_> = run.children.iter().map(|child| child.task).collect();
        assert_eq!(children, tasks[..started]);
        assert_eq!(run.waiting as usize, tasks.len() - started);
        check_spawns(&mut plans, &children, &definitions);

        let rows = plans.rows_of("plan.launch_row");
        let again: Launched = plans.done(None, verbs::LAUNCH, &launch);
        assert_eq!(again, run);
        assert_eq!(plans.rows_of("dispatch.run"), started);
        assert_eq!(plans.rows_of("plan.launch_row"), rows);
        if started < tasks.len() {
            plans.finish(tasks[started - 1]);
            run = plans.done(None, verbs::LAUNCH, &launch);
            assert_eq!(run.children[..started], again.children);
        }
    }
    check_briefs(&mut plans, &tasks);
}

#[test]
fn a_result_read_must_fit_before_the_cut_is_stored() {
    use core_gate::types::CallAnswer;
    use core_pack_api::decls::setting::Value;
    use pack_work_planning::{keys, words};

    let mut plans = Plans::open();
    let definitions = [
        plans.saved_definition("Writer"),
        plans.saved_definition("Editor"),
    ];
    let args = workflow(&mut plans, &definitions);
    // One byte short of a full result handle. All other brief fields are empty.
    let limit = format!("tasks.get({}).result", definitions[0].to_hex()).len() - 1;
    match plans
        .vault
        .set(None, keys::BRIEF_BYTES_MAX, Value::Int(limit as i64))
    {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => drop(plans.vault.confirm_the_one_open_ask()),
        other => panic!("setting the brief limit: {other:?}"),
    }
    let refusal = plans.refused(None, verbs::WORKFLOW_RUN, &args);
    assert_eq!(refusal.word, words::INPUT_TOO_LARGE);
    assert!(refusal.why.contains(keys::BRIEF_BYTES_MAX.as_str()));
    assert_eq!(plans.rows_of("plan.plan"), 0);
    assert_eq!(plans.rows_of("tasks.task"), 0);
}

#[test]
fn a_direct_chain_keeps_its_own_reads() {
    let mut plans = Plans::open();
    let first = spec("step-0001", "write", &[]);
    let mut second = spec("step-0002", "edit", &["step-0001"]);
    second.read_first = vec!["outline".into(), "style guide".into()];
    let third = spec("step-0003", "publish", &["step-0002"]);
    let cut = cut_of("Guide", None, vec![first, second, third]);
    let plan = plans.cut(None, &cut);
    let applied = plans.apply(None, plan);
    assert_eq!(applied.tasks.len(), cut.specs.len());
    for (task, spec) in applied.tasks.into_iter().zip(cut.specs) {
        assert_eq!(
            plans.task_seen(task).brief.unwrap().read_first,
            spec.read_first
        );
    }
}
