//! What a cut chose for one of its tasks, as `plan.launch` starts it: the model of its child, or a team in the child's
//! place. All but the last test run in a [`Company`]: real children, each at the model it asks.

use super::dispatch_fixture;
use super::harness::{
    ALPHA, Agent, BETA, Company, Plans, cut_of, definition_on, need, spec, task_row,
};
use core_gate::types::ReceiptEnd;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use pack_agent_definitions::forms::{Definition, VersionRef};
use pack_agent_dispatch::kinds::CHILD;
use pack_agent_dispatch::verbs::SPAWN;
use pack_tasks::forms::{FinishArgs, TaskRef};
use pack_tasks::state::TaskState;
use pack_tasks::verbs::{CREATE, FINISH, TAKE};
use pack_work_planning::forms::dispatch::SpawnArgs;
use pack_work_planning::forms::{
    Applied, BallotSort, Cut, CutInput, LaunchArgs, Launched, PlanRef, RecordArgs, Recorded,
    Started, SubmitArgs, TaskChoice, TaskSpec, TeamRef, TeamSeen,
};
use pack_work_planning::{kinds, purposes, result_of_a_pick, verbs, words};
use proofs_host::decode;
use proofs_host::openings::plain;

/// A task for one child of an agent's definition.
fn given(key: &str, line: &str, agent: Agent) -> TaskSpec {
    TaskSpec {
        definition: Some(agent.made.definition),
        ..spec(key, line, &[])
    }
}

/// The choice of a model for a task.
fn on(task: &str, model: &str) -> TaskChoice {
    TaskChoice {
        task: task.into(),
        model: Some(model.into()),
        shape: None,
        members: Vec::new(),
    }
}

/// The choice of a team for a task.
fn by_a_team(task: &str, shape: &str, members: &[Agent]) -> TaskChoice {
    TaskChoice {
        task: task.into(),
        model: None,
        shape: Some(shape.into()),
        members: members.iter().map(|agent| agent.made.definition).collect(),
    }
}

/// A cut that chose this for its tasks. The bytes of a cut that could choose nothing are a whole one that chose nothing.
fn cut(specs: Vec<TaskSpec>, chosen: Vec<TaskChoice>) -> CutInput {
    let before = plain(&cut_of("the orchard", None, specs)).args;
    CutInput {
        chosen,
        ..decode(&before)
    }
}

/// The Owner's plan of these tasks, with its tasks made.
fn planned(plans: &mut Plans, specs: Vec<TaskSpec>, chosen: Vec<TaskChoice>) -> Applied {
    let Cut { plan, .. } = plans.done(None, verbs::CUT, &cut(specs, chosen));
    plans.apply(None, plan)
}

fn launch_args(plan: Id) -> LaunchArgs {
    LaunchArgs { plan, need: need() }
}

fn launch(plans: &mut Plans, plan: Id) -> Launched {
    plans.done(None, verbs::LAUNCH, &launch_args(plan))
}

fn finish(task: Id, result: String) -> FinishArgs {
    FinishArgs {
        task,
        attempt: None,
        result,
        behind: None,
        judged: None,
    }
}

#[test]
fn a_cut_of_two_tasks_on_two_models_starts_two_children_each_on_its_model() {
    let mut company = Company::open();
    let writer = company.agent("the writer", &[ALPHA, BETA], &[TAKE, FINISH]);
    let wanted = [
        ("label", "word the label", ALPHA),
        ("box", "draw the box", BETA),
    ];
    let specs = wanted.map(|(key, line, _)| given(key, line, writer));
    let chosen = wanted.map(|(key, _, model)| on(key, model));
    let applied = planned(&mut company.plans, specs.into(), chosen.into());
    let started = launch(&mut company.plans, applied.plan).started;
    company.goes_on();
    let mut results = Vec::new();
    for ((child, (_, line, model)), task) in started.iter().zip(wanted).zip(applied.tasks) {
        let asked = company.asked(child.child);
        assert_eq!((child.task, asked.model.as_str()), (task, model));
        assert!(asked.told.contains(line), "{model}: {}", asked.told);
        company.hand(child.child, TAKE, &TaskRef { task });
        company.hand(child.child, FINISH, &finish(task, asked.answer.clone()));
        results.push((task, asked.answer));
    }
    assert_eq!((started.len(), results.len()), (2, 2));
    company.goes_on();
    for (task, answer) in results {
        let seen = company.plans.task_seen(task);
        let result = seen.result.expect("the task has its child's result");
        let ended = (seen.state, result.text, result.by);
        assert_eq!(ended, (TaskState::Done, answer, writer.id));
    }
}

