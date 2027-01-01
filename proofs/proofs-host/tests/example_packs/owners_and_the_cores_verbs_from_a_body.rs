use super::usher::{ADMIT_AGENT, vault};
use super::{home, vault_place};
use core_gate::core_body::part_b::people::WhoIsIn;
use core_gate::types::CallAnswer;
use core_pack_api::base::register::Name;
use core_pack_api::decls::people::{PersonId, PersonKind};
use proofs_host::{Vault, decode, done, refused};

// In a rooted vault the invite and acceptance can land even if grant.give fails.
fn admit() -> (CallAnswer, PersonId) {
    let mut vault = vault();
    let roster = |v: &mut Vault| -> WhoIsIn { v.owner(Name::new("people.read"), &(), vault_place()) };
    let before = roster(&mut vault).people;
    let answer = vault.owner_answer(ADMIT_AGENT, &("scout", home()), vault_place());
    let mut people = roster(&mut vault).people;
    people.retain(|person| !before.contains(person));
    let [(id, PersonKind::Agent)] = people.as_slice() else {
        panic!("expected one new agent, got {people:?}");
    };
    (answer, *id)
}

#[test]
#[ignore = "TRIAL[gate-g6-15]: in a rooted vault a nested call's signed act is given no acting key, so people.invite called from a body ends in gate.no_key_here"]
fn a_body_admits_an_agent_by_the_cores_own_verbs_with_the_forms_the_contract_names() {
    let (answer, agent) = admit();
    assert_eq!(decode::<PersonId>(&done(answer, &ADMIT_AGENT).0), agent);
}

#[test]
fn a_bodys_nested_admit_in_a_rooted_vault_lets_the_agent_in_and_its_give_ends_today_in_no_key_here() {
    let refusal = refused(admit().0);
    assert_eq!(refusal.word, Name::new("gate.no_key_here"), "{refusal:?}");
}

#[test]
fn a_bodys_nested_invite_by_a_link_is_refused_and_no_body_is_handed_the_links_secret() {
    let mut vault = vault();
    let refusal = refused(vault.owner_answer(ADMIT_AGENT, &("link: scout".to_string(), home()), vault_place()));
    assert_eq!(refusal.word, Name::new("gate.not_available_here"), "{refusal:?}");
}
