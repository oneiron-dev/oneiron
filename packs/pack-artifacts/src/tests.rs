//! The declaration's own tests (the pure rules carry theirs in their modules).

use crate::*;
use core_pack::validate;
use core_pack_api::{CompiledBody, Declaration};

/// The declaration validates, its pin is stable and the body's, and its bytes read back.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_its_bytes_read_back() {
    let decl = declaration();
    validate(&decl).expect("the artifacts pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()));
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    for word in words::ALL.iter().chain(receipts::ALL) {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}
