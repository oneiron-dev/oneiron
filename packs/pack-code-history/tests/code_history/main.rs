//! The code pack in a real, rooted vault through the base host and the Gate (`proofs-host`): the sentences of its
//! gate, each one test named as the sentence, and what every pack owes. ONE test binary.

mod commit_over_documents;
mod document_door;
mod gate;
mod hearer;
mod mends;
mod owed;
mod upgrade;
mod workspace_reads;

use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::BlobHash;
use pack_code_history::forms::*;
use pack_code_history::{body, declaration, verbs};
use proofs_host::{Build, Vault, decode, done};
use serde::Serialize;
use serde::de::DeserializeOwned;

const TEST: Purpose = Purpose::new("code.gate_tests");

/// The project the repository lives in.
pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

/// Another place: a reader with the power there is still no reader of `home`.
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"elsewhere"]))
}

/// A rooted vault with the pack, installed with the core's verb and one tick: nothing by hand.
pub fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

/// The frame of a call: every verb of the pack reads its place from the frame.
pub fn framed<T: Serialize>(args: &T, place: Place) -> ActInput {
    ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

/// The Owner's call at `home`, the Gate's answer as it is.
pub fn asked<T: Serialize>(vault: &mut Vault, verb: Name, args: &T) -> CallAnswer {
    vault.owner_frame(verb, framed(args, home()), home())
}

/// The Owner's call at `home` that is done: its output.
pub fn call<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T) -> O {
    decode(&done(asked(vault, verb.clone(), args), &verb).0)
}

/// The word a call was refused with.
pub fn word(answer: CallAnswer) -> Name {
    proofs_host::refused(answer).word
}

pub fn files(of: &[(&str, &str)]) -> Vec<FileBytes> {
    of.iter().map(|(path, text)| FileBytes { path: (*path).to_owned(), mode: 0o100_644, bytes: text.as_bytes().to_vec() }).collect()
}

/// The tree map of files, by hash only.
pub fn hashes(of: &[(&str, &str)]) -> TreeMap {
    of.iter().map(|(path, text)| ((*path).to_owned(), TreePath::Bytes { hash: BlobHash::of(text.as_bytes()).0, bytes: text.len() as u64, mode: 0o100_644 })).collect()
}

/// A repository kept in the vault, registered by the Owner at `home`.
pub fn repository(vault: &mut Vault) -> Id {
    let named: RepositoryNamed = call(vault, verbs::REPO_REGISTER, &RegisterArgs { name: "engine".into(), kept: Kept::InVault, came_from: String::new() });
    named.repository
}

pub fn commit(vault: &mut Vault, repository: Id, parent: Option<Id>, message: &str, of: &[(&str, &str)]) -> Id {
    let recorded: CommitRecorded = call(vault, verbs::COMMIT_RECORD, &CommitRecordArgs { repository, parent, message: message.into(), tree: TreeHanded::Files(files(of)), evidence: Vec::new() });
    recorded.commit
}

pub fn advance_args(repository: Id, pointer: &str, expected: Option<Id>, to: Id) -> PointerAdvanceArgs {
    PointerAdvanceArgs { repository, pointer: pointer.into(), expected, to }
}

pub fn advance(vault: &mut Vault, repository: Id, pointer: &str, expected: Option<Id>, to: Id) -> PointerAdvanced {
    call(vault, verbs::POINTER_ADVANCE, &advance_args(repository, pointer, expected, to))
}

pub fn pointer(vault: &mut Vault, repository: Id, pointer: &str) -> Option<PointerSeen> {
    call(vault, verbs::POINTER_READ, &PointerReadArgs { repository, pointer: pointer.into() })
}

pub fn tree_at(vault: &mut Vault, repository: Id, at: At) -> (CommitSeen, TreeMap) {
    match call(vault, verbs::READ, &ReadArgs { repository, at, what: ReadWhat::Tree }) {
        ReadAnswer::Tree { commit, tree } => (commit, tree),
        other => panic!("a tree was asked for: {other:?}"),
    }
}

/// The whole bytes of one path at a commit, as `code.read` gives them to the Owner.
pub fn file_at(vault: &mut Vault, repository: Id, commit: Id, path: &str) -> Vec<u8> {
    match call(vault, verbs::READ, &ReadArgs { repository, at: At::Commit(commit), what: ReadWhat::File { path: path.into(), from: 0, len: u64::MAX } }) {
        ReadAnswer::File { bytes, total, .. } => {
            assert_eq!(bytes.len() as u64, total);
            bytes
        }
        other => panic!("a file was asked for: {other:?}"),
    }
}
