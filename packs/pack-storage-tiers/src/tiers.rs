//! The tiers, as data: the Setting `storage.tiers`, a list, readiest first, of a tier's name and its pairs (a packing
//! and a place, one pair a copy). Whoever may set the Setting changes a list or adds a name; no code knows a name but
//! warm, where the things of a name taken out go back to.
//!
//! The value of the Setting is a list of maps `{"name": text, "pairs": [pair, ...]}`, each pair a map
//! `{"codec": "none" | "zstd", "level": int, "piece_bytes": int, "one_unit": bool, "place": "memory" | "folder"}`.
//! A value that does not read so leaves the shipped tiers in force.

use core_pack_api::decls::setting::Value;
use core_pack_api::tier_of::{Codec, Packing, Pair, Spot};
use std::collections::{BTreeMap, BTreeSet};

pub const HOT: &str = "hot";
pub const WARM: &str = "warm";
pub const COOL: &str = "cool";
pub const COLD: &str = "cold";

const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;

const SHIPPED_WARM: Pair = Pair {
    packing: zstd(3, 64 * KIB, false),
    spot: Spot::Folder,
};

/// Not packed.
pub const PLAIN: Packing = Packing {
    codec: Codec::Plain,
    level: 0,
    piece_bytes: 0,
    one_unit: false,
};

/// Packed with zstd at `level`, in pieces of `piece_bytes`; `one_unit`: with its World or project, as one unit.
pub const fn zstd(level: i32, piece_bytes: u64, one_unit: bool) -> Packing {
    Packing {
        codec: Codec::Zstd,
        level,
        piece_bytes,
        one_unit,
    }
}

/// One tier: its name, and its pairs, one a copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tier {
    pub name: String,
    pub pairs: Vec<Pair>,
}

/// The tiers in force, readiest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tiers {
    pub list: Vec<Tier>,
}

impl Tiers {
    /// The shipped tiers, one pair each, all on this disk: hot (in memory, not packed: kept over warm's copy in the
    /// folder, see [`Tiers::pairs`]), warm (light: 64 KiB pieces at zstd 3), cool (heavy: 1 MiB at zstd 9) and cold
    /// (hardest: 1 MiB at zstd 19, one unit).
    pub fn shipped() -> Tiers {
        let folder = |packing| {
            vec![Pair {
                packing,
                spot: Spot::Folder,
            }]
        };
        let tier = |name: &str, pairs| Tier {
            name: name.to_owned(),
            pairs,
        };
        Tiers {
            list: vec![
                tier(
                    HOT,
                    vec![Pair {
                        packing: PLAIN,
                        spot: Spot::Memory,
                    }],
                ),
                tier(WARM, vec![SHIPPED_WARM]),
                tier(COOL, folder(zstd(9, MIB, false))),
                tier(COLD, folder(zstd(19, MIB, true))),
            ],
        }
    }

    /// The tiers the Settings in force say, or the shipped ones where the value does not read as tiers.
    pub fn in_force(value: Option<&Value>) -> Tiers {
        value
            .and_then(Tiers::of_value)
            .unwrap_or_else(Tiers::shipped)
    }

    /// The tiers a value of `storage.tiers` says: `None` when it does not read so, names a tier twice, or gives one
    /// no pair.
    pub fn of_value(value: &Value) -> Option<Tiers> {
        let mut names = BTreeSet::new();
        let mut list = Vec::new();
        for tier in value.as_list()? {
            let tier = tier.as_map()?;
            let name = tier.get("name")?.as_text()?.to_owned();
            let pairs: Option<Vec<Pair>> =
                tier.get("pairs")?.as_list()?.iter().map(pair_of).collect();
            let pairs = pairs?;
            if pairs.is_empty() || name.is_empty() || !names.insert(name.clone()) {
                return None;
            }
            list.push(Tier { name, pairs });
        }
        Some(Tiers { list })
    }

    /// These tiers as a value of `storage.tiers`.
    pub fn to_value(&self) -> Value {
        let tier = |tier: &Tier| {
            let pairs = tier.pairs.iter().map(value_of).collect();
            Value::Map(BTreeMap::from([
                ("name".to_owned(), Value::Text(tier.name.clone())),
                ("pairs".to_owned(), Value::List(pairs)),
            ]))
        };
        Value::List(self.list.iter().map(tier).collect())
    }

    pub fn get(&self, name: &str) -> Option<&Tier> {
        self.list.iter().find(|tier| tier.name == name)
    }

