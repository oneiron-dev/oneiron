//! The wires in a rooted vault through the base host and the real Gate, called as fillers of `model.slot` by a small
//! stand-in of the offering pack (`caller.rs`), against a provider-shaped service on this machine's loopback.

#[path = "../wire_extra/terminal.rs"]
mod terminal;
#[path = "../../../test_agent_pack.rs"]
pub mod harness;
#[path = "../../../test_slot.rs"]
pub mod test_slot;

mod caller;
mod named;
mod own_server;
mod responses_store;
