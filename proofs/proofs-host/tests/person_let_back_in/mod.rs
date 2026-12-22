//! A person who was put out is let back in by the Owner (the owner's ruling on removal), through the base host's
//! door on a rooted vault: the same identity, whose record is still the one row that holds their name, whose own
//! key proves their call again, and who comes back with the role the Owner names. An Admin's call is refused, a
//! person never in the vault is refused, and a second let-back-in changes nothing.

use crate::{a_world, vault_place};
use core_gate::core_body::part_b::people as people_verbs;
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, roles};
use core_grant::Reach;
use core_people::PersonId;
use core_people::acts::PutOutHow;
use proofs_host::{Vault, Build, refused};
use people_verbs::{LET_BACK_IN, LetBackInArgs};

fn roster(vault: &mut Vault) -> Vec<PersonId> {
    let people: Vec<(PersonId, core_people::PersonKind)> = vault.owner(people_verbs::READ, &(), vault_place());
    people.into_iter().map(|(person, _)| person).collect()
}

fn proved_as(answer: CallAnswer) -> Option<Holder> {
    match answer {
        CallAnswer::Done { receipt, .. } | CallAnswer::Held { receipt, .. } => Some(receipt.actor),
        CallAnswer::Refused { receipt, .. } => receipt.map(|r| r.actor),
    }
}

/// The Grants a person holds that Grant's fold calls Standing, as the Owner reads them through `grant.show`.
fn standing_grants_of(vault: &mut Vault, person: PersonId) -> Vec<core_grant::Grant> {
    use core_gate::core_body::part_b::grant as grant_verbs;
    let shown: grant_verbs::Shown = vault.owner(grant_verbs::SHOW, &(), vault_place());
    shown.grants.into_iter().filter(|(g, s)| g.holder == Holder::person(person) && *s == core_grant::GrantState::Standing).map(|(g, _)| g).collect()
}
