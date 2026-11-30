//! The route out (step 2, seam 4, mend 4): a way a call leaves the vault's machines (to a model on
//! this machine, to our host, to a provider; DEC-0005's word). A route is not a reader: it has no
//! say over what it may see. The only question is whether a row may travel on it.
//!
//! Each world has the owner's choice of which routes its rows may take; that choice is stored
//! elsewhere (today a signed choice folded apart from the Setting catalogue, ARCH-0086 section 2)
//! and the Gate makes a [`Route`] value from it. Scope compares; the Gate checks before every call
//! that leaves through a port or the broker, and again before each fallback. A row that may not
//! travel goes as empty text or the call is not made: the Gate decides which, from [`Route::sort`].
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
        Route { name, carries: vec![Carry { bound, floor }] }
    }

    /// May a row at `place`, of band `level`, travel on this route.
    pub fn check(&self, place: &Place, level: u8) -> Result<(), Refusal> {
        let inside: Vec<&Carry> = self.carries.iter().filter(|c| place.is_inside(&c.bound)).collect();
        if inside.is_empty() {
            return Err(Refusal::new(words::ROUTE_OUTSIDE, format!("the route {} carries nothing from that place", self.name)));
        }
        if !inside.iter().any(|c| level <= c.floor) {
            return Err(Refusal::new(words::ROUTE_LEVEL, format!("the route {} carries nothing of band {level} from that place", self.name)));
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
            if self.may_carry(&r.place, r.level) { out.travels.push(r.row) } else { out.withheld.push(r.row) }
        }
        out
    }

    /// The call may leave only when every row may travel; else the first refusal.
    pub fn check_all(&self, rows: &[Shown]) -> Result<(), Refusal> {
        rows.iter().try_for_each(|r| self.check(&r.place, r.level))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Axis, Moment, level};
    use core_base::fingerprint::Purpose;

    const P: Purpose = Purpose::new("test.scope.route");
    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    #[test]
    fn a_row_travels_only_where_its_world_and_band_allow_and_again_before_a_fallback() {
        let private = Place::whole_world(id("private world"));
        let base = Place::whole_world(id("base world"));
        let in_private = Place { project: Axis::One(id("p")), ..private };
        let local = Route { name: Name::new("route.this-machine"), carries: vec![Carry { bound: private, floor: level::RESTRICTED }, Carry { bound: base, floor: level::RESTRICTED }] };
        let provider = Route::new(Name::new("route.provider"), base, level::SENSITIVE);
        assert!(local.may_carry(&in_private, level::SENSITIVE));
        // The fallback is checked again, and refuses what the first route carried.
        assert_eq!(provider.check(&in_private, level::PUBLIC).unwrap_err().word, words::ROUTE_OUTSIDE);
        assert_eq!(provider.check(&base, level::RESTRICTED).unwrap_err().word, words::ROUTE_LEVEL);
        assert!(provider.may_carry(&base, level::UNSTAMPED));
        let rows = [
            Shown { row: id("a"), place: base, written: Moment(1), level: level::PRIVATE },
            Shown { row: id("b"), place: in_private, written: Moment(1), level: level::PRIVATE },
        ];
        assert_eq!(provider.sort(&rows), Sorted { travels: vec![id("a")], withheld: vec![id("b")] });
        assert!(provider.check_all(&rows).is_err());
        assert!(local.check_all(&rows).is_ok());
        let nowhere = Route { name: Name::new("route.none"), carries: vec![] };
        assert!(!nowhere.may_carry(&base, level::PUBLIC), "a route that carries nothing lets nothing travel");
    }
}
