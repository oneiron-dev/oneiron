//! The core's pack tap (landing 70) and this pack, and the keys of a definition's rows that a caller names in a held
//! call (landings 61 and 70), through the base host in a rooted vault.

use crate::harness::{Vault};
use core_gate::core_body::part_b::people::WhoIsIn;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::people::{PersonKind};
use core_vault::log::log_place;

fn agents(vault: &mut Vault) -> Vec<Id> {
    let who: WhoIsIn = vault.owner(Name::new("people.read"), &(), log_place());
    who.people.into_iter().filter(|(_, kind)| *kind == PersonKind::Agent).map(|(person, _)| person.0).collect()
}
