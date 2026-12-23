//! The place and the moment every row carries, and what one reader may see: Scope's values.
//!
//! Owner: Scope (`core-scope`). Here are the values and their own arithmetic (inside, relation, the stricter of two
//! places, a window that contains a moment), the vault-level [`Location`], and the read-only value of what one
//! reader may see ([`ScopeValue`], made of [`Sight`]s). Rosters, the audience rule, building a scope value and every
//! judgement over one (`core_scope::ScopeValueRules`) stay in `core-scope`.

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
// TRIAL[seam-T5]: a row of the whole vault still names a world here; briefs 06 and 22 carry `Location` where a thing may sit at the vault's level.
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

    /// True when `self` is inside one of `places`, or when none is named: a list of places narrows a read to what stands
    /// inside them, and an empty list narrows nothing.
    pub fn is_inside_one_of(&self, places: &[Place]) -> bool {
        places.is_empty() || places.iter().any(|place| self.is_inside(place))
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
    /// True when some moment lies in both, or `self` starts inside `other`: a stretch that ends where it starts is one
    /// moment, met at that moment.
    pub fn meets(&self, other: &Window) -> bool {
        let starts_inside = self.from.is_some_and(|from| other.contains(from));
        let from = self.from.max(other.from).unwrap_or_default();
        let until = [self.until, other.until].into_iter().flatten().min();
        starts_inside || until.is_none_or(|until| from < until)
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

// CHOICE[T5]: the level of the whole vault is a location of its own, of no world; it is not a world's id and holds no world's rows.
/// Where a thing sits: at the level of the whole vault, or at a place inside one world. Rows, Settings, jobs and
/// the Gate share this one value for "at the vault". It is a location and no power: a row or a job declared at
/// [`Location::Vault`] gives its holder no sight of any world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Location {
    /// The vault itself. No world is named, and none is implied.
    Vault,
    /// A place inside one world.
    At(Place),
}

impl Location {
    /// The place inside a world, when this is one.
    pub fn place(&self) -> Option<&Place> {
        match self {
            Location::Vault => None,
            Location::At(place) => Some(place),
        }
    }

    /// True when `self` is `outer` or sits inside it. The vault's level and a place in a world are apart both
    /// ways: the vault's level does not contain the worlds.
    pub fn is_inside(&self, outer: &Location) -> bool {
        match (self, outer) {
            (Location::Vault, Location::Vault) => true,
            (Location::At(a), Location::At(b)) => a.is_inside(b),
            (Location::Vault, Location::At(_)) | (Location::At(_), Location::Vault) => false,
        }
    }

    pub fn relation(&self, other: &Location) -> Relation {
        match (self.is_inside(other), other.is_inside(self)) {
            (true, true) => Relation::Same,
            (true, false) => Relation::Inside,
            (false, true) => Relation::Contains,
            (false, false) => Relation::Apart,
        }
    }
}

impl From<Place> for Location {
    fn from(place: Place) -> Location {
        Location::At(place)
    }
}

// CHOICE[T13]: what a reader may see is one read-only value here; a body is handed it in its context, and building and judging one are functions of core-scope.
/// One thing a reader may see: a place, for rows written inside a time window, up to a floor.
///
/// `floor` is the highest sensitivity level of a row that is shown through this sight (0 shows
/// only what anyone there may see). A row's own level is kept by the notion that owns the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sight {
    pub place: Place,
    pub window: Window,
    pub floor: u8,
}

/// "A scope value" (step 2, 4.1): what one reader may see at one moment. The Gate makes it from
/// the reader's Grants, the windows of rooms and private threads, a project's roster, and for a
/// contact the scope the owner gave it. Memory's read and Scope's audience rule are handed it, and a
/// pack's body reads it in its context. It is data: holding one proves nothing, and a body's input
/// never supplies one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeValue {
    /// The person, machine, pack or contact that reads.
    pub reader: Id,
    /// The moment the value was made.
    pub at: Moment,
    pub sights: Vec<Sight>,
}

impl ScopeValue {
    /// A reader that may see nothing.
    pub fn nothing(reader: Id, at: Moment) -> ScopeValue {
        ScopeValue { reader, at, sights: Vec::new() }
    }
}

/// The reader's scope as a pack's body holds it: sealed. The Gate makes the reader once for each call from proved
/// facts, and the notion that judges readers (Memory) seals it into this value (design chapter 2, "one moment's
/// view ... the reader's scope comes with it, sealed"). A body can hold it, copy it and hand it back; it cannot
/// read a sight out of it and cannot make one that reads.
///
/// It is opaque here: the value inside is of a type of the sealing notion that no pack can name, so
/// [`ReaderScope::holding`] in a pack's hand makes only a value that the sealing notion opens as nothing.
// CHOICE[T13]: the sealed scope is a box here, opened only by the notion that sealed it; a pack reaches every public item of this crate, so a constructor that takes a `ScopeValue` could not stand here.
#[derive(Clone)]
pub struct ReaderScope(std::sync::Arc<dyn std::any::Any + Send + Sync>);

impl ReaderScope {
    /// Seals `inside`. For the notion that judges readers, with a type of its own.
    pub fn holding<T: std::any::Any + Send + Sync>(inside: T) -> ReaderScope {
        ReaderScope(std::sync::Arc::new(inside))
    }
    /// What is inside, for a caller that can name its type; `None` for every other.
    pub fn held<T: std::any::Any>(&self) -> Option<&T> {
        self.0.downcast_ref::<T>()
    }
}

