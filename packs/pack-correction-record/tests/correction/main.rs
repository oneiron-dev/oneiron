//! The correction pack in a real, rooted vault through the base host: one test per sentence of its gate (the brief,
//! section 6), named as the sentence, and the four every pack owes. Rows that only `document-editing` writes come
//! from a small test pack in its place (`documents_stand_in`).

mod documents_stand_in;
mod gate;

use core_gate::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use documents_stand_in::{DocumentsStandIn, FORK, ForkArgs, fork_key};
use pack_correction_record::forms::{CaptureArgs, DraftedBy, Settled, VersionRef};
use pack_correction_record::{body, declaration, kinds};
use proofs_host::{Build, Vault, decode};

const TEST: Purpose = Purpose::new("correction.real_vault_test");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

pub fn agent() -> Id {
    Id::of(TEST, &[b"an agent"])
}

/// A rooted vault with the stand-in of `document-editing` and this pack, both installed by the core's verb.
pub fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(documents_stand_in::declaration(), DocumentsStandIn::new()).with_pack(declaration(), body()));
    vault.install(&documents_stand_in::declaration());
    vault.install(&declaration());
    vault
}

/// A version's row, written by the stand-in as the Owner, at the private level.
pub fn fork(vault: &mut Vault, text: &str) -> RowKey {
    fork_at(vault, text, core_pack_api::rows::scope::level::PRIVATE)
}

pub fn fork_at(vault: &mut Vault, text: &str, level: u8) -> RowKey {
    let id: Id = vault.owner(FORK, &ForkArgs { text: text.into(), level }, home());
    fork_key(id)
}

pub fn version(row: &RowKey) -> VersionRef {
    VersionRef { row: row.clone(), version: 1 }
}

pub fn capture(settlement: &RowKey, settled: Settled, proposed: &RowKey, final_version: Option<&RowKey>) -> CaptureArgs {
    CaptureArgs {
        settlement: settlement.clone(),
        settled,
        proposed: version(proposed),
        final_version: final_version.map(version),
        drafted_by: DraftedBy { agent: agent(), model_pin: "stand-in/model@1".into(), task_type: "summary".into() },
        act_class: "checkin.class.reversible_work".into(),
    }
}

/// The rows of the pack's own table, as stored (read after a close; the vault is opened again).
pub fn record_rows(vault: &mut Vault) -> Vec<RowKey> {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::TABLE_RECORD).map(|(key, _)| key).collect();
    vault.reopen();
    rows
}

pub fn done_as<T: serde::de::DeserializeOwned>(answer: CallAnswer) -> T {
    match answer {
        CallAnswer::Done { output, .. } => decode(&output),
        other => panic!("the act was not applied: {other:?}"),
    }
}
