//! The encryption switch, join line C8, the install's side: what a declaration may say of its sealed formats.

use crate::{validate, words};
use core_base::register::Name;
use core_decls::secret::{CapsuleClass, SealedFormatDecl};
use core_pack_api::{Declaration, Version};

fn notes(formats: &[(&'static str, CapsuleClass)]) -> Declaration {
    let mut d = Declaration::new(Name::new("notes"), Version::new(1, 0, 0));
    d.sealed_formats = formats.iter().map(|(purpose, class)| SealedFormatDecl { purpose: Name::new(purpose), class: *class }).collect();
    d.words.purposes = vec![Name::new("notes.sealed_note"), Name::new("notes.shared_note")];
    d
}

/// A pack declares each sealed format under its own name, for a purpose it declares, and once: a purpose of the
/// core's or of another pack is refused, so is a purpose the pack does not declare, and so is one purpose with two
/// classes, whatever the order they were written in.
#[test]
fn a_sealed_formats_purpose_is_the_packs_own_and_is_named_once() {
    validate(&notes(&[("notes.sealed_note", CapsuleClass::KeptForYears), ("notes.shared_note", CapsuleClass::ToSomeoneElse)])).expect("two formats of the pack's own");
    let of_the_core = validate(&notes(&[("secret.world_key_wrap", CapsuleClass::KeptForYears)])).unwrap_err();
    assert_eq!(of_the_core.word, words::NOT_UNDER_OWN_NAME, "{of_the_core}");
    let not_declared = validate(&notes(&[("notes.another_note", CapsuleClass::KeptForYears)])).unwrap_err();
    assert_eq!(not_declared.word, words::UNKNOWN_REFERENCE, "{not_declared}");
    let twice = validate(&notes(&[("notes.sealed_note", CapsuleClass::KeptForYears), ("notes.sealed_note", CapsuleClass::BetweenYourMachines)])).unwrap_err();
    assert_eq!(twice.word, words::DECLARED_TWICE, "{twice}");
}
