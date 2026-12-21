//! The read forms' added fields, through the installed tasks pack and the Gate:
//! a waiting question's `until`, and a task's row `key` and `done_at`.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use pack_tasks::forms::{
    AnswerArgs, Answered, AskArgs, AskOption, AskSpec, Asked, CreateArgs, Created, Decide,
    DefaultBranch, FinishArgs, ListArgs, Moved, NoteArgs, Outcome, QuestionSeen, QuestionsArgs,
    QuestionsSeen, Role, SteerArgs, Steered, TaskRef, TaskSeen, TaskState, TasksSeen, TreeArgs,
};
use pack_tasks::{body, declaration, verbs};
use proofs_host::{Build, Vault};

const HOUR_MS: u64 = 3_600_000;

fn project() -> Place {
    Place::whole_world(Id::of(Purpose::new("tasks.tests"), &[b"project"]))
}

fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

fn get(vault: &mut Vault, task: Id) -> TaskSeen {
    vault.owner(verbs::GET, &TaskRef { task }, project())
}

fn list(vault: &mut Vault) -> TasksSeen {
    vault.owner(verbs::LIST, &ListArgs::default(), project())
}

fn tree(vault: &mut Vault) -> TasksSeen {
    vault.owner(verbs::TREE, &TreeArgs::default(), project())
}

fn question(vault: &mut Vault, ask: Id) -> QuestionSeen {
    let seen: QuestionsSeen = vault.owner(
        verbs::QUESTIONS,
        &QuestionsArgs {
            asker: None,
            open_only: false,
        },
        project(),
    );
    seen.questions
        .into_iter()
        .find(|one| one.ask == ask)
        .expect("the ask is among the questions")
}

fn create(vault: &mut Vault, args: &CreateArgs) -> Id {
    let made: Created = vault.owner(verbs::CREATE, args, project());
    made.task
}

fn spec(who: Id, until: Option<Moment>, what: &str) -> AskSpec {
    let option = |id: &str, then: &str| AskOption {
        id: id.to_string(),
        then: then.to_string(),
    };
    AskSpec {
        what: what.to_string(),
        options: vec![option("yes", "the work goes on"), option("no", "it stops")],
        rec: None,
        who: vec![who],
        need: 0,
        decide: Some(Decide::First),
        until,
        default: DefaultBranch::Hold,
        consult: false,
        about: None,
    }
}

fn ask(vault: &mut Vault, who: Id, until: Option<Moment>, what: &str) -> Id {
    let asked: Asked = vault.owner(
        verbs::ASK,
        &AskArgs {
            task: None,
            spec: spec(who, until, what),
        },
        project(),
    );
    assert_eq!(asked.state, TaskState::Asked);
    asked.ask
}

fn in_list<'a>(seen: &'a TasksSeen, task: Id) -> &'a TaskSeen {
    seen.tasks
        .iter()
        .map(|(_, one)| one)
        .find(|one| one.task == task)
        .expect("the task is in the list")
}

/// The moment of the vault's next call: each call steps its clock 10 ms on.
fn next_moment(vault: &Vault) -> Moment {
    Moment(vault.now() + 10)
}

fn assert_key(seen: &TaskSeen) {
    assert_eq!(seen.key, RowKey::by_id(TABLE_ENTITY, seen.task));
}

#[test]
fn a_waiting_question_carries_its_until_and_a_settled_one_carries_none() {
    let mut vault = installed();
    let bea = vault.let_in("Bea", Some(project()));
    let bea_id: Id = bea.person.into();
    let until = Moment(vault.now() + HOUR_MS);
    let waiting = ask(&mut vault, bea_id, Some(until), "plant this week?");
    let open_ended = ask(&mut vault, bea_id, None, "plant at all?");

    let seen = question(&mut vault, waiting);
    assert_eq!((seen.state, seen.until), (TaskState::Asked, Some(until)));
    let seen = question(&mut vault, open_ended);
    assert_eq!((seen.state, seen.until), (TaskState::Asked, None));

    let answered: Answered = vault.done_by(
        Some(bea.key),
        verbs::ANSWER,
        &AnswerArgs {
            ask: waiting,
            option: "yes".into(),
            evidence: Vec::new(),
            text: None,
        },
        project(),
    );
    assert_eq!(answered.state, TaskState::Settled);
    let seen = question(&mut vault, waiting);
    assert_eq!((seen.state, seen.until), (TaskState::Settled, None));
    assert_eq!(get(&mut vault, waiting).done_at, None);
}

