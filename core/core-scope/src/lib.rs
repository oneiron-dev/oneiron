//! Notion 3: **Scope** (DESIGN.md 3.11; step 2, 5.1 row 3 and seams 4, 7, 3.12; step 3, 1.1).
//!
//! The one decision it hides: which axes "where" has, and how two places compare: inside,
//! outside, and the stricter of two.
//!
//! Scope sits below the Store, because every row carries its place. So this crate cannot name the
//! Store: it gives types, pure rules and the bodies of its own rows as bytes. The Gate reads and
//! writes those rows for it (`NOTES.md` of this crate says what that costs).
//!
//! FIXED SURFACE (other crates are built against it; extend, do not break): [`Moment`], [`Axis`],
//! [`Place`], [`Relation`], [`Window`], [`Sight`], [`ScopeValue`], [`Member`], [`Roster`],
//! [`ParentChain`].
//!
//! Built beside it:
//! - the rosters Scope keeps (step 3, 1.1): a room's ([`room`], with its roles as data in
//!   [`roles`]) and a private thread's ([`thread`]), each the fold of a change log ([`log`]) whose
//!   merge keeps SP-4; pure moves that give the new roster and the line it adds;
//! - the scope given to a contact, a reader outside the vault ([`contact`], seam 4);
//! - the audience rule ([`audience`]) and the route out ([`route`]), seam 4;
//! - the stricter of two, once, for Setting and Grant ([`stricter`]);
//! - the sensitivity bands a [`Sight::floor`] is compared with ([`level`]).
//!
//! Scope reads no clock and starts nothing; moments are handed in.
// OPEN[C-07]: when a new subject is a world or a new vault is hidden here: it changes what `Place::world` names and nothing outside this crate.

pub mod audience;
pub mod contact;
pub mod log;
pub mod roles;
pub mod room;
pub mod route;
pub mod stricter;
pub mod thread;

use core_base::fingerprint::Id;
use core_base::register::Name;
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
}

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
/// contact the scope the owner gave it. Memory's read and Scope's audience rule are handed it.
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

    /// True when a row at `place`, written at `written`, of sensitivity `level`, may be shown to
    /// this reader: some sight holds the place, the moment and the level.
    pub fn admits(&self, place: &Place, written: Moment, level: u8) -> bool {
        self.sights
            .iter()
            .any(|s| place.is_inside(&s.place) && s.window.contains(written) && level <= s.floor)
    }
}

/// One member of a place's roster.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub who: Id,
    /// What this member may be shown there: "from now" or the full history is this window.
    pub window: Window,
    /// The role inside the place, when it has roles.
    pub role: Option<Name>,
}

/// The roster of a place (a room, a private thread, a project, the vault), as a value. For a
/// room and a private thread the rows are Scope's own; for a project the Gate makes it from the
/// project's signed roster; for the vault from Grant's view (step 2, 4.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Roster {
    /// The id of the destination (the room, the thread, the project, the vault).
    pub of: Id,
    pub members: Vec<Member>,
}

impl Roster {
    pub fn member(&self, who: &Id) -> Option<&Member> {
        self.members.iter().find(|m| &m.who == who)
    }
}

/// The parents of a place, nearest first, as a value (step 2, 4.1: "the chain of a project's
/// parents"). Projects form a graph and a sub-project may have two parents, so this holds every
/// ancestor once, each with its distance; "the strictest wins" is taken over all of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ParentChain {
    /// `(distance from the place itself, ancestor)`; distance 0 is the place itself.
    pub ancestors: Vec<(u32, Place)>,
}

impl ParentChain {
    /// A place with no parents: the chain holds only the place itself.
    pub fn alone(place: Place) -> ParentChain {
        ParentChain { ancestors: vec![(0, place)] }
    }
    /// The places from the nearest to the farthest (stable for equal distance).
    pub fn nearest_first(&self) -> Vec<Place> {
        let mut v = self.ancestors.clone();
        v.sort_by_key(|(d, _)| *d);
        v.into_iter().map(|(_, p)| p).collect()
    }
}

// ---------------------------------------------------------------------------------------------
// Beside the fixed surface
// ---------------------------------------------------------------------------------------------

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

