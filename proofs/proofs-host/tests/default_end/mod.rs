//! The end a give leaves to the vault (the design's chapter on handing someone access, row S19), through the base
//! host's door on a rooted vault: with `grant.person_access_ends_after_ms` set, a giver who is no Owner gives a role
//! with the vault's default end capped at the end of the Grant they stand under, and a person let back in gets the
//! vault's end as any give to a person does.

use crate::vault_place;
use core_gate::core_body::part_b::grant::{GIVE_ROLE, RoleArgs, Shown};
use core_gate::core_body::part_b::people as people_verbs;
use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, keys, roles};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_people::acts::PutOutHow;
use proofs_host::{Build, Vault};

const DAY_MS: u64 = core_pack_api::decls::schedule::DAY_MS;
const SHOW: Name = Name::new("grant.show");

fn set_person_end(vault: &mut Vault, days: u64) {
    let set = vault.set(None, keys::PERSON_ACCESS_ENDS_AFTER_MS, Value::Int((days * DAY_MS) as i64));
    vault.done_or_confirmed(set, &Name::new("setting.set"));
}

/// The ends of the Grants `person` holds, as the Owner reads them.
fn ends_of(vault: &mut Vault, person: core_people::PersonId) -> Vec<Option<Moment>> {
    let shown: Shown = vault.owner(SHOW, &(), vault_place());
    shown.grants.iter().filter(|(g, _)| g.holder == Holder::person(person)).map(|(g, _)| g.kind.ends()).collect()
}
