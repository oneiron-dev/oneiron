//! The pack's own tests, run alone: the declaration, the table of requests, and the pure parts.

use crate::gce::{PACK, words};
use crate::{body, declaration};
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::{CompiledBody, Declaration, NameTable, NameTables};

/// The names the pack uses that are not its own: Check-in's classes, and the port it fills, which gpu-jobs offers.
struct TheCoreAndGpuJobs;

impl NameTables for TheCoreAndGpuJobs {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => classes::ALL.contains(name),
            NameTable::Port => name == &crate::rent_port::PORT,
            _ => false,
        }
    }
}

/// The promise of the declaration: it validates, its pin is stable and the body's, its bytes read back, and every
/// name it uses is its own, the core's or the port it fills.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the GCE pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()), "one pin, made twice and held by the body");
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&TheCoreAndGpuJobs), Vec::new(), "every class, effect, power and port it names is declared");
    for word in words::ERROR_WORDS.iter().chain(words::STATE_WORDS.iter()) {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}
