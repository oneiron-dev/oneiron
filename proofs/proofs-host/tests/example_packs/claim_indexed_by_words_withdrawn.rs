//! Need CASE-INDEX-STRIKE, end to end: a pack's claim kind INDEXED BY WORDS is stated and then withdrawn by the
//! pack's verb, and the withdraw COMMITS through the Gate. Memory indexes the withdrawn claim again at the same keys;
//! its batch answers one step at each key, so the Gate's door on steps beside a move (`MadeByMemory::touched_beside`)
//! takes it, and the claim's word entries stand as before.

use super::library::{self, FactArgs, PageArgs, TopicArgs, kinds, verbs};
use super::memory_from_a_body::elsewhere;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{BeliefState, ClaimBody, ClaimId, EntityId, claim_key};
use proofs_host::{Build, Vault};

/// The library pack with its fact kind found by its words.
fn vault_with_facts_by_words() -> Vault {
    let mut declaration = library::declaration();
    declaration.kinds.iter_mut().filter(|kind| kind.name == kinds::FACT).for_each(|kind| kind.indexed.words = true);
    let mut vault = Vault::open(Build::default().with_pack(declaration.clone(), library::body_of(declaration.clone())));
    vault.install(&declaration);
    vault
}

/// The door: the Owner states a fact of a kind indexed by its words and withdraws it with the pack's verb; the
/// withdraw lands (the claim is closed and kept), and the word index holds the same keys after it as before (what
/// each entry says is compared in core-memory's `index_one_step_per_key`).
#[test]
fn a_packs_claim_indexed_by_words_is_withdrawn_through_the_gate_and_its_entries_stand() {
    let mut vault = vault_with_facts_by_words();
    let page: Id = vault.owner(verbs::ADD_PAGE, &PageArgs { text: "a page about cellars".into() }, elsewhere());
    let topic: Id = vault.owner(verbs::PUT_TOPIC, &TopicArgs { name: "cellars".into(), text: "a text about cellars".into(), page, made_up_view: false }, elsewhere());
    let fact: Id = vault.owner(verbs::STATE_FACT, &FactArgs { topic, value: "cellars keep wine cool all year".into(), page }, elsewhere());
    let key = claim_key(EntityId(topic), ClaimId(fact));
    let index_keys = |vault: &mut Vault| {
        let rows = vault.stored_rows();
        vault.reopen();
        let index: Vec<_> = rows.iter().filter(|(at, _)| at.table.as_str().starts_with("memory.index.words.")).map(|(at, _)| at.clone()).collect();
        let claim = rows.into_iter().find(|(at, _)| *at == key).and_then(|(_, row)| row.read::<ClaimBody>()).expect("the claim is stored");
        (index, claim)
    };
    let (before, _) = index_keys(&mut vault);
    assert!(!before.is_empty(), "the fact is indexed by its words");

    let () = vault.owner(verbs::WITHDRAW_FACT, &(topic, fact), elsewhere());
    let (after, claim) = index_keys(&mut vault);
    assert_eq!(claim.belief, BeliefState::Withdrawn, "the withdraw committed: closed, and kept");
    assert_eq!(after, before, "the claim's word entries stand, indexed again at the same keys");
}
