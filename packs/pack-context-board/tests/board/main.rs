//! The context board in a real, rooted vault, through the base host and the real Gate: `open`, `call`, `tick`,
//! every row written through a verb. One binary; each test is named as the sentence it proves.

mod board_forms;
mod board_room_pin_drop;
mod board_room_pin_policy;
mod facets;
mod fixtures;
mod gate;
mod memories_and_fold_note;
#[path = "../../../test_memory.rs"]
pub mod memory;
mod mixed_scope_room;
mod pins;
mod room;
mod set_up;
#[path = "../../../test_agent_pack.rs"]
pub mod support;
mod views;
