//! `core-rows`: the row values every crate of the core and every pack is built against.
//!
//! One module per owner, values only, no logic of a notion:
//! - [`memory`]: the entity, the record, a read's filter, a search's question and hits, and the calls a body may make
//!   of Memory (owner: Memory).
//! - [`replica`]: what is known of this copy of the vault (owner: Replica).
//! - [`scope`]: the place and the moment a row carries (owner: Scope).
//! - [`store`]: row key, stamp, row, draft, `Batch`, `View`, the steps of a change, the declaration of a kind (owner: Store).
//!
//! A pack reaches these through `core-pack-api`. No engine, no writer, no key bytes are named here, and nothing
//! here depends on a crate that holds rules.

pub mod memory;
pub mod replica;
pub mod scope;
pub mod store;
