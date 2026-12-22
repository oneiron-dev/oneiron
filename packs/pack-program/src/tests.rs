//! The declaration, pinned.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.8.0 4ec0cc3a3ba32dcf934fde996889912e7670f809ce40624427e374368f308c37",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
