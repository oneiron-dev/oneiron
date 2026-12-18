//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 2e784bcaaa532509ddb6c1f2fa31c154e3da802416486ac2592a59050a97635f",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
