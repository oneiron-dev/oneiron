//! Pins: a subject (one thing, or a category: a kind, a World, a project), a rule (a tier, at least one, or never
//! one), and the place where the pin is kept ([`PlacedPin`]). A pin reaches only things inside the place where it is
//! kept, with the vault's own place ([`vault_place`]) containing every place. A pin wins over the policy, and the
//! narrower pin over the wider: one thing, then a project, then a World, then a kind (the longer of two kinds' names
//! the narrower), and for the same subject the narrower keeping place. One pin stands on a subject at a place.
//!
//! What must be quick ships as pins, not as code ([`shipped`]): they stand at the vault's place, are shown by
//! `storage.pins` and taken out at the vault's place by `storage.pin.drop`, and no code of the pack or of the shipped
//! policy names those kinds.

use crate::forms::{Pin, PinOn, Rule};
use crate::tiers::{HOT, Tiers};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::tier_of::Thing;

/// A pin bound to the place where it is kept: it reaches only things inside `place`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacedPin {
    pub place: Place,
    pub pin: Pin,
}

/// The vault's own place (`core_vault::log::log_place`): wider than every World.
pub fn vault_place() -> Place {
    Place::whole_world(Id::of(Purpose::new("vault.log_place"), &[]))
}

/// True when `place` sits inside `outer`, with [`vault_place`] containing every place.
pub fn within(place: &Place, outer: &Place) -> bool {
    *outer == vault_place() || place.is_inside(outer)
}

/// The widest place inside both `a` and `b`, with [`vault_place`] containing every place.
pub fn meet(a: &Place, b: &Place) -> Option<Place> {
    let vault = vault_place();
    if *a == vault {
        Some(*b)
    } else if *b == vault {
        Some(*a)
    } else {
        a.stricter(b)
    }
}

/// How narrow a place is: the vault's place is widest (0), a whole World is 1, and each narrowed axis adds 1.
pub fn place_narrowness(place: &Place) -> u8 {
    if *place == vault_place() {
        return 0;
    }
    let one = |axis: Axis| u8::from(matches!(axis, Axis::One(_)));
    1 + one(place.facet) + one(place.relationship) + one(place.project)
}

/// The pins the pack ships, all hot: grants, people, Settings, the dictionary of words (the word index's lists).
/// NAMES[first-keys]: ROW.md names "first keys" among them, and no kind of the tree is one (see NOTES.md): no pin
/// stands for it until it is named.
pub fn shipped() -> Vec<Pin> {
    let hot = |kind: &'static str| Pin {
        on: PinOn::Kind(Name::new(kind)),
        rule: Rule::At(HOT.to_owned()),
    };
    vec![
        hot("grant"),
        hot("people"),
        hot("setting"),
        hot("memory.index.words"),
    ]
}

/// True when `on` is a subject the pack ships a pin on.
pub fn is_shipped(on: &PinOn) -> bool {
    shipped().iter().any(|pin| &pin.on == on)
}

/// True when the pin's keeping place holds `thing`'s place and its subject holds `thing`.
pub fn covers(placed: &PlacedPin, thing: &Thing) -> bool {
    within(&thing.place, &placed.place) && subject_covers(&placed.pin.on, thing)
}

fn subject_covers(on: &PinOn, thing: &Thing) -> bool {
    match on {
        PinOn::Thing(key) => &thing.key == key,
        PinOn::Project(project) => thing.place.project == Axis::One(*project),
        PinOn::World(world) => thing.place.world == *world,
        PinOn::Kind(kind) => thing.kind.is_under(kind),
    }
}

/// True when `placed` can cover at least one thing inside `at`.
pub fn reaches(placed: &PlacedPin, at: &Place) -> bool {
    let Some(eff) = meet(&placed.place, at) else {
        return false;
    };
    let vault = vault_place();
    match &placed.pin.on {
        PinOn::World(world) => eff == vault || eff.world == *world,
        PinOn::Project(project) => {
            eff == vault || eff.project == Axis::Whole || eff.project == Axis::One(*project)
        }
        PinOn::Kind(_) | PinOn::Thing(_) => true,
    }
}

/// How narrow a subject is: the larger, the narrower.
fn narrowness(on: &PinOn) -> (u8, usize) {
    match on {
        PinOn::Thing(_) => (3, 0),
        PinOn::Project(_) => (2, 0),
        PinOn::World(_) => (1, 0),
        PinOn::Kind(kind) => (0, kind.as_str().split('.').count()),
    }
}

/// The pin that holds for `thing`: the narrowest of `pins` whose keeping place and subject hold it. A thing smaller
/// than the smallest bytes is reached by a pin on that one thing alone.
pub fn holding<'a>(pins: &'a [PlacedPin], thing: &Thing, small: bool) -> Option<&'a PlacedPin> {
    let matches = |placed: &&PlacedPin| {
        covers(placed, thing) && (!small || matches!(placed.pin.on, PinOn::Thing(_)))
    };
    pins.iter().filter(matches).max_by_key(|placed| {
        (
            narrowness(&placed.pin.on),
            place_narrowness(&placed.place),
            placed.place,
        )
    })
}

/// The tier `rule` says for a thing the policy (or where it is) puts at `base`. "At least" a tier: the readier of
/// the two. "Never" a tier: the one beside it in `storage.tiers`, readier where there is one. A tier the Setting does
/// not hold stands for warm, and no thing is at it: "never" it says nothing.
pub fn apply(rule: &Rule, base: &str, tiers: &Tiers) -> String {
    let base = tiers.standing(base);
    match rule {
        Rule::At(tier) => tiers.standing(tier),
        Rule::AtLeast(tier) => {
            let tier = tiers.standing(tier);
            if tiers.rank(&tier) < tiers.rank(&base) {
                tier
            } else {
                base
            }
        }
        Rule::Never(tier) if tiers.get(tier).is_none() || *tier != base => base,
        Rule::Never(tier) => {
            let Some(at) = tiers.list.iter().position(|listed| listed.name == *tier) else {
                return base;
            };
            let beside = at.checked_sub(1).unwrap_or(at + 1);
            tiers
                .list
                .get(beside)
                .map_or(base, |tier| tier.name.clone())
        }
    }
}
