//! The pack's own tests, run alone: the declaration, the reading of Linear's answers, and the merge's rules as
//! properties. The pack in a real vault is `tests/linear/`.

use crate::*;
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::{CompiledBody, Declaration, NameTable, NameTables};

/// The names the pack uses that are not its own: Check-in's classes, and the verbs of `tasks` it asks to call and
/// the port of `tasks` it fills (NAMES[tasks]).
struct TheCoreAndTasks;

impl NameTables for TheCoreAndTasks {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => classes::ALL.contains(name),
            NameTable::Power => name.as_str().starts_with("tasks."),
            NameTable::Port => name == &ports::TASKS_TRACKER,
            _ => false,
        }
    }
}

/// The promise of the declaration: it validates, its pin is stable and the body's, its bytes read back, and every
/// name it uses is its own, the core's or the published names of `tasks`.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the linear pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()));
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&TheCoreAndTasks), Vec::new());
    for word in words::ERROR_WORDS.iter().chain(words::RECEIPT_WORDS) {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}
