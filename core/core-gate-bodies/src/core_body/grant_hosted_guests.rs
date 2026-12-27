//! The host Owner's read of guest Grants in their pact namespaces, apart from vault members.

use super::{output, pact_owner, read};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::{PactId, PactState};
use core_grant::{GuestGrant, pact};
use core_pack_api::ActContext;
use core_rows::store::View;
use serde::{Deserialize, Serialize};

pub const HOSTED_GUESTS: Name = Name::new("grant.hosted_guests");
pub const OWNERS: Name = Name::new("grant.owners");

type OwnerKeys = std::collections::BTreeMap<core_people::PersonId, Vec<core_secret::PublicKey>>;

/// One hosted guest Grant in its pact namespace, in the Owner's read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostedGuestRow {
    pub pact: PactId,
    pub peer_vault: Id,
    pub pact_state: PactState,
    pub grant: GuestGrant,
}

grant_group!(
    [CoreVerb {
        decl: read(
            HOSTED_GUESTS,
            "grant.nothing",
            "grant.hosted_guest_rows",
            HOSTED_GUESTS,
        ),
        run: hosted_guests,
    }, CoreVerb {
        decl: read(OWNERS, "grant.nothing", "grant.owner_keys", OWNERS),
        run: owners,
    }],
    ["grant.hosted_guest_rows" => Vec<HostedGuestRow>, "grant.owner_keys" => OwnerKeys]
);

/// The read-only @owners selector; never substitute a guest roster for it.
fn owners(
    cx: &ActContext,
    _view: &dyn View,
    _input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    // Decided before lookup: any caller outside the Owner's own call gets the empty vault's bytes.
    let keys = if pact_owner(cx, facts).is_ok() {
        facts.folded.grant.owner_selector(&facts.folded.people)
    } else {
        OwnerKeys::new()
    };
    Ok(CoreAnswer {
        output: output(&keys),
        ..CoreAnswer::default()
    })
}

fn hosted_guests(
    cx: &ActContext,
    _view: &dyn View,
    _input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    // Decided before lookup: any caller outside the Owner's own call gets the empty vault's bytes.
    let rows = if pact_owner(cx, facts).is_ok() {
        collect_rows(facts)
    } else {
        Vec::new()
    };
    Ok(CoreAnswer {
        output: output(&rows),
        ..CoreAnswer::default()
    })
}

fn collect_rows(facts: &CoreFacts<'_>) -> Vec<HostedGuestRow> {
    facts
        .folded
        .grant
        .pacts()
        .flat_map(|pact| {
            let pact_state = pact::view(pact).state;
            pact.guests.values().map(move |grant| HostedGuestRow {
                pact: pact.id,
                peer_vault: pact.peer_vault,
                pact_state,
                grant: grant.clone(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use core_decls::grant::{GrantKind, Holder};
    use core_grant::Reach;
    use core_grant::fold::Give;
    use core_people::PersonKind;
    use std::collections::BTreeSet;

    #[test]
    fn grant_owners_returns_owner_keys_to_owner_and_empty_map_to_non_owner() {
        let mut bed = Bed::with_owner("ann");
        let ann = person("ann");
        let bob = person("bob");
        bed.folded.people.admit(bob, PersonKind::Human);

        let give = Give::new(
            Holder::person(bob),
            None,
            BTreeSet::from([OWNERS]),
            Reach::Vault,
            GrantKind::Ordinary,
        );
        let given = bed
            .run(&verb("grant.give"), ann, "give-owners-power", &give)
            .expect("the Owner gives bob grant.owners power");
        bed.apply(given.batch);
        let (grant, unreadable) = core_grant::rows::part_from_rows(&bed.store.snapshot());
        assert!(unreadable.is_empty());
        bed.folded.grant = grant.into();
        assert!(
            core_grant::judge(
                &Holder::person(bob),
                &OWNERS,
                &Reach::Vault,
                &bed.folded.grant,
                &core_grant::default_role_table(),
                &bed.folded.people,
                &core_scope::ParentChain::default(),
                core_rows::scope::Moment(bed.at),
            )
            .is_yes(),
            "bob holds grant.owners power"
        );
        assert!(!core_grant::is_owner(
            bob,
            &bed.folded.grant,
            &bed.folded.people
        ));

        let owners_verb = verb(OWNERS.as_str());
        let owner_answer = bed
            .run(&owners_verb, ann, "owners-as-ann", &())
            .expect("Owner call succeeds");
        let owner_keys: OwnerKeys =
            postcard::from_bytes(&owner_answer.output).expect("Owner output decodes");
        assert_eq!(
            owner_keys,
            bed.folded.grant.owner_selector(&bed.folded.people)
        );
        assert!(owner_keys.contains_key(&ann));

        let bob_answer = bed
            .run(&owners_verb, bob, "owners-as-bob", &())
            .expect("non-Owner call returns Ok with empty map");
        let bob_keys: OwnerKeys =
            postcard::from_bytes(&bob_answer.output).expect("non-Owner output decodes");
        assert!(bob_keys.is_empty());

        let empty = Bed::new();
        let empty_answer = empty
            .run(&owners_verb, bob, "owners-empty", &())
            .expect("empty vault call returns Ok with empty map");
        assert_eq!(bob_answer.output, empty_answer.output);

        let pack = Name::new("test.pack");
        let snapshot = bed.store.snapshot();
        let mut nested_facts = bed.facts();
        nested_facts.grant_basis = bed.grant_basis(ann);
        nested_facts.called_by = Some(&pack);
        let nested_answer = (owners_verb.run)(
            &bed.cx(ann, "owners-nested"),
            &snapshot,
            &frame(&()),
            &nested_facts,
        )
        .expect("nested call returns Ok with empty map");
        assert_eq!(nested_answer.output, empty_answer.output);
    }
}
