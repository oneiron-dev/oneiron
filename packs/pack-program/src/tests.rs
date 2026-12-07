//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.3 5702bf5374a82a94e27d56ee6daa8e6fc3d8f99b15330278356e2b850dfd954c");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