/// The refusal says what the child could run on. An agent at a seat other than our own loop runs on the first model its
/// definition names, whatever its start says, so no other can be chosen for it.
#[test]
fn a_model_outside_the_definitions_list_is_refused_with_the_list_and_nothing_starts() {
    let mut company = Company::open();
    let writer = company.agent("the writer", &[ALPHA, BETA], &[]);
    let on_one = company.agent("one model's", &[ALPHA], &[]);
    let on_none = company.agent("the house's choice", &[], &[]);
    let elsewhere = Definition {
        seat: Some(Name::new("seatendpoint")),
        ..definition_on("an outside agent", &[ALPHA, BETA], &[])
    };
    let elsewhere = company.admitted(None, elsewhere);
    let lists: [(Agent, &[&str]); 3] = [(on_one, &[ALPHA]), (on_none, &[]), (elsewhere, &[ALPHA])];
    for (agent, list) in lists {
        // The first task could start by itself: it does not either.
        let specs = vec![
            given("box", "draw the box", writer),
            given("label", "word the label", agent),
        ];
        let chosen = vec![on("label", BETA)];
        let args = launch_args(planned(&mut company.plans, specs, chosen).plan);
        let refusal = company.plans.refused(None, verbs::LAUNCH, &args);
        assert_eq!(refusal.word, words::LAUNCH_NOT_AS_REVIEWED);
        let list = format!("{list:?}");
        assert!(refusal.why.contains(&list), "{list}: {}", refusal.why);
    }
    let rows = [CHILD, kinds::LAUNCH].map(|kind| company.plans.rows_of(kind.as_str()));
    assert_eq!(rows, [0, 0], "no child and no launch");
}

#[test]
fn a_committee_of_three_on_one_task_runs_three_members_and_one_pick_is_the_result() {
    let mut company = Company::open();
    let members = ["Ann", "Bo", "Cy"];
    let members = members.map(|name| company.agent(name, &[ALPHA], &[verbs::TEAM_SUBMIT]));
    let specs = vec![spec("name", "name the new variety", &[])];
    let chosen = vec![by_a_team("name", "committee:3", &members)];
    let applied = planned(&mut company.plans, specs, chosen);
    let task = applied.tasks[0];
    let started = launch(&mut company.plans, applied.plan).started;
    let team = started[0].team.expect("the task has its team");
    let runs: Vec<_> = started.iter().map(|child| child.definition).collect();
    assert_eq!(runs, members.map(|member| Some(member.made.definition)));
    company.goes_on();
    let mut answers = Vec::new();
    for child in &started {
        let asked = company.asked(child.child);
        let told = [String::from("name the new variety"), team.to_hex()];
        let knows = told.iter().all(|words| asked.told.contains(words));
        assert!(knows, "a member is told its task and team: {}", asked.told);
        let submission = SubmitArgs {
            task,
            team,
            result: asked.answer.clone(),
            harness: String::new(),
            model: String::new(),
            bid: None,
        };
        company.hand(child.child, verbs::TEAM_SUBMIT, &submission);
        answers.push(asked.answer);
    }
    company.goes_on();

    // Who launches the plan leads the team: the Owner takes the task and picks.
    company.plans.held_by(task, None);
    let pick = RecordArgs {
        task,
        team,
        pick: Some(members[1].id),
        score: None,
        charged: None,
        digest: None,
        candidate: None,
        run: None,
    };
    let recorded: Recorded = company.plans.done(None, verbs::TEAM_RECORD, &pick);
    assert_eq!((recorded.pick, recorded.archived), (pick.pick, 2));
    let of = TeamRef { task, team };
    let seen: TeamSeen = company.plans.done(None, verbs::TEAM_GET, &of);
    let mut ballots = seen.ballots.iter();
    let picked = ballots
        .find(|ballot| ballot.sort == BallotSort::Submission && ballot.member == members[1].id);
    let picked = picked.expect("the picked member handed in");
    assert_eq!(picked.result.as_ref(), Some(&answers[1]));
    let ended = company.plans.task_seen(task);
    let result = ended.result.expect("the pick is the task's result").text;
    let named = result_of_a_pick(picked.ballot, picked.member);
    assert_eq!((ended.state, result), (TaskState::Done, named));
}