    /// The names, readiest first.
    pub fn names(&self) -> Vec<String> {
        self.list.iter().map(|tier| tier.name.clone()).collect()
    }

    /// The tier names in readiness order, readiest first, with the stand-in `warm` ([`Self::warm`]) in place when
    /// `storage.tiers` omits `warm`: right after the last tier with a copy in memory (at 0 when no tier holds a copy
    /// in memory). Both Rust ([`Self::rank`]) and the policy (`asked.tiers`) rank every tier by this list.
    pub fn order(&self) -> Vec<String> {
        let mut names = self.names();
        if !names.iter().any(|name| name == WARM) {
            let after_memory = self
                .list
                .iter()
                .rposition(|tier| tier.pairs.iter().any(|pair| pair.spot == Spot::Memory))
                .map_or(0, |at| at + 1);
            names.insert(after_memory, WARM.to_owned());
        }
        names
    }

    /// Where `name` stands, readiest first; a name the Setting does not hold stands where `warm` does (the Setting's
    /// `warm`, or the stand-in's position in [`Self::order`]).
    pub fn rank(&self, name: &str) -> usize {
        let order = self.order();
        let at = |name: &str| order.iter().position(|tier| tier == name);
        at(name).unwrap_or_else(|| at(WARM).expect("warm stands in order"))
    }

    /// The tier a thing named `name` is kept at: that one, or warm where the Setting holds no such name.
    pub fn standing(&self, name: &str) -> String {
        match self.get(name) {
            Some(tier) => tier.name.clone(),
            None => WARM.to_owned(),
        }
    }

    /// Warm's pairs: the Setting's, or the shipped ones when warm itself was taken out of it.
    fn warm(&self) -> &[Pair] {
        match self.get(WARM) {
            Some(tier) => &tier.pairs,
            None => &[SHIPPED_WARM],
        }
    }

    /// The pairs a thing at the tier `name` is kept at, one a copy. A name the Setting does not hold: warm's. A tier
    /// with no folder copy uses warm's first folder copy, or the shipped one if warm is memory-only. A thing made
    /// from rows can be made again: it is kept at the tier's first pair alone.
    pub fn pairs(&self, name: &str, made_from_rows: bool) -> Vec<Pair> {
        let mut pairs = self
            .get(name)
            .map_or_else(|| self.warm().to_vec(), |tier| tier.pairs.clone());
        if made_from_rows {
            pairs.truncate(1);
            return pairs;
        }
        if !pairs.iter().any(|pair| pair.spot == Spot::Folder) {
            let folder = self
                .warm()
                .iter()
                .find(|pair| pair.spot == Spot::Folder)
                .copied()
                .unwrap_or(SHIPPED_WARM);
            pairs.push(folder);
        }
        pairs
    }

    /// The tier a thing kept at `kept` is at: the readiest whose pairs are those. `None`: at none of them (a tier
    /// taken out of the Setting, or one whose list changed).
    pub fn at(&self, kept: &[Pair], made_from_rows: bool) -> Option<String> {
        let tier = self
            .list
            .iter()
            .find(|tier| same(&self.pairs(&tier.name, made_from_rows), kept))?;
        Some(tier.name.clone())
    }
}

/// True when the two lists hold the same pairs, in any order.
pub fn same(a: &[Pair], b: &[Pair]) -> bool {
    a.iter().collect::<BTreeSet<_>>() == b.iter().collect::<BTreeSet<_>>()
}

/// The word of a place in the Setting and in the policy's input.
pub fn spot_word(spot: Spot) -> &'static str {
    match spot {
        Spot::Memory => "memory",
        Spot::Folder => "folder",
    }
}

fn pair_of(value: &Value) -> Option<Pair> {
    let map = value.as_map()?;
    let codec = match map.get("codec")?.as_text()? {
        "none" => Codec::Plain,
        "zstd" => Codec::Zstd,
        _ => return None,
    };
    let spot = match map.get("place")?.as_text()? {
        "memory" => Spot::Memory,
        "folder" => Spot::Folder,
        _ => return None,
    };
    let level = i32::try_from(map.get("level")?.as_int()?).ok()?;
    let piece_bytes = u64::try_from(map.get("piece_bytes")?.as_int()?).ok()?;
    let one_unit = map.get("one_unit")?.as_bool()?;
    let packing = Packing {
        codec,
        level,
        piece_bytes,
        one_unit,
    };
    Some(Pair { packing, spot })
}