/// Whether a person who makes a move is a human or an agent: People's answer, handed in by the
/// Gate as a value of Scope's own type (rule 2; People sits above Scope).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorKind {
    Human,
    Agent,
}

/// The person who makes a move on a roster, as the Gate proved it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Actor {
    pub who: Id,
    pub kind: ActorKind,
}

/// Step 3's invariants of Scope (part 1.1).
pub const INVARIANTS: &[core_base::register::Invariant] = &[
    core_base::register::Invariant {
        id: "SP-1",
        says: "What a turn in a room may show is worked out from the room's roster and from who is present, at each read; nothing of it is stored.",
    },
    core_base::register::Invariant { id: "SP-2", says: "Being added to a room widens nothing an agent may read elsewhere." },
    core_base::register::Invariant { id: "SP-3", says: "Someone who was removed is shown nothing written after the removal." },
    core_base::register::Invariant { id: "SP-4", says: "A remove that meets an add made without knowing of it wins." },
];

/// The words a refusal of Scope ends in.
pub mod words {
    use core_base::register::Name;
    /// The one who moves is not in the room (or thread) and so holds no role there.
    pub const NOT_A_MEMBER: Name = Name::new("scope.not_a_member");
    /// The mover's role in the room does not hold the power the move needs.
    pub const ROLE_LACKS_POWER: Name = Name::new("scope.role_lacks_power");
    pub const UNKNOWN_ROLE: Name = Name::new("scope.unknown_role");
    pub const ROLE_DECLARED_TWICE: Name = Name::new("scope.role_declared_twice");
    /// An agent "never joins on its own" (ARCH-0006a `#rooms-threads`, item 6).
    pub const AGENT_NEVER_JOINS_ALONE: Name = Name::new("scope.agent_never_joins_alone");
    pub const NOT_THE_STARTER: Name = Name::new("scope.not_the_starter");
    /// A line of a change log knew a line the log lacks.
    pub const LOG_INCOMPLETE: Name = Name::new("scope.log_incomplete");
    /// A line of a change log is not what its id says.
    pub const LOG_LINE_ALTERED: Name = Name::new("scope.log_line_altered");
    /// Two values merged are of two rosters.
    pub const OTHER_ROSTER: Name = Name::new("scope.other_roster");
    pub const ROW_UNREADABLE: Name = Name::new("scope.row_unreadable");
    /// Some reader of the destination may not see some row shown.
    pub const AUDIENCE_WIDER: Name = Name::new("scope.audience_wider");
    pub const AUDIENCE_NO_VALUE: Name = Name::new("scope.audience.no_value");
    pub const AUDIENCE_PLACE: Name = Name::new("scope.audience.place");
    pub const AUDIENCE_WINDOW: Name = Name::new("scope.audience.window");
    pub const AUDIENCE_LEVEL: Name = Name::new("scope.audience.level");
    pub const ROUTE_OUTSIDE: Name = Name::new("scope.route.outside");
    pub const ROUTE_LEVEL: Name = Name::new("scope.route.level");
    pub const NOT_THE_OWNER: Name = Name::new("scope.not_the_owner");
    pub const NOT_NARROWER: Name = Name::new("scope.not_narrower");
}

/// Every word of [`words`].
pub fn words() -> Vec<Name> {
    use words::*;
    vec![
        NOT_A_MEMBER,
        ROLE_LACKS_POWER,
        UNKNOWN_ROLE,
        ROLE_DECLARED_TWICE,
        AGENT_NEVER_JOINS_ALONE,
        NOT_THE_STARTER,
        LOG_INCOMPLETE,
        LOG_LINE_ALTERED,
        OTHER_ROSTER,
        ROW_UNREADABLE,
        AUDIENCE_WIDER,
        AUDIENCE_NO_VALUE,
        AUDIENCE_PLACE,
        AUDIENCE_WINDOW,
        AUDIENCE_LEVEL,
        ROUTE_OUTSIDE,
        ROUTE_LEVEL,
        NOT_THE_OWNER,
        NOT_NARROWER,
    ]
}

