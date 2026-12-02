//! The merge queue in a real, rooted vault through the base host: what of its gate (the brief, section 6) holds
//! today. The rows and the verbs that only `code-history` has come from a small test pack in its place
//! (`code_stand_in`): a sentence that needs a real commit is NOT PASSED in the pack's notes, whatever passes here.

mod check_filler;
mod code_stand_in;
mod gate;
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
use pack_merge_queue::forms::{EnterArgs, Status, StatusArgs};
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
    EnterArgs { repository, change: id(name), base: base(), files: vec![id(&format!("the file of {name}"))], symbols: symbols.to_vec(), made_by_try }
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