fn value_of(pair: &Pair) -> Value {
    let codec = match pair.packing.codec {
        Codec::Plain => "none",
        Codec::Zstd => "zstd",
    };
    Value::Map(BTreeMap::from([
        ("codec".to_owned(), Value::Text(codec.to_owned())),
        (
            "level".to_owned(),
            Value::Int(i64::from(pair.packing.level)),
        ),
        (
            "piece_bytes".to_owned(),
            Value::Int(pair.packing.piece_bytes as i64),
        ),
        ("one_unit".to_owned(), Value::Bool(pair.packing.one_unit)),
        (
            "place".to_owned(),
            Value::Text(spot_word(pair.spot).to_owned()),
        ),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_only_warm_still_backs_irreplaceable_things_with_a_folder_copy() {
        let memory = Pair {
            packing: PLAIN,
            spot: Spot::Memory,
        };
        let setting = Tiers {
            list: vec![Tier {
                name: WARM.into(),
                pairs: vec![memory],
            }],
        }
        .to_value();
        let tiers = Tiers::in_force(Some(&setting));
        for name in [WARM, HOT] {
            let pairs = tiers.pairs(name, false);
            assert!(pairs.contains(&memory));
            assert!(pairs.iter().any(|pair| pair.spot == Spot::Folder));
            assert_eq!(tiers.pairs(name, true), [memory]);
        }
    }

    #[test]
    fn tiers_round_trip_through_the_setting_value_and_bad_values_read_as_none() {
        use std::collections::BTreeMap;

        let pair = |packing, spot| Pair { packing, spot };
        let custom = Tiers {
            list: vec![
                Tier {
                    name: "mine".into(),
                    pairs: vec![
                        pair(PLAIN, Spot::Memory),
                        pair(zstd(-1, 0, true), Spot::Folder),
                    ],
                },
                Tier {
                    name: WARM.into(),
                    pairs: vec![pair(zstd(0, 1, false), Spot::Folder)],
                },
                Tier {
                    name: "deep".into(),
                    pairs: vec![pair(zstd(19, 1024 * 1024, false), Spot::Memory)],
                },
            ],
        };
        for tiers in [Tiers::shipped(), custom, Tiers { list: Vec::new() }] {
            let value = tiers.to_value();
            assert_eq!(Tiers::of_value(&value), Some(tiers.clone()), "{tiers:?}");
            assert_eq!(Tiers::in_force(Some(&value)), tiers);
        }

        let tier_value = |name: &str, pairs: Vec<Value>| {
            Value::Map(BTreeMap::from([
                ("name".to_owned(), Value::Text(name.to_owned())),
                ("pairs".to_owned(), Value::List(pairs)),
            ]))
        };
        let pair_value = |codec: &str, level: i64, piece_bytes: i64, place: &str| {
            Value::Map(BTreeMap::from([
                ("codec".to_owned(), Value::Text(codec.to_owned())),
                ("level".to_owned(), Value::Int(level)),
                ("piece_bytes".to_owned(), Value::Int(piece_bytes)),
                ("one_unit".to_owned(), Value::Bool(false)),
                ("place".to_owned(), Value::Text(place.to_owned())),
            ]))
        };
        let good_pair = || pair_value("zstd", 3, 65_536, "folder");
        let bad: Vec<Value> = vec![
            Value::Text("hot".into()),
            Value::List(vec![Value::Text("hot".into())]),
            Value::List(vec![
                tier_value("mine", vec![good_pair()]),
                tier_value("mine", vec![good_pair()]),
            ]),
            Value::List(vec![tier_value("", vec![good_pair()])]),
            Value::List(vec![tier_value("mine", Vec::new())]),
            Value::List(vec![tier_value(
                "mine",
                vec![pair_value("zip", 3, 1, "folder")],
            )]),
            Value::List(vec![tier_value(
                "mine",
                vec![pair_value("none", 0, 0, "disk")],
            )]),
            Value::List(vec![tier_value(
                "mine",
                vec![pair_value("zstd", 3, -1, "folder")],
            )]),
        ];
        for value in &bad {
            assert_eq!(Tiers::of_value(value), None, "{value:?}");
            assert_eq!(Tiers::in_force(Some(value)), Tiers::shipped(), "{value:?}");
        }
        assert_eq!(Tiers::in_force(None), Tiers::shipped());
    }
}
