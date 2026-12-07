//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.1 4898df34b4ded5e1f1eb4a2e45770d74de9fbf8dede0e4fb69c942a4ca568bc2");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
