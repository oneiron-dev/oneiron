//! The set-up the tests share: a rooted vault with the notes pack and this pack installed by the core's verb and a
//! tick, the places, a note put by a person, and a prepare. Everything else is `proofs-host`'s.

#![allow(dead_code)]

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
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

/// A rooted vault with both packs installed (the core's verb and one tick each; nothing by hand).
pub fn open() -> Vault {
    let build = Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()).with_pack(pack_model_training::declaration(), pack_model_training::body());
    let mut vault = Vault::open(build);
    vault.install(&proofs_test_client::declaration());
    vault.install(&pack_model_training::declaration());
    vault
}

/// A note put by the Owner (`None`) or a person, at home: the key of its record.
pub fn note(vault: &mut Vault, who: Option<KeyHandle>, text: &str) -> RowKey {
    let out: proofs_test_client::forms::PutOutput = vault.done_by(who, proofs_test_client::verbs::PUT, &proofs_test_client::forms::PutArgs { text: text.into() }, home());
    record_key(RecordId(out.note))
}

/// The Owner's notes, each with its own words.
pub fn notes(vault: &mut Vault, n: usize, words: &str) -> Vec<RowKey> {
    (0..n).map(|i| note(vault, None, &format!("{words} {i}"))).collect()
}

/// The Owner prepares a run for the role `chat` from these rows, three tenths held out.
pub fn prepare(vault: &mut Vault, rows: Vec<RowKey>) -> Prepared {
    vault.owner(verbs::PREPARE, &PrepareArgs { seat: Seat::Role { role: "chat".into() }, rows, held_out_permille: 300 }, home())
}
