//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.12.0 2852259e36fb59446470f69cb511579be70f032026e7394115aa6ed22c95a1dc",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
