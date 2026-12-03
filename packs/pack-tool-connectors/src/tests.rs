//! The declaration's own promises. The pack in a real vault is `tests/tools/`.

use crate::*;
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::{CompiledBody, Declaration, NameTable, NameTables};

/// The names the pack uses that are not its own: Check-in's classes, Grant's read power, the slate's verbs.
struct TheCore;

impl NameTables for TheCore {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => classes::ALL.contains(name),
            // The core's read power, and the three verbs of the slate pack this pack calls.
            NameTable::Power => name == &core_pack_api::decls::grant::powers::READ || [slate_forms::DRAFT, slate_forms::DIFF, slate_forms::READ].contains(name),
            _ => false,
        }
    }
}

/// The promise of the declaration: it validates, its pin is stable and the body's, its bytes read back, and every
/// name it uses is its own or the core's.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the tools pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()), "one pin, made twice and held by the body");
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&TheCore), Vec::new(), "every class, effect, power and port it names is declared");
    for word in words::ERROR_WORDS.iter().chain(&words::RECEIPT_WORDS) {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}