/// A run may do what both its own definition and the run that started it may. The workers' definition names
/// `tasks.finish`, as that of the writer whom the Owner starts above; their lead's does not.
#[test]
fn a_child_that_is_a_lead_launches_two_workers_and_a_call_the_lead_may_not_make_is_refused_to_a_worker()
 {
    let mut company = Company::open();
    let worker = company.agent("the worker", &[ALPHA, BETA], &[TAKE, FINISH]);
    let launches = [verbs::CUT, verbs::APPLY, verbs::LAUNCH, verbs::LAUNCH_OPEN];
    let powers = [&launches[..], &[CREATE, SPAWN, TAKE]].concat();
    let lead = company.agent("the lead", &[ALPHA], &powers);
    let specs = vec![given("harvest", "bring the harvest in", lead)];
    let plan = planned(&mut company.plans, specs, Vec::new()).plan;
    let run = launch(&mut company.plans, plan).started[0].child;

    let specs = vec![
        given("pick", "pick the apples", worker),
        given("press", "press the juice", worker),
    ];
    let its_cut = cut(specs, vec![on("pick", ALPHA), on("press", BETA)]);
    company.hand(run, verbs::CUT, &its_cut);
    company.goes_on();
    let rows = company.plans.stored().into_iter();
    let cuts = rows.filter(|(_, row)| row.kind == kinds::PLAN);
    let mut cuts = cuts.filter_map(|(key, _)| Id::from_stored(&key.key));
    let own = cuts.find(|id| *id != plan).expect("the lead's own cut");
    company.hand(run, verbs::APPLY, &PlanRef { plan: own });
    company.hand(run, verbs::LAUNCH, &launch_args(own));
    company.goes_on();

    let launches = company.plans.plan(None, own).launches;
    let [launch] = &launches[..] else {
        panic!("the lead launched its own cut: {launches:?}")
    };
    assert_eq!(launch.by, lead.id);
    let workers = launch.children.iter().map(|started| {
        let asked = company.asked(started.child);
        let task = started.task;
        company.hand(started.child, TAKE, &TaskRef { task });
        company.hand(started.child, FINISH, &finish(task, asked.answer));
        (asked.model, asked.run.child.and_then(|start| start.parent))
    });
    let workers: Vec<_> = workers.collect();
    let expected = [ALPHA, BETA].map(|model| (model.to_owned(), Some(run)));
    assert_eq!(workers, expected, "two workers of the lead's run");
    company.goes_on();
    let taken = company.ends(worker, &TAKE).into_iter().map(|(end, _)| end);
    assert_eq!(taken.collect::<Vec<_>>(), [ReceiptEnd::Applied; 2]);
    let narrowed = (ReceiptEnd::Refused, Some(Name::new("gate.run_narrowed")));
    assert_eq!(company.ends(worker, &FINISH), [narrowed.clone(), narrowed]);
    for started in &launch.children {
        assert_eq!(company.plans.task_seen(started.task).result, None);
    }
}

