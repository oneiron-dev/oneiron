//! The vault the tests share: the base host, a rooted vault, this pack installed by the core's own verb and one
//! tick. Nothing by hand: no Grant given to the pack, no hold lifted.

#![allow(dead_code)]

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use pack_training_share::{body, declaration, keys};
pub use proofs_host::{Build, Vault, decode, done, refused};

const TEST: Purpose = Purpose::new("share.gate_test");

/// A world of the vault, and another one beside it.
pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// A rooted vault with the pack installed.
pub fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

/// The Owner turns `share.on` on with the core's verb (his own confirm when it is held).
pub fn owner_turns_it_on(vault: &mut Vault) {
    match vault.set(None, keys::ON, Value::Bool(true)) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => drop(vault.confirm_the_one_open_ask()),
        other => panic!("the Owner changes the risky Setting share.on: {other:?}"),
    }
}

/// The receipt words of the job's own acts in one tick's report (the acts the pack made, not the run's bookkeeping
/// the machine signs), one per act of `share.assemble`.
pub fn job_words(report: &core_gate::tick::TickReport) -> Vec<Option<core_pack_api::base::register::Name>> {
    use core_pack_api::decls::grant::HolderKind;
    report.receipts.iter().filter(|r| r.verb == pack_training_share::verbs::ASSEMBLE && r.actor.kind == HolderKind::Pack).map(|r| r.word.clone()).collect()
}

/// The rows of the pack's own kinds as they are stored (after a close; the vault is reopened).
pub fn pack_rows(vault: &mut Vault) -> usize {
    use pack_training_share::kinds::{BATCH, CODE, PIECE, RECEIPT};
    let n = vault.stored_rows().into_iter().filter(|(key, row)| [BATCH, CODE, RECEIPT].contains(&key.table) || row.kind == PIECE).count();
    vault.reopen();
    n
}
