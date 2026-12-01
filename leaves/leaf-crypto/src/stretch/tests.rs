//! The public stretch's holder: the derived key is handed back on the heap, wiped
//! there when dropped, and no caller can print it.

use super::stretch_passphrase;
use crate::keys::{Argon2Cost, Passphrase};
use crate::stack_probe;

/// The promise: the public stretch hands its output back in a holder whose `Debug`
/// prints no byte, and leaves no copy of the output below its caller, in the build
/// this test is compiled in: handing the holder back moves a pointer.
#[test]
fn the_public_stretch_prints_no_byte_and_leaves_no_copy_below_its_caller() {
    let passphrase = Passphrase::new(b"a made-up passphrase of a test 0123456789").expect("p");
    let cost = Argon2Cost {
        m_kib: 19 * 1024,
        t: 1,
        p: 1,
    };
    let mut held = None;
    let after = stack_probe::run(96 * 1024, &mut || {
        held = Some(stretch_passphrase(&passphrase, &cost, &[7u8; 32]).expect("stretch"));
    });
    let held = held.expect("stretched");
    let left = after.depth_of(held.expose());
    eprintln!("public stretch: its output lies {left:?} bytes below its caller");
    assert_eq!(format!("{held:?}"), "StretchedPassphrase(redacted)");
    assert!(left.is_none(), "the output is left {left:?} bytes down");
}
