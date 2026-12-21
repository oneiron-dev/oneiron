//! Declaration pin test for `pack-keepsake`.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION.
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.1.0 df0c20cd60ef15ad8de00760c43e28fea0d94094372c62cab9d1a7fa2c5a353d",
    );
}

#[rustfmt::skip]
#[path = "../../declaration_pin.rs"]
mod declaration_pin;
