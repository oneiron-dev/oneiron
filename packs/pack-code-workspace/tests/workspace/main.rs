//! The pack `workspace` in a real, rooted vault through the base host, beside the REAL packs it leans on: `tasks`
//! (the try that holds an area) and `code` (the repository and the change). No filler of `workspace.form` is
//! installed: plain files wait for G38 and `git-bridge` is not built, so every fill and every save is refused by
//! the real port. What each test proves is the part of its sentence its name says.

mod gate;
mod owed;

use core_gate::host::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_secret::KeyHandle;
use pack_code_history::forms::{CommitRecordArgs, CommitRecorded, FileBytes, Kept, RegisterArgs, RepositoryNamed, TreeHanded};
use pack_code_workspace::forms::{AreaNamed, AreaRow, ListArgs, OpenArgs};
use pack_code_workspace::{body, declaration, verbs};
use proofs_host::{Build, Vault, decode};
use serde::Serialize;
use serde::de::DeserializeOwned;

const TEST: Purpose = Purpose::new("workspace.real_vault_test");

pub fn id(text: &str) -> Id {
    Id::of(TEST, &[text.as_bytes()])
}

/// The repository's project.
pub fn home() -> Place {
    Place::whole_world(id("home world"))
}

pub fn elsewhere() -> Place {
    Place::whole_world(id("another world"))
}

/// A rooted vault with the real packs `tasks` and `code` and this one, each installed by the core's verb.
pub fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(pack_tasks::declaration(), pack_tasks::body()).with_pack(pack_code_history::declaration(), pack_code_history::body()).with_pack(declaration(), body()));
    vault.install(&pack_tasks::declaration());
    vault.install(&pack_code_history::declaration());
    vault.install(&declaration());
    vault
}

/// A repository at home kept in the vault, and its first commit of three files.
pub fn repository(vault: &mut Vault) -> (Id, Id) {
    let named: RepositoryNamed = owner(vault, pack_code_history::verbs::REPO_REGISTER, &RegisterArgs { name: "a repository".into(), kept: Kept::InVault, came_from: String::new() });
    let files = ["src/lib.rs", "src/main.rs", "README.md"].iter().map(|path| FileBytes { path: (*path).into(), mode: 0o100644, bytes: format!("the bytes of {path}\n").into_bytes() }).collect();
    let recorded: CommitRecorded = owner(vault, pack_code_history::verbs::COMMIT_RECORD, &CommitRecordArgs { repository: named.repository, parent: None, message: "first".into(), tree: TreeHanded::Files(files), evidence: Vec::new() });
    (named.repository, recorded.commit)
}

/// A REAL try of the pack `tasks` at home: a task open to take, made by the Owner (`None`) or a person with their
/// own key, and taken by `who`. It answers the task and its open try, as `tasks.get` reads them.
pub fn a_try(vault: &mut Vault, who: Option<&KeyHandle>, line: &str) -> (Id, Id) {
    use pack_tasks::forms as tasks;
    let create = tasks::CreateArgs { open_to_take: Some(true), ..tasks::CreateArgs::line(line) };
    let created: tasks::Created = done_as(tasks_call(vault, who, pack_tasks::verbs::CREATE, &create));
    (created.task, take(vault, who, created.task))
}

/// `who` takes the open task and answers the try opened.
pub fn take(vault: &mut Vault, who: Option<&KeyHandle>, task: Id) -> Id {
    use pack_tasks::forms as tasks;
    let _: tasks::Moved = done_as(tasks_call(vault, who, pack_tasks::verbs::TAKE, &tasks::TaskRef { task }));
    let seen: tasks::TaskSeen = done_as(tasks_call(vault, who, pack_tasks::verbs::GET, &tasks::TaskRef { task }));
    seen.attempt.expect("the take opened a try")
}

/// A task the Owner makes, open to take, taken by `who`: the task and the try.
pub fn a_try_taken_by(vault: &mut Vault, who: &KeyHandle, line: &str) -> (Id, Id) {
    use pack_tasks::forms as tasks;
    let create = tasks::CreateArgs { open_to_take: Some(true), ..tasks::CreateArgs::line(line) };
    let created: tasks::Created = done_as(tasks_call(vault, None, pack_tasks::verbs::CREATE, &create));
    (created.task, take(vault, Some(who), created.task))
}

/// The holder gives the try back: it ends, and the task is open to take again.
pub fn give_back(vault: &mut Vault, who: Option<&KeyHandle>, task: Id) {
    let _: pack_tasks::forms::Moved = done_as(tasks_call(vault, who, pack_tasks::verbs::GIVE_BACK, &pack_tasks::forms::NoteArgs { task, text: "given back".into(), attempt: None }));
}

/// A verb of `tasks` acts at the call's place: its frame names none.
fn tasks_call<T: Serialize>(vault: &mut Vault, who: Option<&KeyHandle>, verb: Name, args: &T) -> CallAnswer {
    vault.call(who.cloned(), verb, ActInput { args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }, home())
}

/// The caller `who` (the Owner for `None`) opens an area of `repository` at `commit` for its try of `task`.
pub fn open(vault: &mut Vault, who: Option<&KeyHandle>, repository: Id, commit: Id, task: Id) -> Id {
    let named: AreaNamed = done_as(call(vault, who, verbs::OPEN, &OpenArgs { repository, commit, task }, home()));
    named.area
}

pub fn list(vault: &mut Vault, who: Option<&KeyHandle>, repository: Id, place: Place) -> CallAnswer {
    call(vault, who, verbs::LIST, &ListArgs { repository }, place)
}

/// The area's row as the Owner reads it at home.
pub fn area(vault: &mut Vault, repository: Id, area: Id) -> AreaRow {
    let areas: Vec<AreaRow> = done_as(list(vault, None, repository, home()));
    areas.into_iter().find(|row| row.area == area).expect("the area is listed")
}

pub fn frame<T: Serialize>(args: &T, place: Place) -> ActInput {
    ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

/// A call of a verb that reads its place from the input, by `who` (the Owner for `None`), at `place`.
pub fn call<T: Serialize>(vault: &mut Vault, who: Option<&KeyHandle>, verb: Name, args: &T, place: Place) -> CallAnswer {
    match who {
        None => vault.owner_frame(verb, frame(args, place), place),
        Some(key) => vault.call(Some(key.clone()), verb, frame(args, place), place),
    }
}

pub fn owner<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T) -> O {
    done_as(call(vault, None, verb, args, home()))
}

pub fn done_as<T: DeserializeOwned>(answer: CallAnswer) -> T {
    match answer {
        CallAnswer::Done { output, .. } => decode(&output),
        other => panic!("the act was not applied: {other:?}"),
    }
}

/// The word a refused act ended in.
pub fn refused_word(answer: &CallAnswer) -> String {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal.word.to_string(),
        other => panic!("the act was not refused: {other:?}"),
    }
}
