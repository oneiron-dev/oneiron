//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 52ae6ab8f131cca8aa0934f7aad6074e606c0a0bd53857c7eccf158ba6cce6f6",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
