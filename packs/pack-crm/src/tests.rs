//! The declaration on its own: it validates, its pin is stable, every name it uses resolves.

use crate::{body, declaration};
use core_pack_api::{CompiledBody, Declaration};

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let decl = declaration();
    core_pack::validate(&decl).expect("the crm pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()), "one pin, made twice and held by the body");
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
}
