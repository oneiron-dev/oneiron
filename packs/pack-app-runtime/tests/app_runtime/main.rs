//! The app pack in a real, rooted vault through the base host and the Gate (`proofs-host`), beside the artifacts
//! pack whose artifact it serves and a test filler whose artifacts pin trees: the sentences of its gate the core can
//! pass today, each one test named as the sentence, and the four every pack owes. ONE test binary.

mod gate;
mod guest;
mod trees;

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, Audience};
use pack_app_runtime::forms::{AppNamed, AppRequest, BackendRow, BackendState, Enable, Header, StateSeen};
use pack_app_runtime::{app_prefix, kinds, verbs};
use pack_artifacts::forms::{Pointer, Publish, Tier};
use proofs_host::{Build, Vault, done};
use std::collections::BTreeMap;

const TEST: Purpose = Purpose::new("app.gate_tests");

/// A world of the vault for content.
pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

/// Another world: the Owner calling there is not shown an artifact of `home`.
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"elsewhere"]))
}

/// The build of a test's vault: the artifacts pack, the test filler of trees, and this one. Its host hands the
/// vault no runner of guests.
pub fn build() -> Build {
    Build::default()
        .with_pack(pack_artifacts::declaration(), pack_artifacts::body())
        .with_pack(trees::declaration(), trees::body())
        .with_pack(pack_app_runtime::declaration(), pack_app_runtime::body())
}

/// A rooted vault of [`build`].
pub fn vault() -> Vault {
    vault_of(build())
}

/// A rooted vault of `build`, each pack installed with the core's verb and a tick, the test filler named by the
/// Owner as the filler of its trees.
pub fn vault_of(build: Build) -> Vault {
    let mut vault = Vault::open(build);
    vault.install(&pack_artifacts::declaration());
    vault.install(&trees::declaration());
    vault.install(&pack_app_runtime::declaration());
    let fillers = Value::Map(BTreeMap::from([
        (pack_artifacts::kinds::FILE.as_str().to_owned(), Value::Name(pack_artifacts::PACK)),
        (trees::TREE.as_str().to_owned(), Value::Name(trees::PACK)),
    ]));
    done(vault.set(None, pack_artifacts::keys::KIND_FILLERS, fillers), &Name::new("setting.set"));
    vault
}

/// The Owner draws a tree whose handler's code is `code` and publishes its version 1 at `tier` (the people of
/// `Named` in the frame): the artifact's row key.
pub fn published(vault: &mut Vault, code: &str, tier: Tier, audience: Vec<Audience>) -> RowKey {
    let tree = trees::key_of(vault.owner(trees::DRAW, &code.to_string(), home()));
    let publish = Publish { artifact: tree.clone(), version: 1, pointer: Pointer::Published, tier: Some(tier) };
    let binds = vec![tree.clone(), pack_artifacts::pointer_key(&tree, Pointer::Published)];
    let frame = ActInput { audience, binds, args: postcard::to_allocvec(&publish).expect("plain data"), ..ActInput::default() };
    let answer = vault.owner_frame(pack_artifacts::verbs::PUBLISH, frame, home());
    vault.done_or_confirmed(answer, &pack_artifacts::verbs::PUBLISH);
    tree
}

/// A tree of the Owner's, published privately, whose handler's code is `code`.
pub fn artifact(vault: &mut Vault, code: &str) -> RowKey {
    published(vault, code, Tier::Private, Vec::new())
}

/// The Owner turns the server side of `artifact` on: the version its published pointer pins.
pub fn enable(vault: &mut Vault, artifact: &RowKey) -> BackendState {
    vault.owner(verbs::ENABLE, &Enable { artifact: artifact.clone() }, home())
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
