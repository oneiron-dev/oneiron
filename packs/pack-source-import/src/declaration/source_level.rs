//! The Setting `import.source.level`: how far the vault trusts what ONE attached source brings.

use crate::{keys, kinds};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Sync, Value};

/// The level every attached source starts at.
const STANDARD: Name = Name::new("standard");

/// One value at the row of each attached source and at no other place, so no value covers two sources. The feed of
/// a harness is one attachment like any other: its level holds for every session run under it, and neither the
/// format of a log nor what a transcript says of itself chooses it. A document leads to it by its lineage, which
/// names the source's row. The value goes with that row and stays on the machine it was set on, as every value at a
/// pack's row does.
///
/// The key has no order, so the value set at the row decides; one that cannot be read reads `standard`, never
/// `trusted`. Its mark is normal: whoever holds the ordinary Grant for Settings changes it.
pub(super) fn decl() -> KeyDecl {
    let standard = Value::Name(STANDARD);
    KeyDecl::new(
        keys::SOURCE_LEVEL,
        standard.clone(),
        standard,
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Row])
    .rows_of(&[kinds::SOURCE])
    .sync(Sync::Install)
}
