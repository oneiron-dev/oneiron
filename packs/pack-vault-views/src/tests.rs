//! The declaration and the pure parts.

use crate::declaration;

#[test]
fn the_declaration_pins_the_same_twice() {
    assert_eq!(declaration().pin(), declaration().pin());
}
