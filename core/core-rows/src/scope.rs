//! The place and the moment every row carries: Scope's values that the rows are made of.
//!
//! Owner: Scope (`core-scope`). Here are the values and their own arithmetic (inside, relation, the stricter of two
//! places, a window that contains a moment). Rosters, the scope value of a reader, the audience rule and every
//! judgement stay in `core-scope`.

use core_base::fingerprint::Id;
use serde::{Deserialize, Serialize};

/// A moment on a clock, in milliseconds since the Unix epoch. Which clock (the recording clock or
/// the authority clock, DESIGN.md 3.10 "two clocks") is said by the field that holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default)]
pub struct Moment(pub u64);

/// One axis of a place: the whole of it, or one named part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Axis {
    /// Not narrowed on this axis. Written out, never left away: a write that omits an axis is
    /// refused (ARCH-0003 `#claim-type`), so there is no default here.
    Whole,
    One(Id),
}

impl Axis {
    fn inside(&self, outer: &Axis) -> bool {
        match (self, outer) {
            (_, Axis::Whole) => true,
            (Axis::One(a), Axis::One(b)) => a == b,
            (Axis::Whole, Axis::One(_)) => false,
        }
    }
    fn meet(&self, other: &Axis) -> Option<Axis> {
        match (self, other) {
            (Axis::Whole, x) | (x, Axis::Whole) => Some(*x),
            (Axis::One(a), Axis::One(b)) if a == b => Some(Axis::One(*a)),
            _ => None,
        }
    }
}

/// Where a thing sits: the four keys every remembered row carries (world, facet, relationship,
/// project; ARCH-0003 `#claim-type`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Place {
    pub world: Id,
    pub facet: Axis,
    pub relationship: Axis,
    pub project: Axis,
}

/// How two places compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Same,
    /// The first is inside the second (narrower).
    Inside,
    /// The first contains the second (wider).
    Contains,
    /// Neither holds the other.
    Apart,
}

impl Place {
    /// The whole of one world.
    pub fn whole_world(world: Id) -> Place {
        Place { world, facet: Axis::Whole, relationship: Axis::Whole, project: Axis::Whole }
    }

    /// True when `self` is `outer` or sits inside it.
    pub fn is_inside(&self, outer: &Place) -> bool {
        self.world == outer.world
            && self.facet.inside(&outer.facet)
            && self.relationship.inside(&outer.relationship)
            && self.project.inside(&outer.project)
    }

    pub fn relation(&self, other: &Place) -> Relation {
        match (self.is_inside(other), other.is_inside(self)) {
            (true, true) => Relation::Same,
            (true, false) => Relation::Inside,
            (false, true) => Relation::Contains,
            (false, false) => Relation::Apart,
        }
    }

    /// The stricter of two places: the widest place that is inside both. `None` when they share
    /// nothing (then nothing is admitted).
    pub fn stricter(&self, other: &Place) -> Option<Place> {
        if self.world != other.world {
            return None;
        }
        Some(Place {
            world: self.world,
            facet: self.facet.meet(&other.facet)?,
            relationship: self.relationship.meet(&other.relationship)?,
            project: self.project.meet(&other.project)?,
        })
    }
}

/// A stretch of time. An open end is `None`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Window {
    /// From this moment on (inclusive). `None`: from the start.
    pub from: Option<Moment>,
    /// Until this moment (exclusive). `None`: no end.
    pub until: Option<Moment>,
}

impl Window {
    pub const ALWAYS: Window = Window { from: None, until: None };
    pub fn contains(&self, at: Moment) -> bool {
        self.from.is_none_or(|f| at >= f) && self.until.is_none_or(|u| at < u)
    }
    /// True when every moment of `self` is a moment of `outer`.
    pub fn is_inside(&self, outer: &Window) -> bool {
        let from_ok = match (self.from, outer.from) {
            (_, None) => true,
            (None, Some(_)) => false,
            (Some(a), Some(b)) => a >= b,
        };
        let until_ok = match (self.until, outer.until) {
            (_, None) => true,
            (None, Some(_)) => false,
            (Some(a), Some(b)) => a <= b,
        };
        from_ok && until_ok
    }
}

/// The sensitivity bands a row carries and a [`Sight::floor`] is compared with: a sight shows a
/// row when the row's band is at or below the floor, so the stricter of two floors is the lower.
/// Values from the accepted rule [doc, DEC-0006 `#unstamped-claims`; code
/// `crates/oneiron-store/src/write_envelope/claim_body/source_trust.rs:116, :224-235`].
// TRIAL[scope-8]: the docs' reader-side word is "ceiling" or "clearance"; their "floor" is a row's (the unstamped floor, band 2; the read-lineage floor, a set of sources).
pub mod level {
    /// Only a stored, positive public stamp reads band 0; absence never reads public.
    pub const PUBLIC: u8 = 0;
    /// "private" or "internal".
    pub const PRIVATE: u8 = 1;
    pub const SENSITIVE: u8 = 2;
    pub const RESTRICTED: u8 = 3;
    /// The band of a row with no stamp: "the unstamped floor, band 2" (SAFETY-PACK = A, B4).
    pub const UNSTAMPED: u8 = SENSITIVE;
}
