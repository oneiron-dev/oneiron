//! Shared integration harness. Keep the guard-selected `definition_lines` target separate.

#[path = "../definition_lines/calls.rs"]
pub mod calls;

mod bind_resident;
mod fork_blocks;
mod owner_key_definitions;
mod two_miras;
mod wake_model_list;
