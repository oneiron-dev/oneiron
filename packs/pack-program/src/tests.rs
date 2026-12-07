//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.9 32e004f654d42e58520ffeb3c754910cb28d5e9d9064d3472b4c4adc84f8e260");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
