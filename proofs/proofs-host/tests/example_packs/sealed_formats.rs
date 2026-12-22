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
