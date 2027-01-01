//! The owner selects a route through the risky Setting `scope.model_routes`.
//! Each source must fit at least one of the route's place and band bounds.
// CHOICE[C27]: Scope compares a row's place and band with the route; the Gate checks before every outgoing call and before each fallback.

use crate::audience::Shown;
use crate::{Place, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use serde::{Deserialize, Serialize};

/// What a route may carry from one place: rows inside `bound`, up to the band `floor`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Carry {
    pub bound: Place,
    /// The highest band a row may have to travel (the same sense as [`crate::Sight::floor`]).
    pub floor: u8,
}

/// A declared route. A route that carries nothing lets no row travel: a private world starts
/// local-only, and "No call falls back to a cloud model silently" [doc, DEC-0005 `#world-privacy-models`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    pub name: Name,
    /// One entry per world (a place holds one world), or several within one.
    pub carries: Vec<Carry>,
}

/// The rows that may travel on a route, and those that may not.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Sorted {
    pub travels: Vec<Id>,
    pub withheld: Vec<Id>,
}

impl Route {
    /// A route that carries rows from one place, up to one band.
    pub fn new(name: Name, bound: Place, floor: u8) -> Route {
        Route {
            name,
            carries: vec![Carry { bound, floor }],
        }
    }

    /// May a row at `place`, of band `level`, travel on this route.
    pub fn check(&self, place: &Place, level: u8) -> Result<(), Refusal> {
        let inside: Vec<&Carry> = self
            .carries
            .iter()
            .filter(|c| place.is_inside(&c.bound))
            .collect();
        if inside.is_empty() {
            return Err(Refusal::new(
                words::ROUTE_OUTSIDE,
                format!("the route {} carries nothing from that place", self.name),
            ));
        }
        if !inside.iter().any(|c| level <= c.floor) {
            return Err(Refusal::new(
                words::ROUTE_LEVEL,
                format!(
                    "the route {} carries nothing of band {level} from that place",
                    self.name
                ),
            ));
        }
        Ok(())
    }

    pub fn may_carry(&self, place: &Place, level: u8) -> bool {
        self.check(place, level).is_ok()
    }

    /// Sorts the rows of one call (and the sources of their words) into those that travel and those
    /// that may not.
    pub fn sort(&self, rows: &[Shown]) -> Sorted {
        let mut out = Sorted::default();
        for r in rows {
            if self.may_carry(&r.place, r.level) {
                out.travels.push(r.row)
            } else {
                out.withheld.push(r.row)
            }
        }
        out
    }

    /// Judges each proved nonempty root-with-dependencies source group in order, keeping
    /// duplicates: `Ok(())` when every row in the group travels, else
    /// `Err(words::ROUTE_OUTSIDE)` before `Err(words::ROUTE_LEVEL)` regardless of source order.
    pub fn sort_groups(&self, groups: &[&[Shown]]) -> Vec<Result<(), Name>> {
        groups
            .iter()
            .map(|group| {
                let mut verdict = Ok(());
                for row in *group {
                    if let Err(reason) = self.check(&row.place, row.level) {
                        if reason.word == words::ROUTE_OUTSIDE {
                            return Err(words::ROUTE_OUTSIDE);
                        }
                        verdict = Err(words::ROUTE_LEVEL);
                    }
                }
                verdict
            })
            .collect()
    }

    /// The call may leave only when every row may travel; else the first refusal.
    pub fn check_all(&self, rows: &[Shown]) -> Result<(), Refusal> {
        rows.iter().try_for_each(|r| self.check(&r.place, r.level))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_values::{assert_partition, band, place, shown};

    use proptest::collection::vec;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn sort_groups_matches_check_precedence_and_preserves_order_and_duplicates(
            carries in vec((place(), band()), 0..4),
            groups in vec(vec(shown(), 1..5), 0..6),
        ) {
            let route = Route {
                name: Name::new("route.prop"),
                carries: carries.into_iter().map(|(bound, floor)| Carry { bound, floor }).collect(),
            };
            let mut slices: Vec<_> = groups.iter().map(Vec::as_slice).collect();
            if let Some(first) = slices.first().copied() {
                slices.push(first);
            }
            let verdicts = route.sort_groups(&slices);
            prop_assert_eq!(verdicts.len(), slices.len());
            for (group, verdict) in slices.into_iter().zip(verdicts) {
                let failures = assert_partition(&route, group)?;
                let expected = if failures.contains(&words::ROUTE_OUTSIDE) {
                    Err(words::ROUTE_OUTSIDE)
                } else {
                    failures.into_iter().next().map_or(Ok(()), Err)
                };
                prop_assert_eq!(&verdict, &expected);
                let reversed: Vec<_> = group.iter().rev().copied().collect();
                prop_assert_eq!(route.sort_groups(&[&reversed]), vec![expected]);
            }
        }
    }
}
