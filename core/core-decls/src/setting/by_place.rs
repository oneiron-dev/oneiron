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
        let is_read = |key: &str| key == exact || exact.strip_suffix(WHOLE_WORLD) == Some(key);
        let mut naming = map.iter().filter(|(key, _)| names(key, &exact));
        match (naming.next(), naming.next()) {
            (None, _) => AtPlace::Nothing,
            (Some(_), Some(_)) => AtPlace::Twice,
            (Some((key, entry)), None) if is_read(key) => AtPlace::One(key, entry),
            (Some(_), None) => AtPlace::Misspelled,
        }
    }
}

/// True when `key` names the place whose key is `exact`, however it is spelled.
fn names(key: &str, exact: &str) -> bool {
    let meant = if key.contains(':') {
        exact
    } else if let Some(world) = exact.strip_suffix(WHOLE_WORLD) {
        world
    } else {
        return false;
    };
    let same = |(said, meant): (&str, &str)| {
        said.eq_ignore_ascii_case(meant) || meant == "*" && said.eq_ignore_ascii_case("whole")
    };
    key.split(':').count() == meant.split(':').count()
        && key
            .split(':')
            .map(str::trim)
            .zip(meant.split(':'))
            .all(same)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::{Id, Purpose};

    fn id(name: &str) -> Id {
        Id::of(Purpose::new("setting.by_place_test"), &[name.as_bytes()])
    }

    /// Every map of one key or two, over places that hold, border or have nothing to do with each
    /// other, each spelled every way, and over keys that name no place: each place is told what the
    /// keys that name IT hold, whatever stands beside them.
    #[test]
    fn a_map_by_place_is_judged_for_each_place_alone() {
        let world = Place::whole_world(id("world"));
        let project = |name| Place {
            project: Axis::One(id(name)),
            ..world
        };
        let inside_a = Place {
            facet: Axis::One(id("facet")),
            ..project("a")
        };
        let other = Place::whole_world(id("other world"));
        let places = [world, project("a"), project("b"), inside_a, other];

        // A key, the place it names, and whether that spelling is read.
        let mut keys: Vec<(String, Option<Place>, bool)> = Vec::new();
        for place in places {
            let exact = place_key(&place);
            let bare = place.world.to_hex();
            let whole = place == Place::whole_world(place.world);
            keys.push((exact.clone(), Some(place), true));
            keys.push((exact.replace('*', "Whole"), Some(place), false));
            keys.push((exact.to_uppercase(), Some(place), false));
            keys.push((exact.replace(':', " : "), Some(place), false));
            if whole {
                keys.push((bare.clone(), Some(place), true));
                keys.push((bare.to_uppercase(), Some(place), false));
                keys.push((format!(" {bare}"), Some(place), false));
            }
        }
        let hex = world.world.to_hex();
        for nowhere in ["", ":", "*", "*:*:*:*", "whole"] {
            keys.push((nowhere.to_owned(), None, false));
        }
        for more in [":", ":*", ":*:*", ":*:*:*:*", ":::"] {
            keys.push((format!("{hex}{more}"), None, false));
        }
        keys.push((id("a").to_hex(), None, false));

        for (n, first) in keys.iter().enumerate() {
            for second in &keys[n..] {
                let map: BTreeMap<String, Value> = [first, second]
                    .map(|(key, ..)| (key.clone(), Value::Text(format!("the entry of {key}"))))
                    .into();
                for place in places {
                    let mut naming = vec![first, second];
                    naming.dedup_by_key(|(key, ..)| key.clone());
                    naming.retain(|(_, named, _)| *named == Some(place));
                    let held = match naming[..] {
                        [] => AtPlace::Nothing,
                        [(key, _, true)] => AtPlace::One(key, &map[key]),
                        [_] => AtPlace::Misspelled,
                        _ => AtPlace::Twice,
                    };
                    assert_eq!(AtPlace::of(&map, &place), held, "{map:?} at {place:?}");
                }
            }
        }
    }
}
