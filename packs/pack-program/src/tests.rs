//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.4.0 6d92248da82eb6235653f17080bf6f71e69f14f5e96beee9385ae9b986d50a15",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
