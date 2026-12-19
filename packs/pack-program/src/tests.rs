//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.3.0 237301ad07872c117aee3f0d696c0f43df12da2c9658281db6f64bfe297c832b",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
