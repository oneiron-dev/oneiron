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
    use super::super::words;
    use super::*;
    use core_decls::grant::{GrantBasis, GrantId, Holder, pack_holder, roles};
    use core_grant::Reach;
    use core_people::PersonKind;

    #[test]
    fn owner_reads_and_pact_decisions_require_a_granted_direct_call_for_self() {
        let mut bed = Bed::with_owner("ann");
        let [ann, bob] = ["ann", "bob"].map(person);
        bed.folded.people.admit(bob, PersonKind::Human);
        let person = Holder::person(bob);
        bed.give(ann, person, &[OWNERS], "give");
        assert!(
            core_grant::judge(
                &person,
                &OWNERS,
                &Reach::Vault,
                &bed.folded.grant,
                &core_grant::default_role_table(),
                &bed.folded.people,
                &core_scope::ParentChain::default(),
                core_rows::scope::Moment(bed.at)
            )
            .is_yes()
        );
        assert!(!core_grant::is_owner(
            bob,
            &bed.folded.grant,
            &bed.folded.people
        ));
        let owners = verb(OWNERS.as_str());
        let keys = |bed: &Bed, who| bed.run(&owners, who, "owners", &()).unwrap().output;
        let empty = keys(&Bed::new(), bob);
        assert_eq!(empty, output(&OwnerKeys::new()));
        assert_eq!(keys(&bed, bob), empty);
        let shown = keys(&bed, ann);
        let roster: OwnerKeys = postcard::from_bytes(&shown).unwrap();
        assert_eq!(roster.keys().copied().collect::<Vec<_>>(), [ann]);
        let pack = Name::new("test.pack");
        let denial = Refusal::new(
            words::OWNERS_ONLY,
            "only a vault Owner acting directly for themself may decide a pact or guest change",
        );
        let grant = GrantId(id("active"));
        let giver = Some(ann);
        let snapshot = bed.store.snapshot();
        let principals = [
            person,
            Holder::person(ann),
            Holder::machine(id("machine")),
            pack_holder(&pack),
        ];
        let decisions = [verb("grant.pact_disconnect"), verb("grant.pact_resign")];
        let input = frame(&());
        for basis in [
            GrantBasis::None,
            bed.grant_basis(ann),
            GrantBasis::Explicit { grant, giver },
            GrantBasis::Role {
                role: roles::ADMIN,
                membership_grant: grant,
                giver,
                from_default: true,
            },
            GrantBasis::LegacyOpening { grant, giver },
            GrantBasis::Once { ask: id("once") },
        ] {
            for actor in principals {
                for target in [actor, Holder::person(id("other"))] {
                    for called_by in [None, Some(&pack)] {
                        let mut cx = bed.cx(ann, "pact");
                        cx.actor = actor;
                        cx.for_whom = target;
                        let facts = CoreFacts {
                            called_by,
                            grant_basis: basis.clone(),
                            ..bed.facts()
                        };
                        let direct =
                            actor == target && called_by.is_none() && basis != GrantBasis::None;
                        let human = actor == person || actor == Holder::person(ann);
                        let read = (owners.run)(&cx, &snapshot, &input, &facts).unwrap();
                        assert_eq!(&read.output, if direct && human { &shown } else { &empty });
                        for verb in &decisions {
                            let err = (verb.run)(&cx, &snapshot, &input, &facts).unwrap_err();
                            if !human {
                                assert_eq!(err.word, words::ACTOR_NOT_A_PERSON);
                            } else if !direct {
                                assert_eq!(err, denial);
                            } else {
                                assert_eq!(err.word, words::NEEDS_ROOT);
                            }
                        }
                    }
                }
            }
        }
        bed.folded.people.put_out(&ann);
        assert_eq!(bed.run(&decisions[0], ann, "out", &()).unwrap_err(), denial);
    }
}
