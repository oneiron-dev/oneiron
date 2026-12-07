//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.5 f6a26a1552d1a070f5c83b93c2452537cba1b3115fd0f9020564215d36702c44");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
