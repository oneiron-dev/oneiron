//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.2 f6852f58ecf213b5a78b3ea2d1918b488f7b196d383beca91c9572cf468d8264");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
