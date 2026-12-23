//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.10.0 67a85a4eb2746c59b5c1c4deac3d0d8849eacf39c859711ac13423d5bdc2b81a",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
