//! The two laws of this pack that are reckoned and not stored, over generated values: whose lists a place wears, and
//! what its layers look like together. And the pin of its declaration.

use crate::body::folded;
use crate::forms::Look;
use crate::rows::{containing, vault_place};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::{Axis, Place};
use proptest::collection::{btree_map, vec};
use proptest::prelude::*;

/// One of a few ids, so that generated places often contain one another.
fn id() -> impl Strategy<Value = Id> {
    (0..2u8).prop_map(|n| Id::of(Purpose::new("themes.tests"), &[&[n]]))
}

/// A place in one of a few worlds, the vault's own among them.
fn place() -> impl Strategy<Value = Place> {
    let world = prop_oneof![Just(vault_place().world), id()];
    let axis = || prop_oneof![Just(Axis::Whole), id().prop_map(Axis::One)];
    let axes = (world, axis(), axis(), axis());
    axes.prop_map(|(world, facet, relationship, project)| Place {
        world,
        facet,
        relationship,
        project,
    })
}

fn look() -> impl Strategy<Value = Look> {
    btree_map("[a-c]", "[x-z]", 0..3)
}

proptest! {
    /// The lists worn at a place are those of the places that contain it and of no other: the vault's own first, its
    /// own last, and none before one that it is inside of.
    #[test]
    fn a_place_wears_the_lists_of_what_contains_it_the_widest_first(asked in place(), other in place()) {
        let places = containing(&asked);
        let contains = other == vault_place() || asked.is_inside(&other);
        prop_assert_eq!(places.contains(&other), contains);
        prop_assert_eq!((places.first(), places.last()), (Some(&vault_place()), Some(&asked)));
        for (n, wide) in places.iter().enumerate() {
            prop_assert!(!places[n + 1..].iter().any(|narrow| wide.is_inside(narrow)));
        }
    }

    /// Each key of the look is the value of the top-most layer that names it, and no other key is there.
    #[test]
    fn a_key_of_the_look_is_the_top_most_layers_that_names_it(layers in vec(look(), 0..5)) {
        let whole = folded(layers.iter());
        for key in ["a", "b", "c"] {
            let top = layers.iter().rev().find_map(|look| look.get(key));
            prop_assert_eq!(whole.get(key), top);
        }
    }
}

/// The declaration under its VERSION, on one line (row pack-declaration-pin, q56): see `packs/declaration_pin.rs`.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.1.0 a1431e5818c1d6b056ff2a846a5c98e74c84c1cc874cfaeab1ea472dcdd0adc2",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
