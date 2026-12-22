//! `fold.compact` and the owed work `fold.write`, through the base host: one fold in flight for a run, every source
//! checked at the version read, nothing landed without a writer.

use core_pack_api::rows::memory::TABLE_ENTITY;
use pack_context_folding::{kinds};
use proofs_host::Vault;

fn epochs(vault: &mut Vault) -> usize {
    let rows = vault.stored_rows().into_iter().filter(|(key, row)| key.table == TABLE_ENTITY && row.kind == kinds::EPOCH).count();
    vault.reopen();
    rows
}
