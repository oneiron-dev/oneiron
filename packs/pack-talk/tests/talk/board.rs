//! The entry that fills the context board's port `board.section`: the port is the board's own.

use pack_talk::board_section::{FILL, PORT};

/// The port this pack fills and its operation are the board's own, by name.
#[test]
fn the_port_this_pack_fills_and_its_operation_are_the_boards_own_names() {
    assert_eq!(
        (PORT, FILL),
        (
            pack_context_board::port::SECTION,
            pack_context_board::port::FILL
        )
    );
}
