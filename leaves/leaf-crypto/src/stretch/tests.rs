use super::stretch_passphrase;
use crate::keys::{Argon2Cost, Passphrase};
use crate::stack_probe;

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
    assert_eq!(format!("{held:?}"), "StretchedPassphrase(redacted)");
    assert!(left.is_none(), "the output is left {left:?} bytes down");
}
