//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.10 bbce7481bc5cf8bab1d87ee29f57ddf06be086b4a0723c58ebbac0040dc0ae85");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
