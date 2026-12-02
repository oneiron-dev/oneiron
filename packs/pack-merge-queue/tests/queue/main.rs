//! The merge queue in a real, rooted vault through the base host: what of its gate (the brief, section 6) holds
//! today. The rows and the verbs that only `code-history` has come from a small test pack in its place
//! (`code_stand_in`): a sentence that needs a real commit is NOT PASSED in the pack's notes, whatever passes here.

mod check_filler;
mod code_stand_in;
mod gate;
mod held_moves;
mod step;

use code_stand_in::{CodeStandIn, POINTER_ADVANCE, POINTER_READ, PointerAdvanceArgs, PointerAdvanced, PointerReadArgs, PointerRow, REGISTER, RegisterArgs};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_secret::KeyHandle;
use serde::Serialize;
use serde::de::DeserializeOwned;
use core_pack_api::rows::scope::Moment;
use pack_merge_queue::forms::{EnterArgs, HoldArgs, Status, StatusArgs};
use pack_merge_queue::{body, declaration, verbs};
use proofs_host::{Build, Vault, decode};

const TEST: Purpose = Purpose::new("queue.real_vault_test");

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

/// The commit the repository's two pointers name at the start.
pub fn base() -> Id {
    id("the base commit")
}

/// A rooted vault with the stand-in of `code-history`, the real pack `tasks` (the queue's Grant names its verb
/// `tasks.create`, and a build refuses a Grant that names a power nobody in it declares) and this pack, each
/// installed by the core's verb.
pub fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(code_stand_in::declaration(), CodeStandIn::new()).with_pack(pack_tasks::declaration(), pack_tasks::body()).with_pack(declaration(), body()));
    vault.install(&code_stand_in::declaration());
    vault.install(&pack_tasks::declaration());
    vault.install(&declaration());
    vault
}

/// A repository at home whose head and green name the base commit.
pub fn repository(vault: &mut Vault) -> Id {
    let repository: Id = owner(vault, REGISTER, &RegisterArgs { name: "a repository".into() });
    for pointer in ["head", "green"] {
        let _: PointerAdvanced = owner(vault, POINTER_ADVANCE, &PointerAdvanceArgs { repository, pointer: pointer.into(), expected: None, to: base() });
    }
    repository
}

pub fn change(repository: Id, name: &str, symbols: &[Id], made_by_try: Option<Id>) -> EnterArgs {
    EnterArgs { repository, change: id(name), base: base(), files: vec![id(&format!("the file of {name}"))], symbols: symbols.to_vec(), made_by_try, made_by_task: None }
}

/// A REAL try of the real pack `tasks` at the repository's project: a task that the Owner (`None`) or a person
/// with their own key makes and takes. It answers the task and its open try, as `tasks.get` reads them. A verb of
/// `tasks` acts at the call's place: its frame names none.
pub fn a_try(vault: &mut Vault, who: Option<&KeyHandle>, line: &str) -> (Id, Id) {
    use pack_tasks::forms as tasks;
    let mut call = |verb: Name, args: Vec<u8>| vault.call(who.cloned(), verb, ActInput { args, ..ActInput::default() }, home());
    let brief = tasks::Brief { objective: "A change of the repository.".into(), intent: String::new(), limits: Vec::new(), read_first: Vec::new(), done_means: Vec::new(), ask_when: Vec::new() };
    let create = tasks::CreateArgs { line: line.into(), role: pack_tasks::tree::Role::Task, brief, parent: None, waits_on: Vec::new(), due: None, type_ref: None, assignee: None, open_to_take: Some(true), watch: false, origin: None, written_from: Vec::new() };
    let created: tasks::Created = done_as(call(pack_tasks::verbs::CREATE, postcard::to_allocvec(&create).expect("plain data")));
    let of_it = postcard::to_allocvec(&tasks::TaskRef { task: created.task }).expect("plain data");
    let _: tasks::Moved = done_as(call(pack_tasks::verbs::TAKE, of_it.clone()));
    let seen: tasks::TaskSeen = done_as(call(pack_tasks::verbs::GET, of_it));
    (created.task, seen.attempt.expect("the take opened a try"))
}

/// The moment the holds of these tests end at: far after every test's clock. Its caller hands a hold its time.
pub const HOLDS_END: Moment = Moment(4_102_444_800_000);

/// The hold of the try `of` (a task and its open try) on `symbols`, ending at [`HOLDS_END`].
pub fn hold_of(repository: Id, of: (Id, Id), symbols: &[Id]) -> HoldArgs {
    HoldArgs { repository, task: of.0, held_by_try: of.1, symbols: symbols.to_vec(), until: Some(HOLDS_END) }
}

/// The change `name` of the try `of`, proved by its task.
pub fn change_of(repository: Id, name: &str, symbols: &[Id], of: (Id, Id)) -> EnterArgs {
    EnterArgs { made_by_try: Some(of.1), made_by_task: Some(of.0), ..change(repository, name, symbols, None) }
}

pub fn status(vault: &mut Vault, repository: Id) -> Status {
    owner(vault, verbs::STATUS, &StatusArgs { repository })
}

/// The pointer's row at the stand-in: the commit it names and how often it moved.
pub fn pointer(vault: &mut Vault, repository: Id, pointer: &str) -> PointerRow {
    let row: Option<PointerRow> = owner(vault, POINTER_READ, &PointerReadArgs { repository, pointer: pointer.into() });
    row.expect("the pointer names a commit")
}

/// Ticks a second and a half apart: the queue's own work takes its next step after `queue.drive.every`.
pub fn run(vault: &mut Vault, ticks: usize) {
    for _ in 0..ticks {
        vault.tick_after(1_500);
    }
}

/// The same ticks as [`run`], and the words the receipts of their acts ended in, in order.
pub fn run_and_words(vault: &mut Vault, ticks: usize) -> Vec<String> {
    (0..ticks).flat_map(|_| vault.tick_after(1_500).receipts).filter_map(|receipt| receipt.word.map(|word| word.to_string())).collect()
}

/// The frame of a call of a verb that reads its place from the input: the place is named in it.
pub fn frame<T: Serialize>(args: &T, place: Place) -> ActInput {
    ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

/// The Owner's call at the repository's project, as the Gate answers it.
pub fn owner_answer<T: Serialize>(vault: &mut Vault, verb: Name, args: &T) -> CallAnswer {
    vault.owner_frame(verb, frame(args, home()), home())
}

/// The Owner's call at the repository's project, done.
pub fn owner<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T) -> O {
    done_as(owner_answer(vault, verb, args))
}

/// A person's call with their own key, at `place`.
pub fn call_as<T: Serialize>(vault: &mut Vault, key: &KeyHandle, verb: Name, args: &T, place: Place) -> CallAnswer {
    vault.call(Some(key.clone()), verb, frame(args, place), place)
}

pub fn done_as<T: DeserializeOwned>(answer: CallAnswer) -> T {
    match answer {
        CallAnswer::Done { output, .. } => decode(&output),
        other => panic!("the act was not applied: {other:?}"),
    }
}
