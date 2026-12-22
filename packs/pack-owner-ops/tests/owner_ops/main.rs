//! owner-ops in a real, rooted vault through the base host: one test per sentence of its gate, or per half of one,
//! that the core as it stands can prove, named as what it proves.

mod gate;
mod skill_words;

use core_gate::core_body::part_a::pack::{self as pack_verbs, CatalogueEntry, CatalogueListing};
use core_pack_api::rows::scope::Place;
use pack_owner_ops::{PACK};
use proofs_host::{Vault};

fn vault_place() -> Place {
    core_vault::log::log_place()
}

/// The pack's entry in the catalogue, as the Owner is told it.
fn entry(vault: &mut Vault) -> CatalogueEntry {
    let listing: CatalogueListing = vault.owner(pack_verbs::LIST_CATALOGUE, &pack_verbs::Nothing, vault_place());
    listing.packs.into_iter().find(|entry| entry.name == PACK).expect("the pack is in the catalogue")
}
