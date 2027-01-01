use core_gate::core_body::part_a::memory::{PutEntityInput, PutRecordInput};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;
use core_secret::KeyHandle;
use pack_model_training::forms::{PrepareArgs, Prepared, Seat};
use pack_model_training::verbs;
pub use proofs_host::{Build, Vault, done, refused};

const TEST: Purpose = Purpose::new("train.gate_test");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

pub fn with_jobs() -> Build {
    Build::default()
        .with_pack(proofs_test_client::declaration(), proofs_test_client::body())
        .with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body())
}

pub fn training() -> Build {
    with_jobs().with_pack(pack_model_training::declaration(), pack_model_training::body())
}

pub fn installed(build: Build) -> Vault {
    let mut vault = Vault::open(build);
    for pack in vault.build.compiled.clone() {
        vault.install(&pack);
    }
    vault
}

pub fn open() -> Vault {
    installed(training())
}

pub fn bytes(value: &impl serde::Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

pub fn confirm_rights(vault: &mut Vault) {
    use core_pack_api::decls::setting::Value;
    vault.put_setting(pack_model_training::keys::DATA_RIGHTS_CONFIRMED, Value::Bool(true));
}

pub fn note(vault: &mut Vault, who: Option<KeyHandle>, text: &str) -> RowKey {
    let out: proofs_test_client::forms::PutOutput = vault.done_by(
        who,
        proofs_test_client::verbs::PUT,
        &proofs_test_client::forms::PutArgs { text: text.into() },
        home(),
    );
    record_key(RecordId(out.note))
}

pub fn record(text: &str) -> PutRecordInput {
    PutRecordInput {
        kind: Name::new("memory.record"),
        text: text.into(),
        fields: Default::default(),
        source: Source::Generated,
        level: level::PRIVATE,
        written_from: vec![],
        origin: vec![],
        occurred: None,
    }
}

pub fn contact(origin: &[u8], label: &str, level: u8) -> PutEntityInput {
    PutEntityInput {
        kind: Name::new("memory.contact"),
        origin: origin.to_vec(),
        label: label.into(),
        fields: Default::default(),
        level,
        written_from: vec![],
    }
}

pub fn notes(vault: &mut Vault, n: usize, words: &str) -> Vec<RowKey> {
    (0..n).map(|i| note(vault, None, &format!("{words} {i}"))).collect()
}

pub fn cut_of(rows: Vec<RowKey>, held_out_permille: u16) -> PrepareArgs {
    PrepareArgs { seat: Seat::Role { role: "chat".into() }, rows, held_out_permille }
}

pub fn prepare(vault: &mut Vault, rows: Vec<RowKey>) -> Prepared {
    vault.owner(verbs::PREPARE, &cut_of(rows, 300), home())
}
