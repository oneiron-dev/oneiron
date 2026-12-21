//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.6.0 a261d3e9e45c1d044c71cf548867c968caa197ca82dfaca58501720cb2c7d78b",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
