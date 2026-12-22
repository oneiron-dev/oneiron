//! Who reaches an Owner, through the Gate's door on two rooted machines of one vault (the audit's H4; the fold's
//! own tests are `fold/tests/owner_reach.rs` in `core-gate-read`): the power to remove, which the default roles
//! give an Admin, puts no Owner out and removes no key of an Owner.

use crate::vault_place;
use core_gate::core_body::part_b::people as people_verbs;
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_grant::Reach;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_people::acts::PutOutHow;
use core_people::{PersonId, PersonKind};
use proofs_host::{Build, Vault, decode, done};

/// The acts of the vault's log as this machine stores them, by their keys.
fn log_of(vault: &mut Vault) -> Vec<Vec<u8>> {
    let acts = vault.stored_rows().into_iter().filter(|(key, _)| key.table == Name::new("vault.act")).map(|(key, _)| key.key).collect();
    vault.reopen();
    acts
}
