//! The pack's own tests of its declaration and its pure rules that join several modules.

use crate::*;
use core_pack::validate;
use core_pack_api::Declaration;

#[test]
fn the_declaration_validates_and_the_body_is_pinned_to_it() {
    let decl = declaration();
    validate(&decl).expect("the browser pack's declaration validates");
    assert_eq!(core_pack_api::CompiledBody::pin(&body()), decl.pin());
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
}
