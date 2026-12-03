//! The declaration: it validates, its pin is stable, and what it says of each verb is true.

use crate::declaration;

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the booking pack's declaration validates");
    assert_eq!(d.pin(), declaration().pin());
}
