//! The two laws of this pack that are reckoned and not stored, over generated values: whose lists a place wears, and
//! what its layers look like together. And the pin of its declaration.

use crate::body::{LayerCast, folded, resolve_cast};
use crate::forms::{AvatarSeen, FaceSeen, Look};
use crate::rows::{containing, vault_place};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::{Axis, Place};
use proptest::collection::{btree_map, vec};
use proptest::prelude::*;
use std::collections::BTreeMap;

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

    /// In one theme a person's shown avatar is their standing pick, else the last-added readable
    /// avatar; across layers the top-most layer with a readable avatar for that person wins;
    /// spares come whole from the top-most layer that has any readable spare.
    #[test]
    fn shown_avatar_and_spares_follow_pick_last_added_and_top_most_layer(
        spec in vec(
            (
                vec((prop_oneof![Just(None), (0..3u8).prop_map(Some)], 0..10u32), 0..5),
                vec((0..3u8, 0..6usize), 0..3),
            ),
            0..4,
        )
    ) {
        let make_id = |tag: u8, n: u8| Id::of(Purpose::new("themes.tests"), &[&[tag, n]]);
        let mut next_avatar: u8 = 0;
        let mut layers_avatars: Vec<Vec<AvatarSeen>> = Vec::new();
        let mut layers_picks: Vec<BTreeMap<Id, Vec<Id>>> = Vec::new();
        for (layer_idx, (entries, picks)) in spec.into_iter().enumerate() {
            let theme = make_id(1, layer_idx as u8);
            let mut avatars = Vec::new();
            for (who_opt, face_num) in entries {
                let avatar = make_id(2, next_avatar);
                next_avatar = next_avatar.wrapping_add(1);
                avatars.push(AvatarSeen {
                    avatar,
                    theme,
                    who: who_opt.map(|w| make_id(3, w)),
                    face: FaceSeen::Number(face_num),
                    label: format!("av-{next_avatar}"),
                });
            }
            let mut pick_map: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
            for (who_idx, av_idx) in picks {
                let who = make_id(3, who_idx);
                let target = avatars
                    .get(av_idx)
                    .map(|a| a.avatar)
                    .unwrap_or_else(|| make_id(9, av_idx as u8));
                pick_map.entry(who).or_default().push(target);
            }
            layers_avatars.push(avatars);
            layers_picks.push(pick_map);
        }
        let casts: Vec<LayerCast<'_>> = layers_avatars
            .iter()
            .zip(&layers_picks)
            .map(|(avatars, picks)| LayerCast { avatars, picks })
            .collect();
        let (faces, spares) = resolve_cast(&casts);

        // Reference specification for every person 0..3.
        for who_idx in 0..3u8 {
            let who = make_id(3, who_idx);
            let expected = casts.iter().rev().find_map(|layer| {
                let mine: Vec<&AvatarSeen> = layer
                    .avatars
                    .iter()
                    .filter(|a| a.who == Some(who))
                    .collect();
                if mine.is_empty() {
                    return None;
                }
                let picked = layer.picks.get(&who).and_then(|prefs| {
                    prefs
                        .iter()
                        .find_map(|id| mine.iter().copied().find(|a| a.avatar == *id))
                });
                picked.or_else(|| mine.last().copied())
            });
            let got = faces.iter().find(|f| f.who == who);
            match (got, expected) {
                (Some(got), Some(exp)) => {
                    prop_assert_eq!(
                        (got.avatar, got.theme, got.face),
                        (exp.avatar, exp.theme, exp.face)
                    );
                }
                (None, None) => {}
                other => prop_assert!(false, "mismatch for person {who_idx}: {other:?}"),
            }
        }
        // Reference specification for spares: top-most layer that has at least one spare.
        let expected_spares: Vec<AvatarSeen> = casts
            .iter()
            .rev()
            .find_map(|layer| {
                let s: Vec<AvatarSeen> = layer
                    .avatars
                    .iter()
                    .filter(|a| a.who.is_none())
                    .cloned()
                    .collect();
                (!s.is_empty()).then_some(s)
            })
            .unwrap_or_default();
        prop_assert_eq!(spares, expected_spares);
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
