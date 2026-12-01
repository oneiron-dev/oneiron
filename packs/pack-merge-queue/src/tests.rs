//! The declaration and the pure parts on their own.

use crate::declaration;
use core_pack::validate;

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    validate(&d).expect("the declaration of the merge queue validates");
    assert_eq!(d.pin(), declaration().pin());
    assert_eq!(d.canonical().encode(), core_pack_api::Declaration::decode(&d.encode()).expect("it decodes").canonical().encode());
}
