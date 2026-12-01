//! The pack's own tests, run alone: the declaration and the pure parts. The pack in a real vault is `tests/clipboard/`.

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
            NameTable::Power => [core_pack_api::decls::grant::powers::READ, core_pack_api::decls::grant::powers::DELETE].contains(name),
            _ => false,
        }
    }
}

/// The declaration validates, its pin is stable and the body's, its bytes read back, every name resolves, and
/// every word sits under the pack's name.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the clipboard pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()));
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&TheCore), Vec::new());
    for word in words::RECEIPT_ALL.iter().chain(words::ERROR_ALL) {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}
