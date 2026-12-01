//! A pack's sealed formats in its declaration (the encryption switch, join line C8), from a pack's seat.

use super::library;
use core_pack_api::base::register::Name;
use core_pack_api::decls::secret::{CapsuleClass, SealedFormatDecl};
use core_pack_api::{ActInput, Declaration};
use proofs_host::{Build, Vault, refused};

/// FOR A PACK'S BUILDER, the six lines: each purpose the pack's capsules are sealed for, with the class they are
/// registered under. A purpose is under the pack's own name, is one the pack declares, and is named once.
fn declaration() -> Declaration {
    let mut d = library::declaration();
    d.words.purposes = vec![Name::new("library.sealed_card"), Name::new("library.lent_card")];
    d.sealed_formats = vec![
        SealedFormatDecl { purpose: Name::new("library.sealed_card"), class: CapsuleClass::KeptForYears },
        SealedFormatDecl { purpose: Name::new("library.lent_card"), class: CapsuleClass::BetweenYourMachines },
    ];
    d
}

/// A pack that declares its sealed formats installs through the Gate and the catalogue keeps them; a declaration
/// that names one purpose twice, or a purpose that is not the pack's own, is refused at the install in Pack's
/// words. A declaration that names none is the declaration it was (its pin is the one it had).
#[test]
fn a_pack_that_declares_its_sealed_formats_installs_and_a_purpose_named_twice_or_not_its_own_is_refused() {
    let declared = declaration();
    assert_ne!(declared.pin(), library::declaration().pin(), "a declaration that names sealed formats is another declaration");
    let mut vault = Vault::open(Build::default().with_pack(declared.clone(), library::body_of(declared.clone())));
    vault.install(&declared);
    assert!(vault.tables_holding(b"library.sealed_card").iter().any(|table| table.starts_with("pack.catalogue")), "the catalogue keeps the declared formats");
    vault.reopen();

    let install = |vault: &mut Vault, d: &Declaration| vault.owner_frame(core_pack::verbs::INSTALL, ActInput { args: d.encode(), ..ActInput::default() }, core_vault::log::log_place());
    let mut twice = declaration();
    twice.sealed_formats.push(SealedFormatDecl { purpose: Name::new("library.sealed_card"), class: CapsuleClass::BetweenYourMachines });
    let refusal = refused(install(&mut vault, &twice));
    assert_eq!(refusal.word, core_pack::words::DECLARED_TWICE, "{}", refusal.why);
    let mut not_its_own = declaration();
    not_its_own.sealed_formats.push(SealedFormatDecl { purpose: Name::new("secret.world_key_wrap"), class: CapsuleClass::KeptForYears });
    let refusal = refused(install(&mut vault, &not_its_own));
    assert_eq!(refusal.word, core_pack::words::NOT_UNDER_OWN_NAME, "{}", refusal.why);
}
