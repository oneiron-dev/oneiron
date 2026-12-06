//! The pack `git` in a real, rooted vault through the base host, beside the REAL pack `code` that holds the
//! repository. No git process runs: the half of the gate that drives a stock git client waits for the organ's host
//! and G3. What each test proves is the part of its sentence its name says.

mod gate;
mod owed;

use core_gate::host::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_secret::KeyHandle;
use pack_code_history::forms::{Kept, RegisterArgs, RepositoryNamed};
use pack_git_bridge::forms::{LfsPut, LfsPutArgs, OriginMoveArgs, OriginMoved, PushArgs, RefUpdate, RefsArgs, RefsSeen};
use pack_git_bridge::{body, declaration, verbs};
use proofs_host::{Build, Vault, decode};
use serde::Serialize;
use serde::de::DeserializeOwned;

const TEST: Purpose = Purpose::new("git.real_vault_test");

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

/// A git id made from a number: 40 lower-case hex characters, never the null id.
pub fn oid(n: u8) -> String {
    format!("{:040x}", u128::from(n) + 0xabc0)
}

/// A rooted vault with the real pack `code` and this one, each installed by the core's verb.
pub fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(pack_code_history::declaration(), pack_code_history::body()).with_pack(declaration(), body()));
    vault.install(&pack_code_history::declaration());
    vault.install(&declaration());
    vault
}

/// A repository at home kept in the vault, its origin set by the Owner (number 1). No commit is here: what brings
/// a commit's objects (the export, a push's pack) waits for G32 and G3, so no ref can stand in this build.
pub fn repository(vault: &mut Vault) -> Id {
    let named: RepositoryNamed = owner(vault, pack_code_history::verbs::REPO_REGISTER, &RegisterArgs { name: "a repository".into(), kept: Kept::InVault, came_from: String::new() });
    let moved: OriginMoved = owner(vault, verbs::ORIGIN_MOVE, &OriginMoveArgs { repository: named.repository, machine: id("the first machine") });
    assert_eq!(moved.number, 1);
    named.repository
}

pub fn update(name: &str, old: Option<u8>, new: Option<u8>) -> RefUpdate {
    RefUpdate { name: name.to_owned(), old_oid: old.map(oid), new_oid: new.map(oid) }
}

pub fn push(vault: &mut Vault, repository: Id, expect_origin: u64, moves: Vec<RefUpdate>) -> CallAnswer {
    call(vault, None, verbs::PUSH, &PushArgs { repository, expect_origin, moves }, home())
}

/// The refs as the Owner reads them at home, by name.
pub fn refs(vault: &mut Vault, repository: Id) -> Vec<(String, String)> {
    seen(vault, repository).refs.into_iter().map(|row| (row.name, row.oid)).collect()
}

/// The origin and the refs as the Owner reads them at home.
pub fn seen(vault: &mut Vault, repository: Id) -> RefsSeen {
    owner(vault, verbs::REFS, &RefsArgs { repository })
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

/// git's id of a large file: the SHA-256 of its bytes, in hex.
pub fn lfs_oid(bytes: &[u8]) -> String {
    pack_git_bridge::lfs_batch_wire::LfsOid::digest(bytes).to_hex()
}

/// The Owner puts a large file into `repository`, claiming `oid` and `size`.
pub fn lfs_put(vault: &mut Vault, repository: Id, oid: String, size: u64, bytes: &[u8]) -> CallAnswer {
    call(vault, None, verbs::LFS_PUT, &LfsPutArgs { repository, oid, size, bytes: bytes.to_vec() }, home())
}

/// The Owner puts a large file whose claim is true; it answers whether it was new.
pub fn lfs_put_true(vault: &mut Vault, repository: Id, bytes: &[u8]) -> bool {
    let put: LfsPut = done_as(lfs_put(vault, repository, lfs_oid(bytes), bytes.len() as u64, bytes));
    put.created
}

/// The sentence a refused act's refusal says.
pub fn refusal_text(answer: &CallAnswer) -> String {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal.why.clone(),
        other => panic!("the act was not refused: {other:?}"),
    }
}
