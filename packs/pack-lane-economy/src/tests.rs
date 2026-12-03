//! The declaration, tried against the core's own check.

use crate::declaration;

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the lane economy's declaration validates");
    assert_eq!(d.pin(), declaration().pin());
}

#[test]
fn no_key_is_risky_and_a_lane_has_no_default_allowance() {
    let d = declaration();
    assert!(d.keys.iter().all(|k| k.set_by != core_pack_api::decls::setting::SetBy::Risky), "a lane's seconds are no money: no key is risky");
    let int = |name: &core_pack_api::base::register::Name| d.keys.iter().find(|k| &k.name == name).and_then(|k| k.default.as_int());
    assert_eq!(int(&crate::keys::ALLOWANCE), Some(0), "no lane until the Owner sets it");
    assert_eq!(int(&crate::keys::REVIEW_OVERDUE_AFTER), Some(604_800), "seven days");
    assert_eq!(int(&crate::keys::HOLD_TTL), Some(259_200));
}
