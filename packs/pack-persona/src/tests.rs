//! The pack's own tests: the declaration and the pure parts.

use crate::*;

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin(), "two builds of the declaration pin the same");
    assert_eq!(d.verbs.len(), 12);
}
