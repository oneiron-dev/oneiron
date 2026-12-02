//! The declaration and the pure parts the body adds.

use crate::{body, declaration};

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin());
    let _ = body();
}
