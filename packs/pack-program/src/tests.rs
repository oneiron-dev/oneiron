//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.7.0 771f397a6765af839378a715a4d7d0abf90c0ed2cbc3566910085d500fc97367",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
