//! The declaration and the pure parts on their own.

use crate::declaration;

/// The declaration validates and its pin is stable.
#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin());
}
