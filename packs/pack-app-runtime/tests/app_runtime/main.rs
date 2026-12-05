//! The app pack in a real, rooted vault through the base host and the Gate (`proofs-host`), beside the artifacts
//! pack whose artifact it serves: the sentences of its gate that the core can pass today, each one test named as
//! the sentence, and the four every pack owes. ONE test binary.

mod gate;
mod guest;

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_app_runtime::forms::{AppNamed, AppRequest, BackendRow, BackendState, Enable, Handler, Header, StateSeen};
use pack_app_runtime::{app_prefix, kinds, verbs};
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

/// The build of a test's vault: the artifacts pack and this one. Its host hands the vault no runner of guests.
pub fn build() -> Build {
    Build::default().with_pack(pack_artifacts::declaration(), pack_artifacts::body()).with_pack(pack_app_runtime::declaration(), pack_app_runtime::body())
}

/// A rooted vault of [`build`], each pack installed with the core's verb and a tick.
pub fn vault() -> Vault {
    vault_of(build())
}

/// A rooted vault of `build`, each pack installed with the core's verb and a tick.
pub fn vault_of(build: Build) -> Vault {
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

/// The app's state as the Owner reads it.
pub fn state(vault: &mut Vault, artifact: &RowKey) -> Vec<StateSeen> {
    vault.owner(verbs::STATE_READ, &AppNamed { artifact: artifact.clone() }, home())
}

/// The `app.backend` row of `artifact` as it is STORED in the closed vault (no verb writes or reads it on the way),
/// then the vault opened again.
pub fn stored_backend(vault: &mut Vault, artifact: &RowKey) -> Option<BackendRow> {
    let key = RowKey::new(kinds::BACKEND, [app_prefix(artifact), b"/backend".to_vec()].concat());
    let row = vault.stored_rows().into_iter().find(|(stored, _)| stored == &key).map(|(_, row)| row);
    vault.reopen();
    row.map(|row| row.read_in_form::<BackendRow>().expect("a stored app.backend row reads in its form"))
}

/// A request of the app's owner: a query with a control pair of the router's, and a cookie of the host.
pub fn request(artifact: &RowKey) -> AppRequest {
    AppRequest {
        artifact: artifact.clone(),
        method: "GET".into(),
        path: "/count".into(),
        query: "channel=preview&n=1".into(),
        headers: vec![Header { name: "Cookie".into(), value: b"session=stand-in-cookie-0001".to_vec() }],
        body: Vec::new(),
    }
}

/// The word a call was refused with.
pub fn word(answer: CallAnswer) -> Name {
    proofs_host::refused(answer).word
}
