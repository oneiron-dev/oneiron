use crate::filing::valid_name;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::scope::{Axis, Place};
use std::collections::BTreeSet;

pub const REQUIRED: Name = Name::new("release.required");

pub fn key() -> KeyDecl {
    let empty = Value::Map(Default::default());
    KeyDecl::new(REQUIRED, empty.clone(), empty, CompareRule::NotComparable)
        .at(&[PlaceKind::Vault])
        .risky()
}

fn axis_key(axis: Axis) -> String {
    match axis {
        Axis::Whole => "*".into(),
        Axis::One(id) => id.to_hex(),
    }
}

/// `*` names Whole itself; it never matches a narrower axis.
pub fn place_key(place: Place) -> String {
    format!(
        "{}:{}:{}:{}",
        place.world.to_hex(),
        axis_key(place.facet),
        axis_key(place.relationship),
        axis_key(place.project)
    )
}

/// Only a list of distinct part names configures this place. An empty list counts.
pub fn required(place: Place, value: &Value) -> Option<Vec<String>> {
    let entries = value.as_map()?.get(&place_key(place))?.as_list()?;
    let mut names = BTreeSet::new();
    for entry in entries {
        let name = entry.as_text()?;
        if !valid_name(name) || !names.insert(name.to_owned()) {
            return None;
        }
    }
    Some(names.into_iter().collect())
}
