//! The pack tap (the owner's ruling on nested signed acts: "a tap for the pack but you see the agents and can open
//! their definitions etc, think android permissions"), through the base host in a rooted vault, with the example pack
//! [`scouts`], which brings two agents.

use super::scouts::{self, ADMIT, READER, WIDEN, WRITER, digest_of};
use super::vault_place;
use core_gate::core_body::part_b::grant::Shown;
use core_gate::core_body::part_b::people::WhoIsIn;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::people::{PersonId, PersonKind};
use core_pack_api::{ADMIT_AGENT, AGENTS_BROUGHT, ActInput, AdmitAgentArgs, AgentOnScreen, ContentHash, Declaration, Version};
use proofs_host::{Build, Vault, decode, done, refused};
use std::collections::BTreeSet;

fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(scouts::declaration(), scouts::body()));
    vault.install(&scouts::declaration());
    vault.never_ask_for_reversible_work();
    vault
}

/// The permissions screen of a declaration, as the Owner reads it before he signs its install or upgrade.
fn screen(vault: &mut Vault, declaration: &Declaration) -> Vec<AgentOnScreen> {
    let answer = vault.owner_frame(AGENTS_BROUGHT, ActInput { args: declaration.encode(), ..ActInput::default() }, vault_place());
    decode(&done(answer, &AGENTS_BROUGHT).0)
}

fn roster(vault: &mut Vault) -> Vec<(PersonId, PersonKind)> {
    vault.owner::<_, WhoIsIn>(Name::new("people.read"), &(), vault_place()).people
}

/// The powers every Grant the person holds gives them.
fn powers_of(vault: &mut Vault, person: PersonId) -> BTreeSet<Name> {
    let shown: Shown = vault.owner(Name::new("grant.show"), &(), vault_place());
    shown.grants.into_iter().filter(|(g, _)| g.holder == Holder::person(person)).flat_map(|(g, _)| g.powers).collect()
}

fn admit(vault: &mut Vault, agent: Name, digest: ContentHash) -> core_gate::types::CallAnswer {
    vault.owner_answer(ADMIT, &(agent, digest), vault_place())
}

#[test]
fn the_owner_sees_every_agent_a_pack_brings_with_its_digest_grant_and_definition_before_he_signs_its_install() {
    let mut vault = Vault::open(Build::default().with_pack(scouts::declaration(), scouts::body()));
    let lines = screen(&mut vault, &scouts::declaration());
    let seen: Vec<(Name, ContentHash, Vec<Name>, bool)> = lines.iter().map(|l| (l.name.clone(), l.digest, l.powers.clone(), l.tapped_before)).collect();
    assert_eq!(
        seen,
        vec![(READER, digest_of(&READER), vec![powers::READ], false), (WRITER, digest_of(&WRITER), vec![powers::READ, powers::WORK], false)],
        "both agents, each by its digest and with the Grant it declares, none tapped before the install"
    );
    assert_eq!(lines[0].definition, scouts::agents()[0].definition, "the definition opens on the screen");
    vault.install(&scouts::declaration());
    assert!(screen(&mut vault, &scouts::declaration()).iter().all(|l| l.tapped_before), "the install's act tapped them");
}

#[test]
fn after_the_owners_install_names_them_a_body_admits_an_agent_with_no_key_of_its_own_and_exactly_its_declared_grant() {
    let mut vault = vault();
    let before = roster(&mut vault);
    let agent: PersonId = decode(&done(admit(&mut vault, WRITER, digest_of(&WRITER)), &ADMIT).0);
    let added: Vec<_> = roster(&mut vault).into_iter().filter(|p| !before.contains(p)).collect();
    assert_eq!(added, vec![(agent, PersonKind::Agent)], "one more person, the agent the body was answered");
    assert_eq!(powers_of(&mut vault, agent), [powers::READ, powers::WORK].into_iter().collect(), "the Grant its declaration declares, no other");
    // The second agent the same act named goes the same way, with no second tap.
    let reader: PersonId = decode(&done(admit(&mut vault, READER, digest_of(&READER)), &ADMIT).0);
    assert_eq!(powers_of(&mut vault, reader), [powers::READ].into_iter().collect());
    assert!(vault.open_asks().is_empty(), "no ask was opened for either admission");
}

#[test]
fn a_body_cannot_admit_an_agent_the_install_did_not_name_nor_one_whose_definition_changed() {
    let mut vault = vault();
    let before = roster(&mut vault);
    let stranger = refused(admit(&mut vault, Name::new("scouts.stranger"), digest_of(&READER)));
    assert_eq!(stranger.word, Name::new("pack.agent_not_tapped"), "{stranger:?}");
    let changed = refused(admit(&mut vault, READER, ContentHash::of(b"another definition")));
    assert_eq!(changed.word, Name::new("pack.agent_not_tapped"), "{changed:?}");
    assert_eq!(roster(&mut vault), before, "nobody was let in");
}

#[test]
fn a_wider_grant_for_an_admitted_agent_is_still_refused_no_key_here() {
    let mut vault = vault();
    let agent: PersonId = decode(&done(admit(&mut vault, READER, digest_of(&READER)), &ADMIT).0);
    let wider = refused(vault.owner_answer(WIDEN, &(agent, powers::WORK), vault_place()));
    assert_eq!(wider.word, Name::new("gate.no_key_here"), "{wider:?}");
    assert_eq!(powers_of(&mut vault, agent), [powers::READ].into_iter().collect());
}

#[test]
fn only_the_body_of_the_pack_that_brings_an_agent_admits_it() {
    let mut vault = vault();
    let direct = refused(vault.owner_answer(ADMIT_AGENT, &AdmitAgentArgs { agent: READER, digest: digest_of(&READER) }, vault_place()));
    assert_eq!(direct.word, Name::new("pack.agent_not_tapped"), "{direct:?}");
}

#[test]
fn an_upgrade_that_brings_a_new_or_changed_agent_shows_it_untapped_and_its_body_cannot_admit_it_yet() {
    let mut vault = vault();
    let mut upgrade = scouts::declaration();
    upgrade.version = Version::new(0, 2, 0);
    upgrade.agents[1].definition.push_str(" It also files them.");
    let mut mapper = upgrade.agents[0].clone();
    (mapper.name, mapper.label) = (Name::new("scouts.mapper"), "Mapper".to_string());
    upgrade.agents.push(mapper.clone());
    let tapped: Vec<(Name, bool)> = screen(&mut vault, &upgrade).into_iter().map(|l| (l.name, l.tapped_before)).collect();
    assert_eq!(tapped, vec![(mapper.name.clone(), false), (READER, true), (WRITER, false)], "the new agent and the changed one ask the upgrade's tap");
    let not_yet = refused(admit(&mut vault, mapper.name.clone(), mapper.digest()));
    assert_eq!(not_yet.word, Name::new("pack.agent_not_tapped"), "{not_yet:?}");
}
