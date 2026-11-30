//! The stricter of two, once (DESIGN.md 3.11: today's code has 32 precedence enums and 107
//! functions that each compute it, ARCH-0086 section 1.5).
//!
//! Two forms, for the two shapes the core has:
//! - a small ordered value with one strict end (a mode, a level, a role's rank): [`Ranked`],
//!   [`stricter`], [`strictest`], or [`stricter_by`] when the type serves both ends;
//! - a value with a meet, where two may share nothing (a place, a window, a sight): [`Meet`].
//!
//! Setting and Grant implement [`Ranked`] for their own enums and call these; none writes its own.

use crate::{ParentChain, Place, Sight, Window};

/// Which end of an ordered value is the strict one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrictEnd {
    /// The smaller value is the stricter (a level a reader is cleared for: 0 shows only what is public).
    Low,
    /// The larger value is the stricter (a rank where the last is the one with the fewest powers).
    High,
}

/// A small ordered value whose type says, once, which end is strict.
pub trait Ranked: Ord + Copy {
    const STRICT_END: StrictEnd;
}

/// The stricter of two values of a type that serves both ends; the type does not say which.
pub fn stricter_by<T: Ord>(a: T, b: T, end: StrictEnd) -> T {
    match end {
        StrictEnd::Low => std::cmp::min(a, b),
        StrictEnd::High => std::cmp::max(a, b),
    }
}

/// The stricter of two.
pub fn stricter<T: Ranked>(a: T, b: T) -> T {
    stricter_by(a, b, T::STRICT_END)
}

/// The strictest of any number. `None` for none: an empty family adds no term, it is never the
/// strictest value (ONE-1592-ILDF2 pin P1: the meet over nothing is the top, "never first()").
pub fn strictest<T: Ranked>(values: impl IntoIterator<Item = T>) -> Option<T> {
    values.into_iter().reduce(stricter)
}

/// The strictest value set anywhere along a chain of parents: a project's own place and every
/// ancestor, each once, whatever path it is reached by ("the strictest wins", step 2 4.1).
/// `value_at` gives the value written at one place, if any.
pub fn strictest_along<T: Ranked>(chain: &ParentChain, value_at: impl Fn(&Place) -> Option<T>) -> Option<T> {
    strictest(chain.ancestors.iter().filter_map(|(_, p)| value_at(p)))
}

/// A value with a meet: the widest value inside both, or `None` when they share nothing.
pub trait Meet: Sized {
    fn meet(&self, other: &Self) -> Option<Self>;
}

impl Meet for Place {
    fn meet(&self, other: &Place) -> Option<Place> {
        self.stricter(other)
    }
}

impl Meet for Window {
    /// The moments in both. `None` when no moment is in both; no moment is before the first one.
    fn meet(&self, other: &Window) -> Option<Window> {
        let from = match (self.from, other.from) {
            (None, x) | (x, None) => x,
            (Some(a), Some(b)) => Some(a.max(b)),
        };
        let until = match (self.until, other.until) {
            (None, x) | (x, None) => x,
            (Some(a), Some(b)) => Some(a.min(b)),
        };
        match (from, until) {
            (Some(f), Some(u)) if f >= u => None,
            (_, Some(crate::Moment(0))) => None,
            _ => Some(Window { from, until }),
        }
    }
}

impl Meet for Sight {
    /// The place both hold, in the moments both hold, up to the lower floor.
    fn meet(&self, other: &Sight) -> Option<Sight> {
        Some(Sight {
            place: self.place.meet(&other.place)?,
            window: self.window.meet(&other.window)?,
            floor: stricter_by(self.floor, other.floor, StrictEnd::Low),
        })
    }
}

/// The comparison of two sights. `Sight` is a value of `core-rows`; comparing two is Scope's.
pub trait SightRules {
    /// True when everything this sight shows, `outer` shows too.
    fn is_inside(&self, outer: &Sight) -> bool;
}

impl SightRules for Sight {
    fn is_inside(&self, outer: &Sight) -> bool {
        self.place.is_inside(&outer.place) && self.window.is_inside(&outer.window) && self.floor <= outer.floor
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Axis, Moment};
    use core_base::fingerprint::{Id, Purpose};

