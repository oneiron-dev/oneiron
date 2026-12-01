//! The declaration and the pure parts on their own.

use crate::{declaration, keys};

#[test]
fn the_declaration_has_a_stable_pin_and_five_risky_keys() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin());
    assert_eq!(core_pack_api::Declaration::decode(&d.encode()).expect("the declaration reads back"), d.canonical());
    let risky: Vec<_> = d.keys.iter().filter(|key| !key.set_by.is_normal()).map(|key| key.name.clone()).collect();
    assert_eq!(risky, keys::RISKY.to_vec());
}