/// A sealed scope prints as nothing: a body that formats it learns no sight of its reader.
impl std::fmt::Debug for ReaderScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ReaderScope(sealed)")
    }
}

/// Two sealed scopes are equal when they are one sealing (a value and its copies).
impl PartialEq for ReaderScope {
    fn eq(&self, other: &ReaderScope) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for ReaderScope {}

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
    /// The band of a sealed row: above every band a Grant, a seat, a room or a given scope clears.
    /// "A sealed row is sealed from everyone else, and the Owner opens it" (ruling of 1 Dec 2026):
    /// the notion that owns a row stamps it; only the scope Scope makes for a proved Owner reaches it.
    pub const SEALED: u8 = u8::MAX;
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;

    const P: Purpose = Purpose::new("test.rows.scope");
    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    proptest::proptest! {
        /// Two stretches meet exactly when a moment lies in both, or the first is a moment inside the second: open
        /// ends, stretches of one moment and stretches that end before they start among them.
        #[test]
        fn a_window_meets_another_where_a_moment_lies_in_both_or_its_start_lies_in_the_other(
            ends in proptest::array::uniform4(proptest::option::of(0u64..6)),
        ) {
            let [from, until, other_from, other_until] = ends.map(|end| end.map(Moment));
            let one = Window { from, until };
            let other = Window { from: other_from, until: other_until };
            let shared = (0..7).map(Moment).any(|at| one.contains(at) && other.contains(at));
            let starts_inside = from.is_some_and(|from| other.contains(from));
            proptest::prop_assert_eq!(one.meets(&other), shared || starts_inside);
        }
    }

    #[test]
    fn t13_two_readers_at_one_place_with_different_sight_are_two_values() {
        let room = Place { relationship: Axis::One(id("room")), ..Place::whole_world(id("world")) };
        let since_joining = Sight { place: room, window: Window { from: Some(Moment(50)), until: None }, floor: level::PRIVATE };
        let whole_history = Sight { place: room, window: Window::ALWAYS, floor: level::RESTRICTED };
        let late = ScopeValue { reader: id("late"), at: Moment(100), sights: vec![since_joining] };
        let early = ScopeValue { reader: id("early"), at: Moment(100), sights: vec![whole_history] };
        assert_eq!(late.sights[0].place, early.sights[0].place, "the same place");
        assert_ne!(late.sights, early.sights, "and not the same sight");
        assert!(ScopeValue::nothing(id("late"), Moment(100)).sights.is_empty());
        // The value is plain data: it reads back the same from both encodings.
        let stored = crate::form::encode(&late).unwrap();
        assert_eq!(crate::form::decode::<ScopeValue>(&stored), Ok(late.clone()));
        assert_eq!(postcard::from_bytes::<ScopeValue>(&postcard::to_allocvec(&late).unwrap()), Ok(late));
    }

    #[test]
    fn t13_a_sealed_scope_opens_only_for_the_type_that_sealed_it_and_prints_as_nothing() {
        struct OfTheSealingNotion(ScopeValue);
        let value = ScopeValue { reader: id("reader"), at: Moment(100), sights: Vec::new() };
        let sealed = ReaderScope::holding(OfTheSealingNotion(value.clone()));
        assert_eq!(sealed.held::<OfTheSealingNotion>().map(|s| &s.0), Some(&value), "the sealing notion reads what it sealed");
        assert!(sealed.held::<ScopeValue>().is_none(), "a caller that cannot name the sealing type reads nothing");
        assert!(ReaderScope::holding(value.clone()).held::<OfTheSealingNotion>().is_none(), "a value a pack made opens as nothing");
        assert_eq!(format!("{sealed:?}"), "ReaderScope(sealed)");
        assert_eq!(sealed.clone(), sealed, "a copy is the same sealing");
        assert_ne!(ReaderScope::holding(OfTheSealingNotion(value)), sealed, "a second sealing is another value");
    }

    #[test]
    fn t5_the_vault_level_is_a_location_of_no_world() {
        let world = Location::At(Place::whole_world(id("world")));
        let other = Location::At(Place::whole_world(id("other world")));
        let project = Location::At(Place { project: Axis::One(id("p")), ..Place::whole_world(id("world")) });
        assert_eq!(Location::Vault.relation(&Location::Vault), Relation::Same);
        for inside_a_world in [world, other, project] {
            assert_eq!(Location::Vault.relation(&inside_a_world), Relation::Apart, "the vault's level holds no world");
            assert_eq!(inside_a_world.relation(&Location::Vault), Relation::Apart);
            assert_ne!(inside_a_world, Location::Vault);
        }
        assert_eq!(project.relation(&world), Relation::Inside, "inside a world the places compare as before");
        assert_eq!(Location::Vault.place(), None, "no world's id stands for the vault");
        assert_eq!(Location::from(Place::whole_world(id("world"))), world);
        // Its stored form names no id at all.
        assert_eq!(crate::form::encode(&Location::Vault).unwrap(), [&[crate::form::FORM_V1, 0xa5][..], b"Vault"].concat());
    }
}
