//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.13.0 9a2982c8633d24386770d3a44cde4491d0aa888002d21a75419f47de0489fdf7",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
