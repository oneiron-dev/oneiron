//! The artifacts pack in a real, rooted vault through the base host and the Gate (`proofs-host`): the sentences of
//! its gate, each one test named as the sentence, and the four every pack owes. ONE test binary.

mod gate;
mod owed;
mod restore;
mod sketches;
mod trees;

use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_artifacts::forms::*;
use pack_artifacts::{body, declaration, file_key, verbs};
use proofs_host::{Build, Vault};

const TEST: Purpose = Purpose::new("artifacts.gate_tests");

/// A world of the vault for content.
pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

/// Another world: a reader with the power there is still not a reader of `home`.
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"elsewhere"]))
}

/// A rooted vault with the pack, installed with the core's verb and one tick: nothing by hand.
pub fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

pub fn text_file(file: Option<Id>, text: &str) -> Upload {
    Upload { file, name: "notes.txt".into(), media_type: "text/plain".into(), bytes: text.as_bytes().to_vec(), fork_from: None, made_from: None, bytes_b64: None }
}

/// The Owner uploads a text and answers the file's key and what the upload said.
pub fn uploaded(vault: &mut Vault, file: Option<Id>, text: &str) -> (RowKey, Uploaded) {
    let uploaded: Uploaded = vault.owner(verbs::UPLOAD, &text_file(file, text), home());
    (file_key(uploaded.file), uploaded)
}

/// The whole bytes of one version, as `artifacts.read` gives them to the Owner.
pub fn read_whole(vault: &mut Vault, artifact: &RowKey, version: Option<u64>) -> BytesRead {
    vault.owner(
        verbs::READ,
        &ReadAsked {
            artifact: artifact.clone(),
            version,
            from: 0,
            len: None,
            encoding: None,
        },
        home(),
    )
}

/// The frame of a call with these arguments and nothing else.
pub fn frame_of<T: serde::Serialize>(args: &T) -> ActInput {
    ActInput { args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

/// The word a call was refused with.
pub fn word(answer: CallAnswer) -> Name {
    proofs_host::refused(answer).word
}
