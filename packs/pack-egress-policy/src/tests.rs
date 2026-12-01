//! The declaration and the pure parts, run alone (`cargo test -p pack-egress-policy --lib`).

use crate::*;

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the declaration validates");
    assert_eq!(d.pin(), declaration().pin());
}
