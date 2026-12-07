//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.11 563219cd0d408b7d1649cd809ff74f3d629a543b6cac62f4eef97440925e90a2");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
