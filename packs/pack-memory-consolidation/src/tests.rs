//! The declaration's own tests.

use crate::{declaration, keys};
use core_pack::validate;

/// The declaration validates, its pin is stable and the body's, and its bytes read back.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_its_bytes_read_back() {
    let d = declaration();
    validate(&d).expect("the declaration validates");
    assert_eq!(d.pin(), declaration().pin());
    assert_eq!(d.pin(), core_pack_api::CompiledBody::pin(&crate::body()));
    assert_eq!(core_pack_api::Declaration::decode(&d.encode()).expect("it reads back"), d.canonical());
}

/// Two keys are risky and every other is normal (the brief's ruling (a)).
#[test]
fn the_two_risky_keys_are_marked_and_no_other() {
    let d = declaration();
    let risky: Vec<_> = d.keys.iter().filter(|k| !k.set_by.is_normal()).map(|k| k.name.clone()).collect();
    assert_eq!(risky, vec![keys::FANOUT_TAINTED, keys::MAY_LIFT_RESTRICTION]);
}
