//! The pause of an app's or agent's Grant left unused (the owner's ruling on handing someone access, S19), through
//! the Gate's door: the give writes the Grant's last use, each use moves it, a Grant unused longer than
//! `grant.agent_access_pauses_after_unused_ms` (six months by default) is refused with `grant.paused`, and the
//! Owner's one act `grant.resume` lets it be used again. A person's Grant never pauses.

use crate::{a_world, vault_place};
use core_gate::core_body::part_b::grant as grant_verbs;
use core_gate::types::CallAnswer;
use core_pack_api::decls::grant::Holder;
use core_people::PersonId;
use proofs_host::{Build, Vault, done, refused};

const SIX_MONTHS: u64 = core_pack_api::decls::grant::AGENT_ACCESS_PAUSES_AFTER_UNUSED_DEFAULT_MS as u64;

/// The Standing Grant of `person`, by id, as the Owner reads it.
fn grant_of(vault: &mut Vault, person: PersonId) -> core_grant::GrantId {
    let shown: grant_verbs::Shown = vault.owner(grant_verbs::SHOW, &(), vault_place());
    let held: Vec<_> = shown.grants.into_iter().filter(|(g, s)| g.holder == Holder::person(person) && *s == core_grant::GrantState::Standing).collect();
    let [(grant, _)] = held.as_slice() else { panic!("one Grant of theirs stands: {held:?}") };
    grant.id
}
