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
