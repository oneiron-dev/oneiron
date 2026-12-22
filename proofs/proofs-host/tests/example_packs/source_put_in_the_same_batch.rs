//! A row of a plain table written in the act that puts its source, through the Gate (the fan-out's needs
//! ADEF-NEW-4, C-6, SKILL-N1, BCACHE-N6): `MemoryCalls::put_table_row_in_batch` at the door of the `library` pack,
//! and the commit check that holds the act's batch to what the move read.

use super::home;
use super::library::{self, BesideItsPage, CARD_BESIDE_ITS_PAGE, verbs};
use super::memory_from_a_body::vault;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::store::RowKey;
use proofs_host::{Vault, refused};

/// True when a row stands at `key`. Reading the stored rows closes the vault: it is opened again.
fn stored(vault: &mut Vault, key: &RowKey) -> bool {
    let stands = vault.stored_rows().iter().any(|(at, _)| at == key);
    vault.reopen();
    stands
}
