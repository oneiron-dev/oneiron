//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.7 53940791e1822aae2f4e481a964422439a1bb471bbcf8110e42e3d3104dc1e14");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