/// One row per room: its place, its roles and its change log ([`room::RoomRoster`]).
pub const TABLE_ROOM: Name = Name::new("scope.room");
/// One row per private thread: its place, its starter and its change log ([`thread::PrivateThread`]).
pub const TABLE_THREAD: Name = Name::new("scope.thread");
/// One row per contact given a scope ([`contact::ContactScope`]), keyed by the contact's id.
pub const TABLE_CONTACT: Name = Name::new("scope.contact");

/// One kind of row Scope keeps, as the Gate declares it to the Store. Scope cannot name the Store's
/// `KindDecl`; each of these is `KindDecl::new(kind, table, Shape::Table)` with the travel said here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeKind {
    pub kind: Name,
    pub table: Name,
    /// `None`: the rows travel to every machine of the vault. All of Scope's do: two machines change
    /// one roster at once and their logs merge (step 3, 1.1, "Where order matters").
    pub stays_on_one_machine: Option<&'static str>,
}

/// The kinds of row Scope keeps.
pub fn kinds() -> Vec<ScopeKind> {
    let kind = |kind, table| ScopeKind { kind, table, stays_on_one_machine: None };
    vec![
        kind(Name::new("scope.room_roster"), TABLE_ROOM),
        kind(Name::new("scope.thread_audience"), TABLE_THREAD),
        kind(Name::new("scope.contact_scope"), TABLE_CONTACT),
    ]
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("Scope's row bodies hold ids, names, numbers and lists, which always encode")
}

