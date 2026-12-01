//! The pack's own tests, run alone: the declaration and the pure parts. The pack in a real vault is `tests/tasks/`.

use crate::*;
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::setting::SetBy;
use core_pack_api::{CompiledBody, Declaration, NameTable, NameTables};

/// The names the core owns that the pack uses: Check-in's classes and Grant's read power.
struct TheCore;

impl NameTables for TheCore {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => classes::ALL.contains(name),
            NameTable::Power => name == &core_pack_api::decls::grant::powers::READ,
            // The board's port, which the pack `board` offers when it is installed.
            NameTable::Port => name == &ports::BOARD_SECTION,
            _ => false,
        }
    }
}

/// The promise of the declaration: it validates, its pin is stable and the body's, its bytes read back, and every
/// name it uses is its own or the core's.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the tasks pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()), "one pin, made twice and held by the body");
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&TheCore), Vec::new(), "every class, effect, power and port it names is declared");
    for word in words::ALL.iter().chain(receipts::ALL) {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

/// The promise of the two risky keys: the guard on an ask's text and its width start risky, and no other key does.
#[test]
fn the_two_keys_of_the_guard_on_an_asks_text_are_risky_and_no_other_key_is() {
    let risky: Vec<Name> = declaration().keys.into_iter().filter(|key| key.set_by == SetBy::Risky).map(|key| key.name).collect();
    assert_eq!(risky, vec![keys::ASK_SECRET_LABEL_GUARD, keys::ASK_SECRET_LABEL_QUALIFIER_WORDS]);
}
