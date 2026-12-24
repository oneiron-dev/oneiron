//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.1.0 e57cde96b06826a4ed761dd7871db0b7956ad5d9ea498e3734cac38901f53da0",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
