//! The promises of the declaration.

use crate::{body, declaration, keys};
use core_pack::validate;
use core_pack_api::CompiledBody;
use core_pack_api::decls::setting::SetBy;

/// The declaration validates, its pin is stable and the body's.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the heal pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()), "one pin, made twice and held by the body");
}

/// Ruling (a): `heal.auto` is the one risky key.
#[test]
fn heal_auto_is_the_one_risky_key() {
    let risky: Vec<_> = declaration().keys.into_iter().filter(|key| key.set_by == SetBy::Risky).map(|key| key.name).collect();
    assert_eq!(risky, vec![keys::AUTO]);
}
