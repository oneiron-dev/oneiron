//! Pins: a subject (one thing, or a category: a kind, a World, a project) and a rule (a tier, at least one, or never
//! one). A pin wins over the policy, and the narrower pin over the wider: one thing, then a project, then a World,
//! then a kind (the longer of two kinds' names the narrower). One pin stands on a subject.
//!
//! What must be quick ships as pins, not as code ([`shipped`]): they are pins as any other, shown by `storage.pins`
//! and taken out by `storage.pin.drop`, and no code of the pack or of the shipped policy names those kinds.

use crate::forms::{Pin, PinOn, Rule};
use crate::tiers::{HOT, Tiers};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Axis;
use core_pack_api::tier_of::Thing;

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

/// True when the pin's subject holds `thing`.
pub fn covers(on: &PinOn, thing: &Thing) -> bool {
    match on {
        PinOn::Thing(key) => &thing.key == key,
        PinOn::Project(project) => thing.place.project == Axis::One(*project),
        PinOn::World(world) => thing.place.world == *world,
        PinOn::Kind(kind) => thing.kind.is_under(kind),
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

/// The pin that holds for `thing`: the narrowest of `pins` whose subject holds it. A thing smaller than the smallest
/// bytes is reached by a pin on that one thing alone.
pub fn holding<'a>(pins: &'a [Pin], thing: &Thing, small: bool) -> Option<&'a Pin> {
    let reaches =
        |pin: &&Pin| covers(&pin.on, thing) && (!small || matches!(pin.on, PinOn::Thing(_)));
    pins.iter()
        .filter(reaches)
        .max_by_key(|pin| narrowness(&pin.on))
}

/// The tier `rule` says for a thing the policy (or where it is) puts at `base`. "At least" a tier: the readier of
/// the two. "Never" a tier: the one beside it, readier where there is one. A tier the Setting does not hold stands
/// for warm, and no thing is at it: "never" it says nothing.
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
            let at = tiers.rank(tier);
            let beside = at.checked_sub(1).unwrap_or(at + 1);
            tiers
                .list
                .get(beside)
                .map_or(base, |tier| tier.name.clone())
        }
    }
}
