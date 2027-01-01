use super::scouts::{self, ADMIT, WRITER, digest_of};
use super::vault_place;
use core_gate::core_body::part_b::grant::Shown;
use core_grant::GrantState;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::people::PersonId;
use core_pack_api::{ContentHash, GrantAsked, Version};
use proofs_host::{Build, Vault, decode, done, refused};
use std::collections::BTreeSet;

fn powers_of(vault: &mut Vault, person: PersonId) -> BTreeSet<Name> {
    let shown: Shown = vault.owner(Name::new("grant.show"), &(), vault_place());
    shown
        .grants
        .into_iter()
        .filter(|(g, state)| g.holder == Holder::person(person) && *state == GrantState::Standing)
        .flat_map(|(g, _)| g.powers)
        .collect()
}

fn admit(vault: &mut Vault, agent: Name, digest: ContentHash) -> core_gate::types::CallAnswer {
    vault.owner_answer(ADMIT, &(agent, digest), vault_place())
}

#[test]
fn an_agent_admitted_before_holds_no_power_the_declaration_in_force_no_longer_declares() {
    let mut narrower = scouts::declaration();
    narrower.version = Version::new(0, 2, 0);
    narrower.agents[1].grant = GrantAsked { powers: [powers::READ].into_iter().collect() };
    assert_eq!(narrower.agents[1].digest(), digest_of(&WRITER), "the same definition");
    let mut vault = super::installed([scouts::body_of(scouts::declaration())]);
    vault.never_ask_for_reversible_work();
    let writer: PersonId = decode(&done(admit(&mut vault, WRITER, digest_of(&WRITER)), &ADMIT).0);
    assert_eq!(powers_of(&mut vault, writer), [powers::READ, powers::WORK].into_iter().collect());

    done(
        vault.owner_answer(core_pack::verbs::REMOVE, &scouts::PACK, vault_place()),
        &core_pack::verbs::REMOVE,
    );
    vault.tick_after(100);
    vault.build = Build::default().with_pack(narrower.clone(), scouts::body_of(narrower.clone()));
    vault.reopen();
    vault.install(&narrower);
    let again: PersonId = decode(&done(admit(&mut vault, WRITER, digest_of(&WRITER)), &ADMIT).0);
    assert_eq!(again, writer, "the same person stays the agent");
    assert_eq!(
        powers_of(&mut vault, writer),
        [powers::READ].into_iter().collect(),
        "the wider Grant was taken back"
    );
    let once_more = refused(admit(&mut vault, WRITER, digest_of(&WRITER)));
    assert_eq!(once_more.word, Name::new("pack.agent_admitted_already"), "{once_more:?}");
}
