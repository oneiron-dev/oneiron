//! A Setting's `Map` whose keys are places: `talk.carry`, `talk.wake.clock` and `talk.wake.placement`
//! hold one entry for one exact place. How a key names a place, and what such a map holds for ONE
//! place: a pack's body, the Gate and a host read the same value, and each takes its answer here.

use super::Value;
use core_rows::scope::{Axis, Place};
use std::collections::BTreeMap;

/// What follows the world's id in the key of a whole world.
const WHOLE_WORLD: &str = ":*:*:*";

/// The key of one exact place, `<world>:<facet>:<relationship>:<project>`: an id in hex, and `*` for
/// an axis that is whole.
pub fn place_key(place: &Place) -> String {
    let axis = |axis: Axis| match axis {
        Axis::Whole => "*".to_owned(),
        Axis::One(id) => id.to_hex(),
    };
    format!(
        "{}:{}:{}:{}",
        place.world.to_hex(),
        axis(place.facet),
        axis(place.relationship),
        axis(place.project),
    )
}

/// What a map by place holds for one exact place. An entry is its own place's alone: a whole world's
/// is not a project's inside it, and a project's is neither its world's nor another project's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtPlace<'a> {
    /// No key names the place.
    Nothing,
    /// One key names it, in a form that is read: the key as it stands, and its entry.
    One(&'a str, &'a Value),
    /// Two keys or more name it: it has no entry, whatever they hold.
    Twice,
    /// One key names it, in a spelling that is not read: it has no entry.
    Misspelled,
}

impl<'a> AtPlace<'a> {
    /// What `map` holds for `place`. Two forms of a key are read: [`place_key`]'s, and the bare id of
    /// a world for the whole of it. Any other spelling (`Whole` for `*`, capitals, blanks) is no form
    /// of a key and still names its place, so beside a key that is read it names the place twice.
    pub fn of(map: &'a BTreeMap<String, Value>, place: &Place) -> AtPlace<'a> {
        if map.is_empty() {
            return AtPlace::Nothing;
        }
        let exact = place_key(place);
        let bare_world = exact.strip_suffix(WHOLE_WORLD);
        let mut naming = map.iter().filter_map(|(key, value)| {
            let spelling = if key.contains(':') { exact.as_str() } else { bare_world? };
            if key == spelling {
                Some(Self::One(key, value))
            } else {
                names(key, spelling).then_some(Self::Misspelled)
            }
        });
        match (naming.next(), naming.next()) {
            (None, _) => Self::Nothing,
            (Some(one), None) => one,
            (Some(_), Some(_)) => Self::Twice,
        }
    }
}

// A noncanonical alias still conflicts with a valid key for the same place.
fn names(key: &str, spelling: &str) -> bool {
    let mut parts = key.split(':').map(str::trim);
    spelling.split(':').all(|axis| {
        parts.next().is_some_and(|said| {
            said.eq_ignore_ascii_case(axis) || axis == "*" && said.eq_ignore_ascii_case("whole")
        })
    }) && parts.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::{Id, Purpose};

    #[test]
    fn a_map_by_place_is_judged_for_each_place_alone() {
        let id = |name: &str| Id::of(Purpose::new("setting.by_place_test"), &[name.as_bytes()]);
        let world = Place::whole_world(id("world"));
        let project = |name| Place { project: Axis::One(id(name)), ..world };
        let inside = Place { facet: Axis::One(id("facet")), ..project("a") };
        let places = [world, project("a"), project("b"), inside, Place::whole_world(id("other"))];
        let hex = world.world.to_hex();
        assert_eq!(place_key(&inside), format!("{hex}:{}:*:{}", id("facet").to_hex(), id("a").to_hex()));

        let mut keys = Vec::new();
        for place in places {
            let exact = place_key(&place);
            for alias in [exact.replace('*', "Whole"), exact.to_uppercase(), exact.replace(':', " : ")] {
                keys.push((alias, Some(place), false));
            }
            keys.push((exact, Some(place), true));
            if place == Place::whole_world(place.world) {
                let bare = place.world.to_hex();
                keys.push((bare.to_uppercase(), Some(place), false));
                keys.push((format!(" {bare}"), Some(place), false));
                keys.push((bare, Some(place), true));
            }
        }
        for nowhere in ["", ":", "*", "*:*:*:*", "whole"] {
            keys.push((nowhere.to_owned(), None, false));
        }
        for suffix in [":", ":*", ":*:*", ":*:*:*:*", ":::"] {
            keys.push((format!("{hex}{suffix}"), None, false));
        }
        keys.push((id("a").to_hex(), None, false));

        for (i, first) in keys.iter().enumerate() {
            for second in &keys[i..] {
                let mut pair = vec![first, second];
                pair.dedup();
                let map = pair.iter().map(|(k, ..)| (k.clone(), Value::Text(k.clone()))).collect::<BTreeMap<_, _>>();
                for place in places {
                    let mut matches = pair.iter().copied().filter(|(_, at, _)| *at == Some(place));
                    let expected = match (matches.next(), matches.next()) {
                        (None, _) => AtPlace::Nothing,
                        (Some(_), Some(_)) => AtPlace::Twice,
                        (Some((key, _, true)), _) => AtPlace::One(key, &map[key]),
                        _ => AtPlace::Misspelled,
                    };
                    assert_eq!(AtPlace::of(&map, &place), expected, "{map:?} at {place:?}");
                }
            }
        }
    }
}
