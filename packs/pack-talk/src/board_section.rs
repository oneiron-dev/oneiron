//! The context board's port `board.section`, which this pack fills with the reader's room: its recent turns as
//! references. The forms are the board's, from the crate of the forms the pack `context-board` publishes.
// NAMES[context-board]: the port and its operation. A test compares both names with the board's own.

use core_pack_api::base::register::Name;
pub use forms_board::{SectionAnswer, SectionRequest};

/// The board's port and its one operation.
pub const PORT: Name = Name::new("board.section");
pub const FILL: Name = Name::new("board.section.fill");
