//! The app pack in a real, rooted vault through the base host and the Gate (`proofs-host`), beside the artifacts
//! pack whose artifact it serves: the sentences of its gate that the core can pass today, each one test named as
//! the sentence, and the four every pack owes. ONE test binary.

mod gate;

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_app_runtime::forms::{AppNamed, BackendState, Enable, Handler, StateSeen, StateSwap, StateSwapAsked, StateWritten};
use pack_app_runtime::verbs;
use proofs_host::{Build, Vault};

const TEST: Purpose = Purpose::new("app.gate_tests");

/// A world of the vault for content.
pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

/// Another world: the Owner calling there is not shown an artifact of `home`.
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"elsewhere"]))
}

/// A rooted vault with the artifacts pack and this one, each installed with the core's verb and a tick.
pub fn vault() -> Vault {
    let build = Build::default()
        .with_pack(pack_artifacts::declaration(), pack_artifacts::body())
        .with_pack(pack_app_runtime::declaration(), pack_app_runtime::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_artifacts::declaration());
    vault.install(&pack_app_runtime::declaration());
    vault
}

/// The Owner uploads a page through `artifacts`: the artifact's row key and the file's id.
pub fn artifact(vault: &mut Vault, text: &str) -> (RowKey, Id) {
    let upload = pack_artifacts::forms::Upload {
        file: None,
        name: "index.html".into(),
        media_type: "text/html".into(),
        bytes: text.as_bytes().to_vec(),
        fork_from: None,
        made_from: None,
    };
    let uploaded: pack_artifacts::forms::Uploaded = vault.owner(pack_artifacts::verbs::UPLOAD, &upload, home());
    (pack_artifacts::file_key(uploaded.file), uploaded.file)
}

/// The Owner turns the server side of `artifact` on with this handler.
pub fn enable(vault: &mut Vault, artifact: &RowKey, path: &str, code: &[u8]) -> BackendState {
    let handler = Handler { path: path.into(), code: code.to_vec() };
    vault.owner(verbs::ENABLE, &Enable { artifact: artifact.clone(), handler: Some(handler) }, home())
}

/// The Owner's compare-and-set of one key.
pub fn swap(vault: &mut Vault, artifact: &RowKey, key: &str, expected: u64, value: &[u8]) -> CallAnswer {
    let swap = StateSwap { key: key.into(), expected, value: value.to_vec() };
    vault.owner_answer(verbs::STATE_COMPARE_AND_SET, &StateSwapAsked { artifact: artifact.clone(), swap }, home())
}

/// The app's state as the Owner reads it.
pub fn state(vault: &mut Vault, artifact: &RowKey) -> Vec<StateSeen> {
    vault.owner(verbs::STATE_READ, &AppNamed { artifact: artifact.clone() }, home())
}

/// What a done write answered.
pub fn written(answer: CallAnswer) -> StateWritten {
    let (output, _) = proofs_host::done(answer, &verbs::STATE_COMPARE_AND_SET);
    pack_app_runtime::forms::read(&output).expect("a compare-and-set answers its form")
}

/// The word a call was refused with.
pub fn word(answer: CallAnswer) -> Name {
    proofs_host::refused(answer).word
}
