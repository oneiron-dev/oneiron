//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.3.0 efd145c9ab85e1b2a5d59099390dd996cfa0b30263d02a0dc77b3e455bf885cf",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
