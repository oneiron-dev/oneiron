//! The door of a project on a paired machine (need LANE-N4): a project's state in force (`project.in_force`) is a
//! row each machine folds from the revisions it holds, and it never travels. A machine that holds a full copy folds
//! it when the revisions arrive, so a verb at the project's place answers there as on the first machine: for a
//! project started before the copy and for one started after it.

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_secret::KeyHandle;
use proofs_test_client::forms::PutArgs;
use proofs_host::{Build, Vault};

fn put(vault: &mut Vault, key: &KeyHandle, text: &str, place: Place) -> CallAnswer {
    vault.call_as(key, proofs_test_client::verbs::PUT, &PutArgs { text: text.into() }, place)
}

/// The rows of `table` as stored (the scan closes the vault), and the vault opened again.
fn rows_of(vault: &mut Vault, table: &str) -> usize {
    let table = Name::parse(table).expect("a table's name");
    let n = vault.stored_rows().iter().filter(|(key, _)| key.table == table).count();
    vault.reopen();
    n
}

fn is_done(answer: &CallAnswer) -> bool {
    matches!(answer, CallAnswer::Done { .. })
}
