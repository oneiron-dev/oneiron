//! The declaration and the pure parts on their own.

use crate::{declaration, PACK};

#[test]
fn the_declaration_is_named_by_the_pack_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(d.name, PACK);
    assert_eq!(d.pin(), declaration().pin(), "the same declaration pins the same");
}
