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
    pact_owner(cx, facts)?;
    let keys = facts.folded.grant.owner_selector(&facts.folded.people);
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
