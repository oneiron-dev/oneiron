//! Declaration pin test for `pack-keepsake`.

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION.
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.10.0 b02cd38409f512ba2739001f54bfbac7cabb2a6044ffd39bcc3b4f965d8e6bb0",
    );
}

#[rustfmt::skip]
#[path = "../../declaration_pin.rs"]
mod declaration_pin;
