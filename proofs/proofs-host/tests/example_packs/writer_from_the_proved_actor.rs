//! The writer of a move of Memory's is the act's PROVED actor, whatever its body wrote (persona's need W1; the
//! Memory builder's line DOOR-2). The example pack `library` writes `WriterClass::Human` into every `WriteContext`,
//! as a careless body would: the Gate's door to Memory puts the proved writer in its place.

use super::library::{FactArgs, TopicArgs, verbs};
use super::memory_from_a_body::{page, vault};
use super::home;
use core_pack_api::base::fingerprint::Id;
use core_gate::types::CallAnswer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{ApprovalState, BeliefState, ClaimBody, ClaimId, EntityId, TABLE_CLAIM, Writer, WriterClass, claim_key};
use core_pack_api::rows::store::RowKey;
use core_secret::KeyHandle;
use proofs_host::Vault;

/// An agent's call of a verb that writes is held for a person's confirm: the Owner says yes to that act, and the
/// ticks resume it. What they refused.
fn confirmed<T: serde::Serialize>(vault: &mut Vault, key: &KeyHandle, verb: Name, args: &T) -> Vec<Refusal> {
    let CallAnswer::Held { held, .. } = vault.call_as(key, verb.clone(), args, home()) else { panic!("an agent's {verb} is held for a person's confirm") };
    vault.answer_the_ask_of(held);
    vault.ticks_and_refusals(8).1
}

/// The claim as the Store holds it.
fn stored(vault: &mut Vault, key: &RowKey) -> ClaimBody {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().find(|(at, _)| at == key).and_then(|(_, row)| row.read::<ClaimBody>()).expect("the claim is stored and reads")
}

/// The promise "a claim held for approval is accepted by a person", at the Gate's door: a fact an import brought
/// waits. An AGENT of the vault who is shown it calls the pack's verb that accepts: refused with the word of a
/// model set over a person, and the claim waits on, though the body wrote "a human" as the writer and though the
/// Owner said yes to the agent's act (a yes to an agent's act does not make it a person's accept). A statement the
/// body labels as a person's is refused for the agent, and what the agent brings in is stored as an agent's. A
/// person's call of the same verb accepts the fact, and what that person states is stored as a human's.
#[test]
fn an_agents_call_of_a_packs_verb_does_not_accept_a_claim_held_for_a_person_and_writes_as_an_agent() {
    let mut vault = vault();
    let page = page(&mut vault, "a page at home");
    let topic: Id = vault.owner(verbs::PUT_TOPIC, &TopicArgs { name: "cellars".into(), text: "a text at home".into(), page, made_up_view: false }, home());
    let fact: Id = vault.owner(verbs::IMPORT_FACT, &FactArgs { topic, value: "cellars are cool".into(), page }, home());
    let key = claim_key(EntityId(topic), ClaimId(fact));
    assert_eq!(stored(&mut vault, &key).approval, ApprovalState::Proposed, "what an import brings waits for a person");

    let scout = vault.let_in_agent("Scout", Some(home()));
    let refusals = confirmed(&mut vault, &scout.key, verbs::ACCEPT_FACT, &(topic, fact));
    assert!(refusals.iter().any(|refusal| refusal.word.as_str() == "memory.model_over_person"), "an agent's accept through the pack's verb, also after the Owner's yes to that act: {refusals:?}");
    assert_eq!(stored(&mut vault, &key).approval, ApprovalState::Proposed, "the claim waits on");
    let who: Option<Writer> = vault.done_by(Some(scout.key), verbs::WHO_WRITES, &(), home());
    assert_eq!(who, Some(Writer { id: scout.person.0, class: WriterClass::Agent }), "the door answers the proved writer: the agent, as an agent");
    // The body labels this statement "stated by a user" and writes "a human": Memory judges the label for an agent.
    let refusals = confirmed(&mut vault, &scout.key, verbs::STATE_FACT, &FactArgs { topic, value: "cellars are dry".into(), page });
    assert!(refusals.iter().any(|refusal| refusal.word.as_str() == "memory.source_not_the_writers"), "an agent's statement under a person's label: {refusals:?}");
    // A label every writer may use: the statement lands, as an agent's.
    let refusals = confirmed(&mut vault, &scout.key, verbs::IMPORT_FACT, &FactArgs { topic, value: "cellars are damp".into(), page });
    assert!(refusals.is_empty(), "what the agent brings in lands after the Owner's yes: {refusals:?}");
    let stated: Vec<Writer> = vault.rows_of::<ClaimBody>(&TABLE_CLAIM).into_iter().filter(|claim| claim.value == "cellars are damp").map(|claim| claim.writer).collect();
    vault.reopen();
    assert_eq!(stated, vec![Writer { id: scout.person.0, class: WriterClass::Agent }], "what the agent states is stored as an agent's, whatever the body wrote");

    let bea = vault.let_in("Bea", Some(home()));
    let who: Option<Writer> = vault.done_by(Some(bea.key), verbs::WHO_WRITES, &(), home());
    assert_eq!(who, Some(Writer { id: bea.person.0, class: WriterClass::Human }), "a person writes as a human");
    let () = vault.done_by(Some(bea.key), verbs::ACCEPT_FACT, &(topic, fact), home());
    let accepted = stored(&mut vault, &key);
    assert!(accepted.approval == ApprovalState::Approved && accepted.belief == BeliefState::Believed, "a person's accept through the same verb: believed");
    // The other way round: the body writes "a human" in a person's own act, and it stands.
    let own: Id = vault.done_by(Some(bea.key), verbs::STATE_FACT, &FactArgs { topic, value: "cellars are quiet".into(), page }, home());
    assert_eq!(stored(&mut vault, &claim_key(EntityId(topic), ClaimId(own))).writer, Writer { id: bea.person.0, class: WriterClass::Human }, "what a person states through the pack's verb is stored as a human's");
}
