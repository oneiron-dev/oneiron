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
//! - Scope's signed acts and their fold rule, card T1 ([`acts`]);
//! - the rosters Scope keeps (step 3, 1.1): a room's ([`room`], with its roles as data in
//!   [`roles`]) and a private thread's ([`thread`]), each the fold of a change log ([`log`]) whose
//!   merge keeps SP-4; pure moves that give the new roster and the line it adds;
//! - the scope given to a contact, a reader outside the vault ([`contact`], seam 4), and the one
//!   spelling of the address a contact is found by ([`address`]);
//! - who an audience names and who an addressed row is for ([`addressed`]);
//! - the relationship key of a row as a set, and its meet ([`relationship`]);
//! - where a new row is born and what a later write may not do to its stamp ([`placement`]);
//! - the audience rule ([`audience`]) and the route out ([`route`]), seam 4;
//! - the stricter of two, once, for Setting and Grant ([`stricter`]);
//! - the reader's scope from proved facts, the meet of everyone an answer reaches, and the reader
//!   rule NI-1 ([`reader`]);
//! - the one comparison of places along a project's ancestry, card T6 ([`ancestry`]);
//! - what a turn may draw on by who is present, the Owner or not ([`disclosure`]);
//! - the sensitivity bands a [`Sight::floor`] is compared with ([`level`]).
//!
//! Scope reads no clock and starts nothing; moments are handed in.
// OPEN[C-07]: when a new subject is a world or a new vault is hidden here: it changes what `Place::world` names and nothing outside this crate.

pub mod acts;
pub mod address;
pub mod addressed;
pub mod ancestry;
pub mod audience;
pub mod contact;
pub mod description;
pub mod disclosure;
pub mod log;
pub mod placement;
pub mod reader;
pub mod relationship;
pub mod roles;
pub mod room;
pub mod row_readers;
pub mod roster_read;
pub mod roster_rows;
pub mod route;
pub mod stricter;
pub mod thread;

#[cfg(test)]
mod two_threads;
#[cfg(test)]
mod test_values;
#[cfg(test)]
mod tests_plain_reader;
#[cfg(test)]
mod tests_let_back_in;
#[cfg(test)]
mod tests_held_reader;
#[cfg(test)]
mod tests_roster_read;

use core_base::fingerprint::Id;
use core_base::register::Name;
use serde::{Deserialize, Serialize};
pub use core_rows::scope::{Axis, Moment, Place, Relation, ScopeValue, Sight, Window, level};

/// The judgement over a scope value. The value itself is `core_rows::scope::ScopeValue`: data that a pack's body
/// is handed too. What it admits is decided here, by Scope.
pub trait ScopeValueRules {
    /// True when a row at `place`, written at `written`, of sensitivity `level`, may be shown to
    /// this reader: some sight holds the place, the moment and the level.
    fn admits(&self, place: &Place, written: Moment, level: u8) -> bool;
}

