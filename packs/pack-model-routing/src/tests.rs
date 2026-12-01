//! The declaration and the pure parts, on their own.

use crate::declaration;

#[test]
fn the_declaration_is_valid_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the declaration validates");
    assert_eq!(d.pin(), declaration().pin());
}
