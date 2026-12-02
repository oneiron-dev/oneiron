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

#[test]
fn an_agents_grant_unused_for_six_months_is_paused_until_the_owner_resumes_it_and_a_persons_is_not() {
    let mut vault = Vault::open(Build::default());
    let agent = vault.let_in_agent("Ava", Some(a_world()));
    let person = vault.let_in("Pia", Some(a_world()));
    let read = |vault: &mut Vault, key| vault.call_as(key, grant_verbs::SHOW, &(), a_world());
    done(read(&mut vault, &agent.key), &grant_verbs::SHOW);
    vault.tick_after(SIX_MONTHS / 2);
    done(read(&mut vault, &agent.key), &grant_verbs::SHOW);
    // Unused from the use above for longer than six months: paused, and the person's Grant is not.
    vault.tick_after(SIX_MONTHS + 1);
    let paused = refused(read(&mut vault, &agent.key));
    assert_eq!(paused.word, core_grant::words::PAUSED, "{}", paused.why);
    assert!(paused.why.contains("grant.agent_access_pauses_after_unused_ms"), "it names the Setting: {}", paused.why);
    done(read(&mut vault, &person.key), &grant_verbs::SHOW);
    // Only an Owner resumes it; then the agent reads again.
    let grant = grant_of(&mut vault, agent.person);
    let by_agent = vault.call_as(&agent.key, grant_verbs::RESUME, &grant, vault_place());
    assert!(!matches!(by_agent, CallAnswer::Done { .. }), "an agent does not resume its own Grant: {by_agent:?}");
    let resumed = vault.owner_answer(grant_verbs::RESUME, &grant, vault_place());
    vault.done_or_confirmed(resumed, &grant_verbs::RESUME);
    done(read(&mut vault, &agent.key), &grant_verbs::SHOW);
}
