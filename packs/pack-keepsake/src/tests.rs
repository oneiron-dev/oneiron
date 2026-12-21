//! Declaration pin test for `pack-keepsake`.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION.
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.3.0 2cd1982eb1e715a1817cfd33164d948f4f32335581a4a4c1d0717dad39dcb5ea",
    );
}

#[rustfmt::skip]
#[path = "../../declaration_pin.rs"]
mod declaration_pin;
