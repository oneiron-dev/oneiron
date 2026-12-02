//! The pack's tests through the Gate and the base host, in ONE test binary. `every_pack` holds what every pack owes
//! (installed with no step by hand; close, reopen and tick; the second reader); `gate` the sentences of the pack's gate
//! that can pass on the core and the packs on this branch; `with_tasks` the link's rules against the real `tasks`.

mod every_pack;
mod gate;
mod send;
mod with_tasks;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use pack_linear::{body, declaration};
use proofs_host::{Build, Vault};

const TEST: Purpose = Purpose::new("linear.gate_test");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

/// A rooted vault through the base host with the pack installed by the core's verb and one tick.
pub fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

/// A rooted vault with this pack and the real `tasks` installed by the core's verb.
pub fn installed_with_tasks() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(pack_tasks::declaration(), pack_tasks::body()));
    vault.install(&declaration());
    vault.install(&pack_tasks::declaration());
    vault
}

/// Every stored row of the pack's own tables.
pub fn rows_of_the_pack(vault: &mut Vault) -> Vec<String> {
    vault.stored_rows().into_iter().map(|(key, _)| key.table.as_str().to_owned()).filter(|table| table.starts_with("linear.")).collect()
}
