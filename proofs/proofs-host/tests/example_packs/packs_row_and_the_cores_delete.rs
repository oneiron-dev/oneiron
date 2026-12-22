//! A pack's rows are removed and archived by the pack's own verbs (the packs' need COMP-CC3): the core's
//! `memory.delete`, `memory.delete_own` and `memory.archive` leave a row of a pack's OWN TABLE alone, whoever
//! asks. A row in Memory's own content tables stays as it was. Through the base host in a rooted vault: install, call.

use super::library::{self, BareArgs, PageArgs, kinds, verbs};
use super::memory_from_a_body::vault;
use super::home;
use core_gate::core_body::part_a::memory::{DELETE, DELETE_OWN};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::store::RowKey;
use proofs_host::{Vault, refused};

fn about(key: &RowKey) -> ActInput {
    ActInput { place: Some(home()), args: postcard::to_allocvec(key).expect("plain data"), ..ActInput::default() }
}

fn stands(vault: &mut Vault, key: &RowKey) -> bool {
    let stands = vault.stored_rows().into_iter().any(|(stored, row)| &stored == key && !row.body.is_empty());
    vault.reopen();
    stands
}
