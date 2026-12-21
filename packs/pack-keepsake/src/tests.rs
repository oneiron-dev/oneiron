//! Declaration pin test for `pack-keepsake`.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION.
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 cc9e1d6db66716772df10fbb70fac28923373ef09da5cd3223ec631ee06c39b4",
    );
}

#[rustfmt::skip]
#[path = "../../declaration_pin.rs"]
mod declaration_pin;
