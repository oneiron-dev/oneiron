//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.6 2ee0e6b812f3a875f8ae27f94e398c5b54099a326b72596474ac6dd285960d0d");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
