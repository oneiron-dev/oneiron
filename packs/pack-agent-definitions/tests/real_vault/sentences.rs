//! The sentences of the gate (the pack brief, section 6) that the core as it stands lets pass, and the four every
//! pack owes (the guide, part 6). A sentence that cannot pass is NOT PASSED in `NOTES.md`, with its need.

use crate::harness::{Vault, heron_counter, home};
use core_gate::types::CallAnswer;
use pack_agent_definitions::forms::{DefinitionListed, ListArgs};
use pack_agent_definitions::{verbs};
use proofs_host::{decode};

fn done_as<T: serde::de::DeserializeOwned>(answer: CallAnswer) -> T {
    match answer {
        CallAnswer::Done { output, .. } => decode(&output),
        other => panic!("the act was not applied: {other:?}"),
    }
}

/// Owed 2: closed, reopened and ticked, the same definition reads back, once.
#[test]
fn close_reopen_and_tick_give_the_same_definition_once() {
    let mut vault = Vault::installed();
    let saved = vault.save_new(heron_counter());
    let before = vault.get(saved.made.definition);
    vault.reopen();
    vault.ticks(3);
    assert_eq!(vault.get(saved.made.definition), before);
    let listed: Vec<DefinitionListed> = vault.owner(verbs::LIST, &ListArgs::default(), home());
    assert_eq!(listed.len(), 1, "one definition, not one per open");
}

/// True when `bytes` holds `part` anywhere.
fn holds(bytes: &[u8], part: &[u8]) -> bool {
    bytes.windows(part.len()).any(|w| w == part)
}