impl ScopeValueRules for ScopeValue {
    fn admits(&self, place: &Place, written: Moment, level: u8) -> bool {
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
    /// The places from the nearest to the farthest, each once at its shortest distance; equal
    /// distances are ordered by place, so every machine gives the same order.
    pub fn nearest_first(&self) -> Vec<Place> {
        let mut v = self.ancestors.clone();
        v.sort();
        let mut seen = std::collections::BTreeSet::new();
        v.into_iter().filter(|(_, p)| seen.insert(*p)).map(|(_, p)| p).collect()
    }
}

// ---------------------------------------------------------------------------------------------
// Beside the fixed surface
// ---------------------------------------------------------------------------------------------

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

/// A mover's standing in the vault, as the Gate proved it (Grant and People sit above Scope, so
/// their answer is handed in as a value).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultStanding {
    Owner,
    Admin,
    Other,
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
    /// By default an agent joins only by a mention or a task (ARCH-0006a `#rooms-threads`, item 6);
    /// the Setting [`crate::room::SETTING_AGENT_JOINS_BY_ITSELF`] lets it join by itself.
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
    /// Someone who is not in a private thread and is no Owner gives "from now" only.
    pub const FULL_HISTORY_FROM_OUTSIDE: Name = Name::new("scope.full_history_from_outside");
    /// The person named was erased from the vault and is added to no roster again.
    pub const PERSON_ERASED: Name = Name::new("scope.person_erased");
    /// A line carried by a signed act names a mover the act's signer does not write for.
    pub const LINE_BY_ANOTHER: Name = Name::new("scope.line_by_another");
    /// A line says a person was erased from the vault, and no erasure of them came with the act.
    pub const ERASURE_UNPROVED: Name = Name::new("scope.erasure_unproved");
    /// A line does not name as known what the signed act that carries it was written after.
    pub const LINE_KNEW_OTHERWISE: Name = Name::new("scope.line_knew_otherwise");
    /// A private thread's place is inside its room's, so being in the room would show the thread.
    pub const THREAD_PLACE_IN_ROOM: Name = Name::new("scope.thread_place_in_room");
    /// A room is made at a place where another room stands: a place holds one room (q43).
    pub const PLACE_HAS_A_ROOM: Name = Name::new("scope.place_has_a_room");
    /// A text handed in as a mail address is none.
    pub const ADDRESS_NOT_MAIL: Name = Name::new("scope.address.not_mail");
    /// Neither the producing act nor the kind's declaration says where a new row sits.
    pub const PLACEMENT_UNPROVED: Name = Name::new("scope.placement.unproved");
    /// A later write of a row would move it or lower its band without the act that does so.
    pub const PLACEMENT_CHANGED_IN_PASSING: Name = Name::new("scope.placement.changed_in_passing");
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
        FULL_HISTORY_FROM_OUTSIDE,
        PERSON_ERASED,
        LINE_BY_ANOTHER,
        ERASURE_UNPROVED,
        LINE_KNEW_OTHERWISE,
        THREAD_PLACE_IN_ROOM,
        PLACE_HAS_A_ROOM,
        ADDRESS_NOT_MAIL,
        PLACEMENT_UNPROVED,
        PLACEMENT_CHANGED_IN_PASSING,
    ]
}

/// One row per room: its place, its roles and its change log ([`room::RoomRoster`]).
pub const TABLE_ROOM: Name = Name::new("scope.room");
/// One opaque project id per linked extra room, keyed by the room id.
pub const TABLE_ROOM_PROJECT: Name = Name::new("scope.room_project");
pub const KIND_ROOM_PROJECT: Name = Name::new("scope.room_project");
/// One row per private thread: its place, its starter and its change log ([`thread::PrivateThread`]).
pub const TABLE_THREAD: Name = Name::new("scope.thread");
/// The kind of a room's row in [`TABLE_ROOM`].
pub const KIND_ROOM_ROSTER: Name = Name::new("scope.room_roster");
/// The kind of a private thread's row in [`TABLE_THREAD`].
pub const KIND_THREAD_AUDIENCE: Name = Name::new("scope.thread_audience");
/// One row per contact given a scope ([`contact::ContactScope`]), keyed by the contact's id.
pub const TABLE_CONTACT: Name = Name::new("scope.contact");

/// One kind of row Scope keeps, as the Gate declares it to the Store. Scope cannot name the Store's
/// `KindDecl`; each of these is `KindDecl::new(kind, table, Shape::Table)` with the travel said here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeKind {
    pub kind: Name,
    pub table: Name,
    /// `None`: the rows travel to every machine of the vault. A local projection instead
    /// travels in the signed act from which each machine builds it.
    pub stays_on_one_machine: Option<&'static str>,
}

/// All Scope tables registered by the Gate, including projections of signed acts.
pub fn kinds() -> Vec<ScopeKind> {
    let mut kinds = body_kinds();
    kinds.push(ScopeKind {
        kind: KIND_ROOM_PROJECT,
        table: TABLE_ROOM_PROJECT,
        stays_on_one_machine: None,
    });
    kinds.push(ScopeKind {
        kind: description::TABLE_DESCRIPTION,
        table: description::TABLE_DESCRIPTION,
        stays_on_one_machine: Some("each machine reads the description from the signed making"),
    });
    kinds
}