    const P: Purpose = Purpose::new("test.scope.stricter");
    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    enum Mode {
        Off,
        Ask,
        Auto,
    }
    impl Ranked for Mode {
        const STRICT_END: StrictEnd = StrictEnd::Low;
    }

    #[test]
    fn the_stricter_of_two_small_ordered_values() {
        assert_eq!(stricter(Mode::Auto, Mode::Ask), Mode::Ask);
        assert_eq!(stricter(Mode::Off, Mode::Auto), Mode::Off);
        assert_eq!(strictest([Mode::Auto, Mode::Ask, Mode::Auto]), Some(Mode::Ask));
        assert_eq!(strictest(Vec::<Mode>::new()), None, "an empty family adds no term");
        assert_eq!(stricter_by(3u8, 1u8, StrictEnd::Low), 1);
        assert_eq!(stricter_by(3u8, 1u8, StrictEnd::High), 3);
    }

    #[test]
    fn the_strictest_along_a_graph_of_parents_takes_every_ancestor() {
        // A sub-project with two parents that share a grandparent: a diamond, not a tree.
        let w = id("world");
        let at = |p: &str| Place { project: Axis::One(id(p)), ..Place::whole_world(w) };
        let chain = ParentChain { ancestors: vec![(0, at("sub")), (1, at("left")), (1, at("right")), (2, at("root"))] };
        let set = |p: &Place| {
            if *p == at("right") {
                Some(Mode::Ask)
            } else if *p == at("root") {
                Some(Mode::Auto)
            } else {
                None
            }
        };
        assert_eq!(strictest_along(&chain, set), Some(Mode::Ask), "the stricter parent wins, not the nearer one");
        assert_eq!(strictest_along(&ParentChain::alone(at("sub")), |_| None::<Mode>), None);
    }

    proptest::proptest! {
        /// The laws every use of "the stricter of two" leans on (a14): the meet is inside both, the
        /// same both ways round and in any grouping, and nothing inside both is left out of it.
        #[test]
        fn the_stricter_of_two_sights_is_inside_both_the_same_both_ways_round_and_the_widest_such(
            a in crate::test_values::sight(), b in crate::test_values::sight(), c in crate::test_values::sight(),
        ) {
            use proptest::prelude::*;
            let ab = a.meet(&b);
            prop_assert_eq!(ab, b.meet(&a));
            prop_assert!(ab.is_none_or(|m| m.is_inside(&a) && m.is_inside(&b)));
            let c_shows_something = c.window.meet(&c.window).is_some();
            if c_shows_something && c.is_inside(&a) && c.is_inside(&b) {
                prop_assert!(ab.is_some_and(|m| c.is_inside(&m)), "a sight inside both is outside their meet");
            }
            prop_assert_eq!(ab.and_then(|m| m.meet(&c)), b.meet(&c).and_then(|m| a.meet(&m)));
            prop_assert_eq!(a.meet(&a), a.window.meet(&a.window).map(|_| a));
        }
    }

    #[test]
    fn windows_and_sights_meet() {
        let w = |f: Option<u64>, u: Option<u64>| Window { from: f.map(Moment), until: u.map(Moment) };
        assert_eq!(w(Some(10), None).meet(&w(None, Some(20))), Some(w(Some(10), Some(20))));
        assert_eq!(w(Some(20), None).meet(&w(None, Some(20))), None, "no moment in both");
        assert!(w(Some(10), Some(20)).is_inside(&Window::ALWAYS));
        assert!(!Window::ALWAYS.is_inside(&w(Some(10), None)));
        let world = id("world");
        let room = Place { relationship: Axis::One(id("room")), ..Place::whole_world(world) };
        let a = Sight { place: Place::whole_world(world), window: Window::ALWAYS, floor: 3 };
        let b = Sight { place: room, window: w(Some(5), None), floor: 1 };
        let m = a.meet(&b).unwrap();
        assert_eq!(m, Sight { place: room, window: w(Some(5), None), floor: 1 });
        assert!(m.is_inside(&a) && m.is_inside(&b));
    }
}
