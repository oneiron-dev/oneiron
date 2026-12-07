//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.4 1081890413969c90ea7c626c6acecc10a2d09d60074772cc9fef3d2740b4cfe5");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
