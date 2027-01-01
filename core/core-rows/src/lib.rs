//! `core-rows`: the row values every crate of the core and every pack is built against.
//!
//! One module per owner, values only, no logic of a notion:
//! - [`act`]: the parts of a signed act, and the one form of a notion's fold rule (owner: Vault).
//! - [`conversation`]: the four kinds of a person's conversation, written by one admitted keeper (need G50; owner: Memory).
//! - [`document`]: the handles of a text document (need G37): its id, a version, an operation, a cursor (owner: Memory).
//! - [`layout`]: the declared layout of a document (need G48): its containers, their ids, the one operation (owner: Memory).
//! - [`form`]: the stored form of a value, version 1: how a declaration and a row become bytes and a pin.
//! - [`memory`]: the entity, the record, a read's filter, a search's question and hits, and the calls a body may make
//!   of Memory (owner: Memory).
//! - [`replica`]: what is known of this copy of the vault (owner: Replica).
//! - [`scope`]: the place and the moment a row carries (owner: Scope).
//! - [`store`]: row key, stamp, row, draft, `Batch`, `View`, the steps of a change, the declaration of a kind (owner: Store).
//! - [`text_diff`]: what differs between two texts, as runs of characters: pure functions (owner: Memory).
//! - [`time`]: a measured length of time, or why there is none (owner: the Gate's measurement row).
//!
//! A pack reaches these through `core-pack-api`. No engine, no writer, no key bytes are named here, and nothing
//! here depends on a crate that holds rules.

pub mod act;
pub mod conversation;
pub mod document;
pub mod form;
pub mod layout;
pub mod memory;
pub mod replica;
pub mod readers;
pub mod scope;
pub mod shipped;
pub mod store;
pub mod text_diff;
pub mod time;
pub mod words;

// Stored ids in row keys and reader terms start with a rule byte and a 32-byte digest.
const STORED_ID_BYTES: usize = 33;

#[cfg(test)]
mod wire_golden;
