//! A source level belongs to one tool or one server. Inheritance is not a raw Setting read.

use crate::{keys, kinds};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Sync, Value};

pub(super) fn key() -> KeyDecl {
    let standard = Value::Name(Name::new("standard"));
    KeyDecl::new(
        keys::SOURCE_LEVEL,
        standard.clone(),
        standard,
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Row])
    .rows_of(&[kinds::TOOL, kinds::SERVER])
    .sync(Sync::Install)
}