#[test]
fn get_list_and_tree_each_carry_the_tasks_row_key() {
    let mut vault = installed();
    let goal = create(
        &mut vault,
        &CreateArgs {
            role: Role::Goal,
            ..CreateArgs::line("a kitchen garden")
        },
    );
    let milestone = create(
        &mut vault,
        &CreateArgs {
            role: Role::Milestone,
            parent: Some(goal),
            ..CreateArgs::line("beds ready by April")
        },
    );
    let task = create(
        &mut vault,
        &CreateArgs {
            parent: Some(milestone),
            ..CreateArgs::line("dig the first bed")
        },
    );

    for one in [goal, milestone, task] {
        assert_key(&get(&mut vault, one));
    }
    let listed = list(&mut vault);
    assert_eq!(listed.tasks.len(), 3);
    for (_, seen) in &listed.tasks {
        assert_key(seen);
    }
    let treed = tree(&mut vault);
    let ids: Vec<Id> = treed.tasks.iter().map(|(_, seen)| seen.task).collect();
    assert_eq!(ids, [goal, milestone, task]);
    for (_, seen) in &treed.tasks {
        assert_key(seen);
    }
}

#[test]
fn done_at_is_none_for_open_taken_and_failed_tasks() {
    let mut vault = installed();
    let bea = vault.let_in("Bea", Some(project()));
    let bea_id: Id = bea.person.into();

    let open = create(&mut vault, &CreateArgs::line("order the seed"));
    let seen = get(&mut vault, open);
    assert_eq!((seen.state, seen.done_at), (TaskState::Open, None));
    assert_ne!(seen.done_at, Some(Moment(0)));

    let taken = create(
        &mut vault,
        &CreateArgs {
            open_to_take: Some(true),
            ..CreateArgs::line("water the seedlings")
        },
    );
    let moved: Moved = vault.done_by(
        Some(bea.key),
        verbs::TAKE,
        &TaskRef { task: taken },
        project(),
    );
    assert_eq!(moved.state, TaskState::Taken);
    let seen = get(&mut vault, taken);
    assert_eq!((seen.state, seen.done_at), (TaskState::Taken, None));

    let failing = create(
        &mut vault,
        &CreateArgs {
            assignee: Some(bea_id),
            ..CreateArgs::line("order the netting")
        },
    );
    let moved: Moved = vault.owner(
        verbs::FAIL,
        &NoteArgs::new(failing, "no stock anywhere"),
        project(),
    );
    assert_eq!(moved.state, TaskState::Failed);
    let seen = get(&mut vault, failing);
    assert_eq!((seen.state, seen.done_at), (TaskState::Failed, None));
    assert_ne!(seen.done_at, Some(Moment(0)));

    let listed = list(&mut vault);
    for one in [open, taken, failing] {
        assert_eq!(in_list(&listed, one).done_at, None);
    }
}

#[test]
fn done_at_is_the_closing_moment_of_a_finish_and_of_a_steering_close() {
    let mut vault = installed();
    let bea = vault.let_in("Bea", Some(project()));

    let task = create(
        &mut vault,
        &CreateArgs {
            open_to_take: Some(true),
            ..CreateArgs::line("turn the compost")
        },
    );
    let moved: Moved = vault.done_by(Some(bea.key), verbs::TAKE, &TaskRef { task }, project());
    assert_eq!(moved.state, TaskState::Taken);
    let done_at = next_moment(&vault);
    let moved: Moved = vault.done_by(
        Some(bea.key),
        verbs::FINISH,
        &FinishArgs {
            task,
            attempt: None,
            result: "turned".into(),
            behind: None,
            judged: None,
        },
        project(),
    );
    assert_eq!(moved.state, TaskState::Done);
    let seen = get(&mut vault, task);
    assert_eq!((seen.state, seen.done_at), (TaskState::Done, Some(done_at)));
    let result = seen.result.as_ref().expect("a done task reads its result");
    assert_eq!(result.outcome, Outcome::Done);
    assert_eq!(in_list(&list(&mut vault), task).done_at, Some(done_at));

    let closed = create(&mut vault, &CreateArgs::line("mend the gate"));
    let closed_at = next_moment(&vault);
    let steered: Steered = vault.owner(
        verbs::STEER,
        &SteerArgs::Close {
            task: closed,
            reason: "mended by hand".into(),
        },
        project(),
    );
    assert_eq!(steered.state, TaskState::Done);
    let seen = get(&mut vault, closed);
    assert_eq!(
        (seen.state, seen.done_at),
        (TaskState::Done, Some(closed_at))
    );
    assert_eq!(in_list(&list(&mut vault), closed).done_at, Some(closed_at));
}
