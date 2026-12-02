//! The standq pack in a real, rooted vault through the base host: the sentences of its gate (the brief, section 6)
//! that hold on the core as it is, and the four tests every pack owes. The typed decision a unit is asked by is the
//! core's `checkin.decide` (need G9), which is not there: no answer lands, so every sentence that needs an answer, a
//! label or a window is NOT PASSED and has no test here (the pack's NOTES.md, the gate's table).

mod gate;
mod question_entity;

use core_gate::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use pack_standing_questions::forms::{AnswerType, Keeping, QuestionAuthored, QuestionWritten};
use pack_standing_questions::{body, declaration, verbs};
use proofs_host::{Build, Vault, decode};
use serde::de::DeserializeOwned;

const TEST: Purpose = Purpose::new("standq.real_vault_test");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

pub fn unit(n: u64) -> EntityId {
    EntityId(Id::of(TEST, &[b"unit", &n.to_be_bytes()]))
}

/// A rooted vault with this pack installed by the core's verb.
pub fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

/// A yes-or-no question over `units`, kept as `keeping`.
pub fn question(words: &str, units: Vec<EntityId>, keeping: Keeping) -> QuestionAuthored {
    QuestionAuthored { words: words.into(), answer_type: AnswerType::YesNo, criteria: Default::default(), units, joins: Vec::new(), keeping, binding: None }
}

/// The Owner creates a question at `place`.
pub fn create(vault: &mut Vault, authored: &QuestionAuthored, place: Place) -> QuestionWritten {
    vault.owner(verbs::CREATE, authored, place)
}

/// The output of a call that must be done, as its form.
pub fn done_as<O: DeserializeOwned>(answer: CallAnswer) -> O {
    match answer {
        CallAnswer::Done { output, .. } => decode(&output),
        other => panic!("the call is done: {other:?}"),
    }
}

/// The stored rows of one table (the vault is closed to read them and opened again).
pub fn rows_of_table(vault: &mut Vault, table: &str) -> Vec<(RowKey, Row)> {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str() == table).collect();
    vault.reopen();
    rows
}
