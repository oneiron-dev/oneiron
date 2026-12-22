//! Declaration pin test for `pack-keepsake`.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION.
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.7.0 581826da7ad41c0e1a07c1b03c6cc1d05ec7fe38527f147a96f33321f867544b",
    );
}

#[rustfmt::skip]
#[path = "../../declaration_pin.rs"]
mod declaration_pin;
