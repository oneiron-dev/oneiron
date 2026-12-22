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
