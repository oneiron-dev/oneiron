//! The pack in a real, rooted vault through the base host and the Gate (the set-up of `proofs-host`).
//!
//! The sentences of the gate (brief section 6) are NOT here: nothing fires the host moment `BudgetHit` (G54), so no
//! level is reached in a real vault and no mark is ever written in one. NOTES.md says which sentence waits on what.
//! Here: the install with the one power the pack asks, and the door that stands today: `budget.tell` is the entry
//! of the pack's own work, and nobody tells by hand.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use pack_budget_presets::{body, declaration, kinds};
use proofs_host::{Build, Vault};

const TEST: Purpose = Purpose::new("budget.real_vault_test");

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

fn another() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

fn marks(vault: &mut Vault) -> usize {
    let marks = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::TABLE_TOLD).count();
    vault.reopen();
    marks
}
