//! The declaration and the pure parts added by the first build (the ported modules keep their tests beside them).

use crate::*;
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::{CompiledBody, Declaration, NameTable, NameTables};

/// The names the core owns that the pack uses: Check-in's classes and Grant's read power.
struct TheCore;

impl NameTables for TheCore {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => classes::ALL.contains(name),
            NameTable::Power => name == &core_pack_api::decls::grant::powers::READ,
            _ => false,
        }
    }
}

#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the identity pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()), "one pin, made twice and held by the body");
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&TheCore), Vec::new(), "every class, effect, power and port it names is declared");
    for word in words::ERRORS.iter().chain(words::RECEIPTS) {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}
