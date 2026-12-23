//! One fork choice per free-form kind, at each place of `tasks.fork_template`.
//!
//! Example project setting: `{"Map":{"function":{"Text":"Builder"}}}`.
//! An agent's `dials` can supply a different kind at the same key:
//! `{"key":"tasks.fork_template","value":{"Map":{"reviewer":{"Text":"Reader"}}}}`.

use crate::{keys, kinds};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Sync, Value};

pub(crate) fn key() -> KeyDecl {
    use PlaceKind::{Person, Project, Row, Vault};
    KeyDecl::new(
        keys::FORK_TEMPLATE,
        Value::Map(Default::default()),
        Value::Map(Default::default()),
        CompareRule::NotComparable,
    )
    .at(&[Vault, Project, Person, Row])
    .rows_of(&[kinds::TASK])
    .map_holds_names()
    .sync(Sync::Install)
}

/// Prepare an ordinary `setting.set` or `setting.set_at_row` value. Pass the map
/// at this slot only (empty for a new slot), never an inherited value. `None`
/// clears one kind, letting its next row decide. No write or authority lives here.
pub fn update(mut slot: Value, kind: &str, name: Option<&str>) -> Option<Value> {
    let Value::Map(map) = &mut slot else {
        return None;
    };
    match name {
        Some(name) => {
            map.insert(kind.to_owned(), Value::Text(name.to_owned()));
        }
        None => {
            map.remove(kind);
        }
    }
    Some(slot)
}
