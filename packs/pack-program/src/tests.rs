//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.14.0 1f48398a61c6d6ca7cba670612fe0d93ac88c72918e02f22da06f092d5c104a5",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