/// What a launch says of a child is what the child's seat is handed. A child of a chosen model or team that had to wait
/// starts from the version its launch was opened with, whatever was saved since.
#[test]
fn a_launch_answers_with_task_definition_version_model_and_shape() {
    let mut company = Company::open();
    let next = |company: &mut Company, writer: Agent, name: &str| {
        let fields = definition_on(name, &[ALPHA, BETA], &[]);
        company.admitted(Some(writer), fields)
    };
    let writer = company.agent("the writer", &[ALPHA, BETA], &[]);
    let writer = next(&mut company, writer, "the second writer");
    let critic = company.agent("the critic", &[BETA], &[]);
    let mut later = given("later", "word the label", writer);
    later.waits_on = vec!["plain".into()];
    let specs = vec![
        given("plain", "dig the trenches", writer),
        given("model", "draw the box", writer),
        spec("team", "name the new variety", &[]),
        spec("nobody", "ring the bell", &[]),
        later,
    ];
    let both = TaskChoice {
        model: Some(BETA.into()),
        ..by_a_team("team", "ceo_decides:2", &[writer, critic])
    };
    let chosen = vec![on("model", BETA), both, on("later", ALPHA)];
    let Applied { plan, tasks, .. } = planned(&mut company.plans, specs, chosen);
    let first = launch(&mut company.plans, plan);
    next(&mut company, writer, "the third writer");
    company.plans.finish(tasks[0]);
    let again = launch(&mut company.plans, plan);
    assert_eq!((first.waiting, again.waiting), (1, 0));
    assert_eq!(again.started[..4], first.started, "none is started twice");

    company.goes_on();
    let expected = [
        (0, writer, None, "solo"),
        (1, writer, Some(BETA), "solo"),
        (2, writer, Some(BETA), "ceo_decides:2"),
        (2, critic, Some(BETA), "ceo_decides:2"),
        (4, writer, Some(ALPHA), "solo"),
    ];
    assert_eq!(again.started.len(), expected.len());
    for (child, (task, agent, model, shape)) in again.started.iter().zip(expected) {
        let VersionRef {
            definition,
            version,
        } = agent.made;
        let said = Started {
            task: tasks[task],
            definition: Some(definition),
            version: Some(version),
            model: model.map(String::from),
            shape: shape.into(),
            ..child.clone()
        };
        assert_eq!(*child, said);
        let asked = company.asked(child.child);
        let start = asked.run.child.expect("the run of a child");
        let handed = (start.definition, start.version, start.prompt);
        assert_eq!(handed, (definition, version, task_row(tasks[task])));
        // Where the cut chose none, the first of the house's.
        assert_eq!(asked.model, model.unwrap_or(ALPHA));
    }
}

/// The start that is sent is the plain one byte for byte: the fixture reads no other.
#[test]
fn a_cut_that_names_neither_model_nor_shape_launches_as_before() {
    let mut plans = Plans::open();
    let writer = plans.saved_definition("the writer");
    let mut digging = spec("plain", "dig the trenches", &[]);
    digging.definition = Some(writer);
    let specs = vec![digging, spec("nobody", "ring the bell", &[])];
    let plan = plans.cut(None, &cut_of("the orchard", None, specs));
    let tasks = plans.apply(None, plan).tasks;
    let started = launch(&mut plans, plan).started;
    let [child] = &started[..] else {
        panic!("one task names a definition: {started:?}")
    };
    let how = (child.model.as_deref(), child.shape.as_str(), child.team);
    assert_eq!(how, (None, "solo", None));
    assert_eq!(plans.rows_of(kinds::TEAM.as_str()), 0);
    let sent: Vec<SpawnArgs> = plans.vault.rows_of(&dispatch_fixture::RUN);
    let id = Id::of(purposes::CHILD, &[&plan.to_stored(), b"plain"]);
    let before = SpawnArgs {
        definition: writer,
        version: None,
        need: need(),
        prompt: task_row(tasks[0]),
        narrowing: None,
        id: Some(id),
    };
    assert_eq!(sent, [before]);
}