fn decode<T: for<'de> Deserialize<'de>>(bytes: &[u8], what: &str) -> Result<T, core_base::register::Refusal> {
    postcard::from_bytes(bytes).map_err(|e| core_base::register::Refusal::new(words::ROW_UNREADABLE, format!("{what} could not be read: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;

    const P: Purpose = Purpose::new("test.scope");
    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    #[test]
    fn inside_outside_and_the_stricter_of_two() {
        let w = id("world");
        let whole = Place::whole_world(w);
        let proj = Place { project: Axis::One(id("p1")), ..whole };
        let facet = Place { facet: Axis::One(id("f1")), ..whole };
        let other_proj = Place { project: Axis::One(id("p2")), ..whole };
        assert_eq!(proj.relation(&whole), Relation::Inside);
        assert_eq!(whole.relation(&proj), Relation::Contains);
        assert_eq!(proj.relation(&proj), Relation::Same);
        assert_eq!(proj.relation(&facet), Relation::Apart);
        let both = proj.stricter(&facet).unwrap();
        assert!(both.is_inside(&proj) && both.is_inside(&facet));
        assert_eq!(proj.stricter(&other_proj), None);
        assert_eq!(whole.stricter(&Place::whole_world(id("other world"))), None);
    }

    #[test]
    fn a_scope_value_admits_by_place_window_and_floor() {
        let w = id("world");
        let whole = Place::whole_world(w);
        let room = Place { project: Axis::One(id("p1")), ..whole };
        let v = ScopeValue {
            reader: id("reader"),
            at: Moment(100),
            sights: vec![Sight { place: room, window: Window { from: Some(Moment(50)), until: None }, floor: 1 }],
        };
        assert!(v.admits(&room, Moment(60), 1));
        assert!(!v.admits(&room, Moment(40), 0), "written before the reader was added");
        assert!(!v.admits(&room, Moment(60), 2), "above the floor");
        assert!(!v.admits(&whole, Moment(60), 0), "the vault is wider than the room");
        assert!(!ScopeValue::nothing(id("x"), Moment(0)).admits(&room, Moment(60), 0));
    }

    use crate::log::History;
    use crate::roles::RoomRoles;
    use crate::room::{RoomRoster, RoomState};
    use crate::thread::{PrivateThread, ThreadState};

    fn human(s: &str) -> Actor {
        Actor { who: id(s), kind: ActorKind::Human }
    }
    fn room_place() -> Place {
        Place { relationship: Axis::One(id("room")), ..Place::whole_world(id("world")) }
    }
    fn a_room() -> RoomRoster {
        let r = RoomRoster::make(id("room"), room_place(), RoomRoles::shipped(), &human("ann"), Moment(1)).unwrap().roster;
        r.add(&human("ann"), id("bob"), History::Full, None, Moment(2)).unwrap().roster
    }

    #[test]
    fn the_invariants_words_and_kinds_are_declared_once() {
        assert!(room::ROOM_LIFE.faults(INVARIANTS).is_empty());
        assert!(thread::THREAD_LIFE.faults(INVARIANTS).is_empty());
        let mut b = core_base::register::RegisterBuilder::new("word");
        for w in words() {
            b.declare(&Name::new("scope"), w, ()).unwrap();
        }
        let mut k = core_base::register::RegisterBuilder::new("kind");
        for d in kinds() {
            assert!(d.kind.is_under(&Name::new("scope")) && d.table.is_under(&Name::new("scope")));
            k.declare(&Name::new("scope"), d.kind, ()).unwrap();
        }
    }

    #[test]
    fn sp_2_being_added_to_a_room_widens_nothing_an_agent_may_read_elsewhere() {
        let w = id("world");
        let project = Place { project: Axis::One(id("p")), ..Place::whole_world(w) };
        let from_grants = vec![Sight { place: project, window: Window::ALWAYS, floor: level::PRIVATE }];
        let room = a_room();
        let before = ScopeValue { reader: id("agent"), at: Moment(9), sights: from_grants.clone() };
        let room = room.add(&human("ann"), id("agent"), History::Full, None, Moment(5)).unwrap().roster;
        let mut sights = from_grants;
        sights.extend(room.sights_of(&id("agent")));
        let after = ScopeValue { reader: id("agent"), at: Moment(9), sights };
        let elsewhere = [
            Place::whole_world(w),
            project,
            Place { facet: Axis::One(id("f")), ..Place::whole_world(w) },
            Place { relationship: Axis::One(id("other room")), ..Place::whole_world(w) },
            Place::whole_world(id("other world")),
        ];
        for p in elsewhere {
            for level in 0..=level::RESTRICTED {
                assert_eq!(before.admits(&p, Moment(6), level), after.admits(&p, Moment(6), level), "{p:?} at {level}");
            }
        }
        assert!(after.admits(&room_place(), Moment(6), level::SENSITIVE), "the room's own rows are shown");
    }

    #[test]
    fn sp_3_someone_removed_is_shown_nothing_written_after_the_removal() {
        let room = a_room().remove(&human("ann"), id("bob"), Moment(50)).unwrap().roster;
        let bob = ScopeValue { reader: id("bob"), at: Moment(70), sights: room.sights_of(&id("bob")) };
        assert!(bob.admits(&room_place(), Moment(40), level::UNSTAMPED), "what was written while in stays readable");
        assert!(!bob.admits(&room_place(), Moment(50), level::PUBLIC));
        assert!(!bob.admits(&room_place(), Moment(60), level::PUBLIC));
        assert!(room.roster().member(&id("bob")).is_none());
        // The same for a private thread.
        let place = Place { relationship: Axis::One(id("thread")), ..Place::whole_world(id("world")) };
        let t = PrivateThread::start(id("thread"), id("room"), place, &human("ann"), Moment(1)).unwrap().roster;
        let t = t.add(&human("ann"), id("bob"), History::Full, Moment(2)).unwrap().roster;
        let t = t.remove(&human("ann"), id("bob"), Moment(30)).unwrap().roster;
        let bob = ScopeValue { reader: id("bob"), at: Moment(40), sights: t.sights_of(&id("bob")) };
        assert!(bob.admits(&place, Moment(20), level::SENSITIVE) && !bob.admits(&place, Moment(35), level::PUBLIC));
    }

    #[test]
    fn sp_4_a_remove_that_meets_an_add_made_without_knowing_of_it_wins_both_ways_round() {
        // Two machines hold the same room: ann (owner) and bob (admin, in).
        let base = a_room().set_role(&human("ann"), id("bob"), roles::ADMIN, Moment(3)).unwrap().roster;
        // Machine X: ann removes bob. Machine Y, not knowing of it: bob adds cat, then cat adds dan.
        let x = base.remove(&human("ann"), id("bob"), Moment(10)).unwrap().roster;
        let y = base.add(&human("bob"), id("cat"), History::Full, None, Moment(11)).unwrap().roster;
        let y = y.add(&human("cat"), id("dan"), History::Full, None, Moment(12)).unwrap().roster;
        // Machine X again, not knowing of Y: ann adds cat and later removes her.
        let x = x.add(&human("ann"), id("cat"), History::FromNow, None, Moment(13)).unwrap().roster;
        let x = x.remove(&human("ann"), id("cat"), Moment(14)).unwrap().roster;
        let xy = x.merge(&y).unwrap();
        let yx = y.merge(&x).unwrap();
        assert_eq!(xy, yx, "the merge is the same both ways round");
        assert_eq!(xy.state_of(&id("bob")), RoomState::Out);
        // Y's add of cat met X's remove of cat, made without knowing of it: the remove wins, and the
        // add gives no window; X's own add of cat was ended by that remove.
        assert_eq!(xy.state_of(&id("cat")), RoomState::Out);
        let cat = xy.sights_of(&id("cat"));
        assert_eq!(cat.len(), 1);
        assert_eq!(cat[0].window, Window { from: Some(Moment(13)), until: Some(Moment(14)) });
        // Dan's add met no remove of dan: it stands, though cat, who added dan, lost her add
        // (TRIAL[scope-9] in `log.rs`).
        assert_eq!(xy.state_of(&id("dan")), RoomState::In);
        // An add made after the remove, knowing of it, counts.
        let again = xy.add(&human("ann"), id("bob"), History::FromNow, None, Moment(20)).unwrap().roster;
        assert_eq!(again.state_of(&id("bob")), RoomState::In);
        assert_eq!(again.merge(&x).unwrap(), again, "an older copy merged in changes nothing");
        // Roles set at once on two machines: the stricter stands.
        let r1 = again.set_role(&human("ann"), id("dan"), roles::ADMIN, Moment(21)).unwrap().roster;
        let r2 = again.set_role(&human("ann"), id("dan"), roles::OWNER, Moment(21)).unwrap().roster;
        assert_eq!(r1.merge(&r2).unwrap().role_of(&id("dan")), Some(roles::ADMIN));
        assert_eq!(r2.merge(&r1).unwrap().role_of(&id("dan")), Some(roles::ADMIN));
    }

    #[test]
    fn a_sub_project_is_not_inside_its_parent_by_place() {
        // The project axis is one id or the whole: a place cannot say that one project sits under
        // another, so narrowing along parents needs the ParentChain, never `is_inside`.
        let w = Place::whole_world(id("world"));
        let parent = Place { project: Axis::One(id("parent")), ..w };
        let sub = Place { project: Axis::One(id("sub")), ..w };
        assert_eq!(sub.relation(&parent), Relation::Apart);
        let reader = ScopeValue { reader: id("r"), at: Moment(1), sights: vec![Sight { place: parent, window: Window::ALWAYS, floor: 3 }] };
        assert!(!reader.admits(&sub, Moment(0), 0), "a sight at the parent shows nothing of the sub-project");
        // TRIAL[scope-10]: ParentChain fits a graph as a set of ancestors, but says no distance for one reached by two paths and orders equal distances by insertion.
        let chain = ParentChain { ancestors: vec![(0, sub), (1, parent)] };
        assert_eq!(chain.nearest_first(), vec![sub, parent]);
    }

    #[test]
    fn sp_4_holds_for_a_private_thread_too() {
        let place = Place { relationship: Axis::One(id("thread")), ..Place::whole_world(id("world")) };
        let t = PrivateThread::start(id("thread"), id("room"), place, &human("ann"), Moment(1)).unwrap().roster;
        let t = t.add(&human("ann"), id("bob"), History::Full, Moment(2)).unwrap().roster;
        let x = t.remove(&human("ann"), id("bob"), Moment(10)).unwrap().roster;
        // Y: bob leaves and ann adds him again, not knowing of X's remove.
        let y = t.leave(&human("bob"), Moment(9)).unwrap().roster;
        let y = y.add(&human("ann"), id("bob"), History::FromNow, Moment(11)).unwrap().roster;
        let xy = x.merge(&y).unwrap();
        assert_eq!(xy, y.merge(&x).unwrap());
        assert_eq!(xy.state_of(&id("bob")), ThreadState::Out);
    }
}