/// Scope's primary tables. The room projections are registered separately in `kinds`.
pub fn body_kinds() -> Vec<ScopeKind> {
    let kind = |kind, table| ScopeKind { kind, table, stays_on_one_machine: None };
    vec![
        kind(KIND_ROOM_ROSTER, TABLE_ROOM),
        kind(KIND_THREAD_AUDIENCE, TABLE_THREAD),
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
    use crate::test_values::human;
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

    fn room_place() -> Place {
        Place { relationship: Axis::One(id("room")), ..Place::whole_world(id("world")) }
    }
    fn a_room() -> RoomRoster {
        let r = RoomRoster::make(id("room"), room_place(), RoomRoles::shipped(), &human(id("first")), Moment(1)).unwrap().roster;
        r.add(&human(id("first")), id("second"), History::Full, None, Moment(2)).unwrap().roster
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
        let room = room.add(&human(id("first")), id("agent"), History::Full, None, Moment(5)).unwrap().roster;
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

    /// SP-3, and SC4: what a reader is shown of a room or a private thread is what was written
    /// inside their recorded window; after a removal the window is shut for good.
    #[test]
    fn sp_3_someone_removed_is_shown_nothing_written_after_the_removal() {
        let room = a_room().remove(&human(id("first")), id("second"), Moment(50)).unwrap().roster;
        let second = ScopeValue { reader: id("second"), at: Moment(70), sights: room.sights_of(&id("second")) };
        assert!(second.admits(&room_place(), Moment(40), level::UNSTAMPED), "what was written while in stays readable");
        assert!(!second.admits(&room_place(), Moment(50), level::PUBLIC));
        assert!(!second.admits(&room_place(), Moment(60), level::PUBLIC));
        assert!(room.roster().member(&id("second")).is_none());
        // The same for a private thread.
        let place = Place { relationship: Axis::One(id("thread")), ..Place::whole_world(id("world")) };
        let t = PrivateThread::start(id("thread"), id("room"), place, &human(id("first")), Moment(1)).unwrap().roster;
        let t = t.add(&human(id("first")), id("second"), History::Full, Moment(2)).unwrap().roster;
        let t = t.remove(&human(id("first")), id("second"), Moment(30)).unwrap().roster;
        let second = ScopeValue { reader: id("second"), at: Moment(40), sights: t.sights_of(&id("second")) };
        assert!(second.admits(&place, Moment(20), level::SENSITIVE) && !second.admits(&place, Moment(35), level::PUBLIC));
    }

    #[test]
    fn sp_4_a_remove_that_meets_an_add_made_without_knowing_of_it_wins_both_ways_round() {
        // Two machines hold the same room: first (owner) and second (admin, in).
        let base = a_room().set_role(&human(id("first")), id("second"), roles::ADMIN, Moment(3)).unwrap().roster;
        // Machine X: first removes second. Machine Y, not knowing of it: second adds third, then third adds fourth.
        let x = base.remove(&human(id("first")), id("second"), Moment(10)).unwrap().roster;
        let y = base.add(&human(id("second")), id("third"), History::Full, None, Moment(11)).unwrap().roster;
        let y = y.add(&human(id("third")), id("fourth"), History::Full, None, Moment(12)).unwrap().roster;
        // Machine X again, not knowing of Y: first adds third and later removes them.
        let x = x.add(&human(id("first")), id("third"), History::FromNow, None, Moment(13)).unwrap().roster;
        let x = x.remove(&human(id("first")), id("third"), Moment(14)).unwrap().roster;
        let xy = x.merge(&y).unwrap();
        let yx = y.merge(&x).unwrap();
        assert_eq!(xy, yx, "the merge is the same both ways round");
        assert_eq!(xy.state_of(&id("second")), RoomState::Out);
        // Y's add of third met X's remove of third, made without knowing of it: the remove wins, and the
        // add gives no window; X's own add of third was ended by that remove.
        assert_eq!(xy.state_of(&id("third")), RoomState::Out);
        let third = xy.sights_of(&id("third"));
        assert_eq!(third.len(), 1);
        assert_eq!(third[0].window, Window { from: Some(Moment(13)), until: Some(Moment(14)) });
        // The fourth's add met no remove of fourth, and still counts for nothing: third, who added fourth, did so
        // without knowing of their own removal (GR-3's second half, carried in `log.rs`).
        assert_eq!(xy.state_of(&id("fourth")), RoomState::NotIn);
        // An add made after the remove, knowing of it, counts.
        let again = xy.add(&human(id("first")), id("second"), History::FromNow, None, Moment(20)).unwrap().roster;
        assert_eq!(again.state_of(&id("second")), RoomState::In);
        assert_eq!(again.merge(&x).unwrap(), again, "an older copy merged in changes nothing");
        // Roles set at once on two machines: the stricter stands.
        let r1 = again.set_role(&human(id("first")), id("second"), roles::ADMIN, Moment(21)).unwrap().roster;
        let r2 = again.set_role(&human(id("first")), id("second"), roles::OWNER, Moment(21)).unwrap().roster;
        assert_eq!(r1.merge(&r2).unwrap().role_of(&id("second")), Some(roles::ADMIN));
        assert_eq!(r2.merge(&r1).unwrap().role_of(&id("second")), Some(roles::ADMIN));
    }

    /// GR-3's second half for a roster: what someone did without knowing they had been removed
    /// counts for nothing once the two machines meet, and neither does what was built on it;
    /// what they did before the removal, and what others did, stands.
    #[test]
    fn sp_4_a_move_made_without_knowing_of_the_movers_own_removal_counts_for_nothing_nor_what_hangs_on_it() {
        let base = a_room().set_role(&human(id("first")), id("second"), roles::ADMIN, Moment(3)).unwrap().roster;
        let base = base.add(&human(id("second")), id("early"), History::Full, None, Moment(4)).unwrap().roster;
        // Machine X: the room's owner removes the admin. Machine Y, not knowing of it: the admin
        // adds a guest, and the guest adds a friend. Nobody removes either of the two.
        let x = base.remove(&human(id("first")), id("second"), Moment(10)).unwrap().roster;
        let x = x.add(&human(id("first")), id("by the owner"), History::Full, None, Moment(11)).unwrap().roster;
        let y = base.add(&human(id("second")), id("guest"), History::Full, None, Moment(12)).unwrap().roster;
        let y = y.add(&human(id("guest")), id("friend"), History::Full, None, Moment(14)).unwrap().roster;
        let xy = x.merge(&y).unwrap();
        assert_eq!(xy, y.merge(&x).unwrap(), "the same both ways round");
        for (who, state) in [("second", RoomState::Out), ("guest", RoomState::NotIn), ("friend", RoomState::NotIn), ("early", RoomState::In), ("by the owner", RoomState::In), ("first", RoomState::In)] {
            assert_eq!(xy.state_of(&id(who)), state, "{who}");
        }
        assert!(xy.sights_of(&id("guest")).is_empty() && xy.sights_of(&id("friend")).is_empty(), "no window was ever given");
        // On machine Y alone, before the two meet, the moves counted: nothing was known of the removal.
        assert_eq!((y.state_of(&id("guest")), y.state_of(&id("friend"))), (RoomState::In, RoomState::In));
        // Someone the vault's Owner adds from outside the room has no add of their own to lean on, and stands.
        let z = xy.add_by(&human(id("the owner of the vault")), VaultStanding::Owner, id("friend"), History::FromNow, None, Moment(20)).unwrap().roster;
        assert_eq!(z.state_of(&id("friend")), RoomState::In);
    }

    /// GR-3's second half follows what a move depended on through role changes too: an add that
    /// needed a promotion falls with the promotion, and an add the mover's own role allowed stands.
    /// A line that stood on a standing outside the room (the vault's Owner, the Setting that lets
    /// an agent join by itself) does not fall with the mover's place in the room.
    #[test]
    fn sp_4_an_add_that_needed_a_promotion_falls_with_it_and_a_standing_outside_the_room_does_not() {
        let (maker, second, member, vault_owner) = (human(id("maker")), human(id("second owner")), human(id("member")), human(id("owner of the vault")));
        let helper = Actor { who: id("helper"), kind: ActorKind::Agent };
        let base = RoomRoster::make(id("room"), room_place(), RoomRoles::shipped(), &maker, Moment(1)).unwrap().roster;
        let base = base.add(&maker, second.who, History::Full, Some(roles::OWNER), Moment(2)).unwrap().roster;
        let base = base.add(&maker, member.who, History::Full, None, Moment(3)).unwrap().roster;
        let base = base.add(&maker, vault_owner.who, History::Full, None, Moment(4)).unwrap().roster;
        // Machine X: the maker removes the second owner and the vault's Owner from the room.
        let x = base.remove(&maker, second.who, Moment(10)).unwrap().roster;
        let x = x.remove(&maker, vault_owner.who, Moment(11)).unwrap().roster;
        // Machine Y, not knowing of it: the second owner promotes the member, who then gives a
        // role on add (which only the promotion allows) and adds someone plainly (which a member may).
        let y = base.set_role(&second, member.who, roles::OWNER, Moment(12)).unwrap().roster;
        let y = y.add(&member, id("by the promotion"), History::Full, Some(roles::ADMIN), Moment(13)).unwrap().roster;
        let y = y.add(&member, id("by the member"), History::Full, None, Moment(14)).unwrap().roster;
        // The second owner adds an agent, which leaves and joins again by itself under the Setting.
        let y = y.add(&second, helper.who, History::FromNow, None, Moment(15)).unwrap().roster;
        let y = y.leave(&helper, Moment(16)).unwrap().roster;
        let y = y.join_by_itself(&helper, true, Moment(17)).unwrap().roster;
        // The vault's Owner, a plain member of the room, adds someone on their standing in the vault.
        let y = y.add_by(&vault_owner, VaultStanding::Owner, id("by the vault's owner"), History::Full, None, Moment(18)).unwrap().roster;
        let xy = x.merge(&y).unwrap();
        assert_eq!(xy, y.merge(&x).unwrap(), "the same both ways round");
        assert_eq!(xy.role_of(&member.who), Some(roles::MEMBER), "the promotion by someone removed at the same time counts for nothing");
        for (who, state) in [("by the promotion", RoomState::NotIn), ("by the member", RoomState::In), ("helper", RoomState::In), ("owner of the vault", RoomState::Out), ("by the vault's owner", RoomState::In)] {
            assert_eq!(xy.state_of(&id(who)), state, "{who}");
        }
        assert_eq!(y.state_of(&id("by the promotion")), RoomState::In, "on machine Y alone, before the two meet, it counted");
    }

    #[test]
    fn sc_5_an_erased_person_is_never_restored_by_a_late_add_both_ways_round() {
        let base = a_room();
        // Machine X: second is erased from the vault. Machine Y, not knowing of it: second leaves and first adds them again.
        let x = base.erase(id("second"), id("first"), Moment(10)).roster;
        let y = base.leave(&human(id("second")), Moment(9)).unwrap().roster;
        let y = y.add(&human(id("first")), id("second"), History::FromNow, None, Moment(11)).unwrap().roster;
        let xy = x.merge(&y).unwrap();
        assert_eq!(xy, y.merge(&x).unwrap(), "the merge is the same both ways round");
        assert_eq!(xy.state_of(&id("second")), RoomState::NotIn);
        assert!(xy.sights_of(&id("second")).is_empty() && xy.roster().member(&id("second")).is_none(), "no membership and no window of the past");
        assert_eq!(xy.add(&human(id("first")), id("second"), History::Full, None, Moment(20)).unwrap_err().word, words::PERSON_ERASED);
        assert_eq!(xy.state_of(&id("first")), RoomState::In, "nobody else is touched");
        assert_eq!(RoomRoster::from_bytes(&xy.to_bytes()).unwrap(), xy, "the line is kept in the room's own row");
        // The same in a private thread.
        let place = Place { relationship: Axis::One(id("thread")), ..Place::whole_world(id("world")) };
        let t = PrivateThread::start(id("thread"), id("room"), place, &human(id("first")), Moment(1)).unwrap().roster;
        let late = t.add(&human(id("first")), id("second"), History::Full, Moment(2)).unwrap().roster;
        let t = t.erase(id("second"), id("first"), Moment(3)).roster.merge(&late).unwrap();
        assert!(t.sights_of(&id("second")).is_empty());
        assert_eq!(t.add(&human(id("first")), id("second"), History::Full, Moment(4)).unwrap_err().word, words::PERSON_ERASED);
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
        // Along the chain of the sub-project the comparison is `ancestry::relation_along` (card T6).
        let chain = ParentChain { ancestors: vec![(0, sub), (1, parent)] };
        assert_eq!(chain.nearest_first(), vec![sub, parent]);
    }

    #[test]
    fn sp_4_holds_for_a_private_thread_too() {
        let place = Place { relationship: Axis::One(id("thread")), ..Place::whole_world(id("world")) };
        let t = PrivateThread::start(id("thread"), id("room"), place, &human(id("first")), Moment(1)).unwrap().roster;
        let t = t.add(&human(id("first")), id("second"), History::Full, Moment(2)).unwrap().roster;
        let x = t.remove(&human(id("first")), id("second"), Moment(10)).unwrap().roster;
        // Y: second leaves and first adds them again, not knowing of X's remove.
        let y = t.leave(&human(id("second")), Moment(9)).unwrap().roster;
        let y = y.add(&human(id("first")), id("second"), History::FromNow, Moment(11)).unwrap().roster;
        let xy = x.merge(&y).unwrap();
        assert_eq!(xy, y.merge(&x).unwrap());
        assert_eq!(xy.state_of(&id("second")), ThreadState::Out);
    }
}
