//! agent-health in a real, rooted vault through the base host and the Gate: one test per sentence of its gate that
//! can pass on the core as it is (named as the sentence), and the four every pack owes. ONE test binary.

mod sentences;
mod style;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use pack_agent_health::forms::*;
use pack_agent_health::{body, declaration};
use pack_tasks::forms::{CreateArgs, Created, FinishArgs, TaskRef, TaskSeen};
use pack_tasks::verbs as tasks_verbs;
use proofs_host::{Build, LetIn, Vault, decode, done};

const TEST: Purpose = Purpose::new("health.gate_test");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"elsewhere"]))
}

pub fn vault_place() -> Place {
    core_vault::log::log_place()
}

/// A rooted vault with the pack `tasks` (whose tries are sealed) and this pack installed by the core's verb.
pub fn with_health() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(pack_tasks::declaration(), pack_tasks::body()).with_pack(declaration(), body()));
    vault.install(&pack_tasks::declaration());
    vault.install(&declaration());
    vault
}

/// A write by `who` (`None`: the Owner) that is done, confirmed by a person first when it is held (an agent's).
pub fn done_or_confirmed<A: serde::Serialize>(vault: &mut Vault, who: Option<&LetIn>, verb: Name, args: &A, place: Place) {
    let answer = match who {
        Some(who) => vault.call_as(&who.key, verb.clone(), args, place),
        None => vault.owner_answer(verb.clone(), args, place),
    };
    if matches!(answer, core_gate::types::CallAnswer::Held { .. }) {
        let (receipts, refusals) = vault.confirm_every_open_ask();
        assert!(receipts.iter().any(|r| r.verb == verb && r.word.is_none()) || refusals.is_empty(), "{verb}: {refusals:?}");
    } else {
        done(answer, &verb);
    }
}

/// A try of the real pack `tasks` that `doer` (`None`: the Owner) holds: the Owner makes a task at home assigned to
/// the doer and the doer accepts it. Answers the task and the try (`TaskSeen::attempt`).
pub fn an_open_try(vault: &mut Vault, doer: Option<&LetIn>, line: &str) -> (Id, Id) {
    an_open_try_at(vault, doer, line, home())
}

/// [`an_open_try`] at `place`.
pub fn an_open_try_at(vault: &mut Vault, doer: Option<&LetIn>, line: &str, place: Place) -> (Id, Id) {
    let assignee: Id = match doer {
        Some(doer) => doer.person.into(),
        None => vault.owner_person().into(),
    };
    let create = CreateArgs { assignee: Some(assignee), ..CreateArgs::line(line) };
    let task = vault.done_by::<_, Created>(None, tasks_verbs::CREATE, &create, place).task;
    done_or_confirmed(vault, doer, tasks_verbs::ACCEPT, &TaskRef { task }, place);
    let seen: TaskSeen = vault.done_by(None, tasks_verbs::GET, &TaskRef { task }, place);
    (task, seen.attempt.expect("the accept opens a try"))
}

/// The doer finishes its try: the result names the try and its writer.
pub fn finish(vault: &mut Vault, doer: Option<&LetIn>, task: Id) {
    finish_at(vault, doer, task, home());
}

pub fn finish_at(vault: &mut Vault, doer: Option<&LetIn>, task: Id, place: Place) {
    let finish = FinishArgs { task, attempt: None, result: "the chart is drawn".into(), behind: None, judged: None };
    done_or_confirmed(vault, doer, tasks_verbs::FINISH, &finish, place);
}

/// The seal's input for a try `doer` ended (`None`: the Owner), of three objectives as [`confession`] gives them.
pub fn ended_try(vault: &mut Vault, doer: Option<&LetIn>, try_name: &str, doubt: bool) -> ConfessArgs {
    ended_try_at(vault, doer, try_name, doubt, home())
}

/// [`ended_try`] at `place`.
pub fn ended_try_at(vault: &mut Vault, doer: Option<&LetIn>, try_name: &str, doubt: bool, place: Place) -> ConfessArgs {
    let (task, try_id) = an_open_try_at(vault, doer, try_name, place);
    finish_at(vault, doer, task, place);
    ConfessArgs { try_id, task, ..confession(try_name, doubt) }
}

pub fn a_try(name: &str) -> Id {
    Id::of(TEST, &[b"try", name.as_bytes()])
}

/// A seal of three objectives: one met, one with a flaw admitted, one with a doubt when `doubt` is true; its task and
/// try are made up (no task holds them): [`ended_try`] gives a real one.
pub fn confession(try_name: &str, doubt: bool) -> ConfessArgs {
    let said = |objective: &str, flaw: Option<&str>, doubt: Option<&str>| ObjectiveSaid {
        objective: objective.into(),
        flaw: flaw.map(Into::into),
        doubt: doubt.map(Into::into),
    };
    let objectives = if doubt {
        vec![said("render the zephyrquill chart", None, None), said("cite each source", None, Some("one zephyrquill source may be stale"))]
    } else {
        vec![said("render the zephyrquill chart", None, None)]
    };
    ConfessArgs { try_id: a_try(try_name), objectives, result: Id::of(TEST, &[b"result", try_name.as_bytes()]), task: a_try(try_name) }
}

/// A write of the Owner's that is done: its answer.
pub fn owner_write<A: serde::Serialize, O: serde::de::DeserializeOwned>(vault: &mut Vault, verb: Name, args: &A, place: Place) -> O {
    let answer = vault.owner_answer(verb.clone(), args, place);
    decode(&done(answer, &verb).0)
}

/// One day and a little: the next firing of both jobs.
pub const NEXT_DAY_MS: u64 = 86_400_000 + 1_000;
