//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.9.0 8a997cba80ea5e40b8953e09becc103d8ac618b478ffacc83a3a254fcd85a966",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
