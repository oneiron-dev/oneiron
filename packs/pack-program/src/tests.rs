//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.11.0 15fdd885f81ce1bfa9f5de4e6a42369ee5122e7b7f9c6aa757fea1eccb5e3fa8",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
