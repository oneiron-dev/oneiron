//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.1.12 d0e8f3a3c42163addd3333ec100030598705b6fba388716c694a6937ad58c4b4",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
