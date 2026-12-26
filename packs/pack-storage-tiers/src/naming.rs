//! Who names the tier of a thing, once the policy has spoken: a pin over the policy, the policy over where the thing
//! is, and warm for a thing at no tier the Setting holds. Values in, values out.

use crate::forms::{Freed, Move};
use crate::pins::{self, PlacedPin};
use crate::tiers::{Tiers, WARM, same};
use core_pack_api::rows::store::RowKey;
use core_pack_api::tier_of::{Asked, Spot, Thing, Told, ToldThing};
use std::collections::BTreeMap;

/// Each thing of `page` that is to be kept at other pairs than it is, in the page's order. `named`: the tier the
/// policy named for a thing, by its number; `smallest`: below it neither the policy nor a pin on a category reaches
/// a thing, and a pin on that one thing does.
pub fn moves(
    page: &Asked,
    tiers: &Tiers,
    pins: &[PlacedPin],
    named: &BTreeMap<usize, String>,
    smallest: u64,
) -> Vec<Move> {
    let mut moves = Vec::new();
    for (n, thing) in page.things.iter().enumerate() {
        let from = tiers.at(&thing.kept, thing.made_from_rows);
        // A file below the smallest bytes is small; the body of a row is small at them too: a body ABOVE them
        // leaves its page (piece A2).
        let small = thing.bytes < smallest || (!thing.file && thing.bytes == smallest);
        let policy = named.get(&n).filter(|_| !small);
        let base = policy.or(from.as_ref()).map_or(WARM, String::as_str);
        let to = match pins::holding(pins, thing, small) {
            Some(placed) => pins::apply(&placed.pin.rule, base, tiers),
            None => tiers.standing(base),
        };
        let pairs = tiers.pairs(&to, thing.made_from_rows);
        if !same(&pairs, &thing.kept) {
            moves.push(Move {
                key: thing.key.clone(),
                from,
                to,
                pairs,
            });
        }
    }
    moves
}

/// What the core is told of `moves`: the pairs of each thing.
pub fn told(moves: &[Move]) -> Told {
    let thing = |m: &Move| ToldThing {
        key: m.key.clone(),
        pairs: m.pairs.clone(),
    };
    Told {
        things: moves.iter().map(thing).collect(),
    }
}

/// The bytes `moves` would free at each place: those of each thing whose copy would leave it.
/// Returns the first place whose departing bytes do not fit in the preview.
pub fn frees(page: &Asked, moves: &[Move]) -> Result<Vec<Freed>, Spot> {
    let things: BTreeMap<&RowKey, &Thing> = page
        .things
        .iter()
        .map(|thing| (&thing.key, thing))
        .collect();
    let mut freed: BTreeMap<Spot, u64> = BTreeMap::new();
    for m in moves {
        let Some(thing) = things.get(&m.key) else {
            continue;
        };
        for spot in [Spot::Memory, Spot::Folder] {
            let was = thing.kept.iter().any(|pair| pair.spot == spot);
            let stays = m.pairs.iter().any(|pair| pair.spot == spot);
            if was && !stays {
                let bytes = freed.entry(spot).or_default();
                *bytes = bytes.checked_add(thing.bytes).ok_or(spot)?;
            }
        }
    }
    Ok(freed
        .into_iter()
        .map(|(spot, bytes)| Freed { spot, bytes })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tiers::{HOT, WARM};
    use proofs_host::log_place;
    use proofs_host::tier_of::stand_in;

    #[test]
    fn departing_copies_that_overflow_one_spot_refuse_the_sum() {
        let tiers = Tiers::shipped();
        let place = log_place();
        let hot = tiers.pairs(HOT, false);
        let page = Asked {
            things: vec![
                stand_in("notes.record", "a", u64::MAX, 0, hot.clone(), place),
                stand_in("notes.record", "b", 1, 0, hot, place),
            ],
            ..Asked::default()
        };
        let named = BTreeMap::from([(0, WARM.into()), (1, WARM.into())]);
        let leaving = moves(&page, &tiers, &[], &named, 0);
        assert_eq!(frees(&page, &leaving), Err(Spot::Memory));
    }

    #[test]
    fn departing_bytes_fit_up_to_the_limit_at_each_spot_independently() {
        let tiers = Tiers::shipped();
        let place = log_place();
        let hot = tiers.pairs(HOT, false);
        let warm = tiers.pairs(WARM, true);
        let page = Asked {
            things: vec![
                stand_in("notes.record", "a", u64::MAX - 1, 0, hot.clone(), place),
                stand_in("notes.record", "b", 1, 0, hot, place),
                Thing {
                    made_from_rows: true,
                    ..stand_in("notes.record", "c", 5, 0, warm, place)
                },
            ],
            ..Asked::default()
        };
        let named = BTreeMap::from([(0, WARM.into()), (1, WARM.into()), (2, HOT.into())]);
        let leaving = moves(&page, &tiers, &[], &named, 0);
        let freed = frees(&page, &leaving).unwrap();
        assert_eq!(freed.len(), 2);
        assert!(freed.contains(&Freed {
            spot: Spot::Memory,
            bytes: u64::MAX,
        }));
        assert!(freed.contains(&Freed {
            spot: Spot::Folder,
            bytes: 5,
        }));
    }
}
