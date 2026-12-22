//! Need G3 on a second machine, through two base hosts of one vault: a pack's row that uses large bytes is on the
//! second machine with them, and an erase frees them on both. The pack is the `library` example; its card keeps a
//! scan as large bytes and is erased with its page.

use super::home;
use super::library::{CardArgs, verbs};
use super::memory_from_a_body::{card, page, vault};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::store::{BlobHash, ByteRange};
use proofs_host::Vault;

/// The large bytes a machine's Store holds in use, and the files of large bytes in its folder. The vault is
/// closed for the look and opened again.
fn bytes_held(vault: &mut Vault) -> (usize, usize) {
    vault.close();
    let in_use = vault.machine.closed_store().blobs_in_use().len();
    let files = std::fs::read_dir(vault.machine.data().join("blobs")).map(|files| files.count()).unwrap_or(0);
    vault.reopen();
    (in_use, files)
}
