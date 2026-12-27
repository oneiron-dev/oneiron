//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.15.0 091612d6b7b6c2a690291ece12192640a3c7b261de110d1745a146ee0518f3a4",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
