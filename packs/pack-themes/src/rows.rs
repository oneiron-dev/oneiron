//! The rows beside a theme's own, and the places whose lists are worn at a place.
//!
//! A theme's name is the label of its own row, an entity of Memory's. Its SHEET holds the rest, keyed under it, so an
//! erase of the theme takes both. A LAYER is one theme in one list. A list is no row of its own: it is the layers under
//! one beginning of a key, so each is put on and taken off alone, and no write replaces a list.

use crate::forms::Look;
use crate::{kinds, purposes};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// What a theme holds beside its name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Sheet {
    /// What the theme's id was made of: a new name is written to the same row by it.
    pub origin: Id,
    pub maker: Id,
    pub look: Look,
    pub style: String,
    pub withdrawn: bool,
}

/// One theme in one list, at the place of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LayerRow {
    pub theme: Id,
    /// Of two layers of a list the one with the higher rank lies over the other.
    pub rank: u64,
    /// False once it is taken off: the row stays and says so, and wearing the theme again writes the same row.
    pub on: bool,
}

pub(crate) fn theme_key(theme: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, theme)
}

pub(crate) fn sheet_key(theme: Id) -> RowKey {
    let key = [theme.to_stored().as_slice(), b"/sheet"].concat();
    RowKey::new(kinds::SHEET, key)
}

/// The beginning of the keys of one list: `<place>/` for the list everybody sees there, and `<person>/<place>/` for a
/// person's own, which goes with that person's erase.
pub(crate) fn list_prefix(place: &Place, person: Option<Id>) -> Vec<u8> {
    let place = postcard::to_allocvec(place).expect("a place encodes: plain data");
    let place = Id::of(purposes::PLACE, &[&place]);
    let of_the_list = person.into_iter().chain([place]);
    of_the_list
        .flat_map(|id| [id.to_stored().as_slice(), b"/"].concat())
        .collect()
}

pub(crate) fn layer_key(place: &Place, person: Option<Id>, theme: Id) -> RowKey {
    let mut key = list_prefix(place, person);
    key.extend(theme.to_stored());
    RowKey::new(kinds::LAYER, key)
}

/// The vault's own place (`core_vault::log::log_place`), which contains every place.
pub(crate) fn vault_place() -> Place {
    Place::whole_world(Id::of(Purpose::new("vault.log_place"), &[]))
}

/// The places that contain `place`, the widest first: the vault's own, the whole World, then the places narrowed on
/// ever more of the axes that `place` is narrowed on, itself the last.
pub(crate) fn containing(place: &Place) -> Vec<Place> {
    let steps = |axis: Axis| BTreeSet::from([Axis::Whole, axis]);
    let mut places = BTreeSet::from([(0, vault_place())]);
    for facet in steps(place.facet) {
        for relationship in steps(place.relationship) {
            for project in steps(place.project) {
                let outer = Place {
                    world: place.world,
                    facet,
                    relationship,
                    project,
                };
                places.insert((narrowness(&outer), outer));
            }
        }
    }
    places.into_iter().map(|(_, place)| place).collect()
}

/// 0 for the vault's own place, 1 for a whole World, and 1 more for each axis a place is narrowed on.
fn narrowness(place: &Place) -> usize {
    if *place == vault_place() {
        return 0;
    }
    let axes = [place.facet, place.relationship, place.project];
    1 + axes.iter().filter(|axis| **axis != Axis::Whole).count()
}
