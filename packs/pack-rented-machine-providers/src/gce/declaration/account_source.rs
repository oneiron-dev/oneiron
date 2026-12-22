//! The level of ONE connected account as a source of evidence. It is no permission to use the account.

use super::{keys, kinds};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Sync, Value};

/// One name at the row of each account and at no other place, so no value covers two accounts: `standard` until it is
/// set. This pack states no claim from an account; the level is declared so that every connected account has one. The
/// names have no order, so the value set at the row decides. Its mark is normal: whoever holds the ordinary Grant for
/// Settings changes it.
pub(super) fn key() -> KeyDecl {
    let standard = Value::Name(Name::new("standard"));
    KeyDecl::new(
        keys::SOURCE_LEVEL,
        standard.clone(),
        standard,
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Row])
    .rows_of(&[kinds::ACCOUNT])
    .sync(Sync::Install)
}
