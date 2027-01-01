#![cfg(test)]
//! Inputs for Memory's public verbs. An empty origin names the act, a supplied one names a stable row.

use core_gate::core_body::part_a::memory::{PutEntityInput, PutRecordInput, StateClaimInput};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{EntityId, Source, Stake};
use core_pack_api::rows::scope::{Window, level};

pub fn entity(kind: Name, origin: impl AsRef<[u8]>, label: impl Into<String>) -> PutEntityInput {
    PutEntityInput {
        kind,
        origin: origin.as_ref().to_vec(),
        label: label.into(),
        fields: Default::default(),
        level: level::PRIVATE,
        written_from: vec![],
    }
}

pub fn record_input(origin: impl AsRef<[u8]>, text: &str) -> PutRecordInput {
    PutRecordInput {
        kind: Name::new("memory.record"),
        origin: origin.as_ref().to_vec(),
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: vec![],
        occurred: None,
    }
}

pub fn claim_input(
    subject: Id,
    predicate: &'static str,
    value: &str,
    origin: impl AsRef<[u8]>,
) -> StateClaimInput {
    StateClaimInput {
        kind: Name::new("memory.claim"),
        subject: EntityId(subject),
        predicate: Name::new(predicate),
        value: value.into(),
        holds: Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from: vec![],
        origin: origin.as_ref().to_vec(),
    }
}
