//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.5.0 16f86c395edc8e6e542928f0a1da1029a3c7d0fda1a7bdebc484ee56681f4a71",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
