//! The declaration and the pure rules.
use crate::declaration;

#[test]
fn the_declaration_is_stable() {
    assert_eq!(declaration().pin(), declaration().pin());
}
