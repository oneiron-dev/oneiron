//! The declaration and the pure parts.

use crate::declaration;

#[test]
fn the_declaration_validates() {
    let d = declaration();
    assert_eq!(core_pack::validate::validate(&d), Ok(()));
}
