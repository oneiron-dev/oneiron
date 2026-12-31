//! Scope's verbs (DESIGN.md 3.11; step 3, 1.1): make a room; add to it, set a role in it, remove
//! from it, leave it, archive it, restore it; start a private thread in a room, add to it, remove
//! from it, leave it; give a contact its scope.
//!
//! Scope sits below the Store and cannot name it: it gives row bodies and pure moves, and its rows
//! are written HERE (Scope's notes, "For the lead"): one row per room in `scope.room`, one per
//! thread in `scope.thread`, one per contact in `scope.contact`, each the roster after the move.
//! Who may move inside a room is the room's own roles (Scope's), read from the roster; the actor's
//! kind (human or agent) is People's answer, handed to Scope as a value. An agent never adds itself.
// OPEN[S1-Q1]: under A how talk behaves is the talk pack's and it calls these verbs; under B they stay as they are.

use super::{answer, args, inside_act_place, person_of, read_answer, words};
use crate::types::{ActDraft, CoreAnswer, CoreFacts, CoreVerb};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{classes, effects as guarded};
use core_decls::grant::powers;
use core_grant::HolderPerson;
use core_pack_api::{
    ActContext, PlaceFrom, READ_ROSTER, ScopeRoster, ScopeRosterMember, ScopeRosterQuery, Undo,
    VerbDecl,
};
use core_rows::scope::{Moment, Window};
use core_rows::store::{Batch, Draft, Expected, KindDecl, Row, RowKey, Shape, View};
use core_scope::contact::{ContactScope, Giver};
use core_scope::description::{self, Description, Kind};
/// The history an add shows the newcomer, named in `RoomAdd` and `ThreadAdd`: re-exported so a caller can fill them.
pub use core_scope::log::History;
use core_scope::log::RoomStatus;
use core_scope::roles::RoomRoles;
use core_scope::room::{Changed, RoomRoster, RoomState};
use core_scope::thread::{PrivateThread, ThreadState};
use core_scope::{
    Actor, ActorKind, Roster, ScopeValueRules, Sight, TABLE_CONTACT, TABLE_RELEASE, TABLE_ROOM,
    TABLE_THREAD, VaultStanding,
};
use serde::de::{self, IntoDeserializer, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The effect of a move on a room's or a thread's roster.
pub const EFFECT_ROSTER: Name = Name::new("scope.roster");
/// The effect of giving an outside reader its scope.
pub const EFFECT_CONTACT_SCOPE: Name = Name::new("scope.contact_scope");

/// The purposes of the ids of a room and a thread: made from the act that makes them, so a repeat
/// of the same act makes the same room.
// TRIAL[join-b04-ids]: no body makes an id under these two purposes any more (a room's and a thread's id is the fingerprint of its making, Scope's `id_of`); they stay declared while `core-gate/src/tables.rs` lists them, and go with that line.
pub const PURPOSE_ROOM: Purpose = Purpose::new("gate.room_id");
pub const PURPOSE_THREAD: Purpose = Purpose::new("gate.thread_id");

pub const MAKE_ROOM: Name = Name::new("scope.make_room");
pub const LINK_ROOM_PROJECT: Name = Name::new("scope.link_room_project");
pub const ADD_TO_ROOM: Name = Name::new("scope.add_to_room");
pub const SET_ROOM_ROLE: Name = Name::new("scope.set_room_role");
pub const REMOVE_FROM_ROOM: Name = Name::new("scope.remove_from_room");
pub const LEAVE_ROOM: Name = Name::new("scope.leave_room");
pub const ARCHIVE_ROOM: Name = Name::new("scope.archive_room");
pub const RESTORE_ROOM: Name = Name::new("scope.restore_room");
pub const START_THREAD: Name = Name::new("scope.start_thread");
pub const ADD_TO_THREAD: Name = Name::new("scope.add_to_thread");
pub const REMOVE_FROM_THREAD: Name = Name::new("scope.remove_from_thread");
pub const LEAVE_THREAD: Name = Name::new("scope.leave_thread");
pub const GIVE_CONTACT_SCOPE: Name = Name::new("scope.give_contact_scope");
pub const READ_ROOMS: Name = Name::new("scope.read_rooms");
pub const RELEASE: Name = Name::new("scope.release");

const F_NOTHING: Name = Name::new("scope.nothing");
const F_MAKE_ROOM: Name = Name::new("scope.make_room_input");
const F_ROOM_ID: Name = Name::new("scope.room_id");
const F_THREAD_ID: Name = Name::new("scope.thread_id");
const F_ROOM_PROJECT_PAIR: Name = Name::new("scope.room_project_pair");
const F_ROOM_ADD: Name = Name::new("scope.room_add");
const F_ROOM_ROLE: Name = Name::new("scope.room_role");
const F_ROOM_MEMBER: Name = Name::new("scope.room_member");
const F_THREAD_ADD: Name = Name::new("scope.thread_add");
const F_THREAD_MEMBER: Name = Name::new("scope.thread_member");
const F_ROSTER: Name = Name::new("scope.roster");
const F_THREAD_SEEN: Name = Name::new("scope.thread_seen");
const F_CONTACT_SIGHTS: Name = Name::new("scope.contact_sights");
const F_CONTACT_SCOPE: Name = Name::new("scope.contact_scope");
const F_ROSTER_QUERY: Name = Name::new("scope.roster_query");
const F_ROSTER_SEEN: Name = Name::new("scope.roster_seen");
const F_ROOMS_SEEN: Name = Name::new("scope.rooms_seen");
const F_RELEASE_INPUT: Name = Name::new("scope.release_input");
const F_RELEASE_OUTPUT: Name = Name::new("scope.release_output");

#[cfg(test)]
#[path = "scope_one_room_tests.rs"]
mod scope_one_room_tests;
#[cfg(test)]
#[path = "scope_owner_tests.rs"]
mod scope_owner_tests;

pub(crate) fn verbs() -> Vec<CoreVerb> {
    vec![
        CoreVerb {
            decl: make_room_decl(),
            run: make_room,
        },
        CoreVerb {
            decl: link_room_project_decl(),
            run: link_room_project,
        },
        CoreVerb {
            decl: add_to_room_decl(),
            run: add_to_room,
        },
        CoreVerb {
            decl: set_room_role_decl(),
            run: set_room_role,
        },
        CoreVerb {
            decl: remove_from_room_decl(),
            run: remove_from_room,
        },
        CoreVerb {
            decl: leave_room_decl(),
            run: leave_room,
        },
        CoreVerb {
            decl: archive_room_decl(),
            run: archive_room,
        },
        CoreVerb {
            decl: restore_room_decl(),
            run: restore_room,
        },
        CoreVerb {
            decl: start_thread_decl(),
            run: start_thread,
        },
        CoreVerb {
            decl: add_to_thread_decl(),
            run: add_to_thread,
        },
        CoreVerb {
            decl: remove_from_thread_decl(),
            run: remove_from_thread,
        },
        CoreVerb {
            decl: leave_thread_decl(),
            run: leave_thread,
        },
        CoreVerb {
            decl: give_contact_scope_decl(),
            run: give_contact_scope,
        },
        CoreVerb {
            decl: read_roster_decl(),
            run: read_roster,
        },
        CoreVerb {
            decl: read_rooms_decl(),
            run: read_rooms,
        },
        CoreVerb {
            decl: release_decl(),
            run: release,
        },
    ]
}

/// Scope's primary tables. The Gate registers both these and the projections
/// through `core_scope::kinds`.
pub(crate) fn kinds() -> Vec<KindDecl> {
    core_scope::body_kinds()
        .into_iter()
        .map(|k| {
            let decl = KindDecl::new(k.kind, k.table, Shape::Table);
            match k.stays_on_one_machine {
                Some(reason) => decl.stays_on_one_machine(reason),
                None => decl,
            }
        })
        .collect()
}

/// The kind of the rows of one of Scope's tables, as Scope names it.
fn kind_of(table: &Name) -> Name {
    core_scope::body_kinds()
        .into_iter()
        .find(|k| &k.table == table)
        .map(|k| k.kind)
        .expect("Scope names one kind for each table")
}

// ---------------------------------------------------------------------------------------------
// The declarations
// ---------------------------------------------------------------------------------------------

/// A move on a roster, at the place its frame names (the roster's own place), under the power to
/// do reversible work: who may move inside a room is the room's roles, Scope's.
// TRIAL[verbs-a-12]: Grant's role table has no power for a move inside a room, and the class "member add" names the vault's invite; the Grant floor of a roster move is reversible work, and the room's roles decide.
fn roster_move(name: Name, input: Name, class: Name, undo: Undo) -> VerbDecl {
    VerbDecl {
        place: PlaceFrom::Input,
        power: powers::WORK,
        ..VerbDecl::write(name, input, F_ROSTER, class, undo, &[EFFECT_ROSTER])
    }
}

fn make_room_decl() -> VerbDecl {
    VerbDecl {
        output: F_ROOM_ID,
        ..roster_move(
            MAKE_ROOM,
            F_MAKE_ROOM,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
        )
    }
}
fn link_room_project_decl() -> VerbDecl {
    VerbDecl {
        output: F_ROOM_PROJECT_PAIR,
        ..roster_move(
            LINK_ROOM_PROJECT,
            F_ROOM_PROJECT_PAIR,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
        )
    }
}
fn add_to_room_decl() -> VerbDecl {
    roster_move(
        ADD_TO_ROOM,
        F_ROOM_ADD,
        classes::MEMBER_ADD,
        Undo::ByVerb {
            verb: REMOVE_FROM_ROOM,
        },
    )
}
fn set_room_role_decl() -> VerbDecl {
    roster_move(
        SET_ROOM_ROLE,
        F_ROOM_ROLE,
        classes::REVERSIBLE_WORK,
        Undo::ByVerb {
            verb: SET_ROOM_ROLE,
        },
    )
}
fn remove_from_room_decl() -> VerbDecl {
    roster_move(
        REMOVE_FROM_ROOM,
        F_ROOM_MEMBER,
        classes::MEMBER_REMOVE,
        Undo::ByVerb { verb: ADD_TO_ROOM },
    )
}
fn leave_room_decl() -> VerbDecl {
    roster_move(
        LEAVE_ROOM,
        F_ROOM_ID,
        classes::REVERSIBLE_WORK,
        Undo::ByVerb { verb: ADD_TO_ROOM },
    )
}
fn archive_room_decl() -> VerbDecl {
    let undo = Undo::ByVerb { verb: RESTORE_ROOM };
    roster_move(ARCHIVE_ROOM, F_ROOM_ID, classes::REVERSIBLE_WORK, undo)
}
fn restore_room_decl() -> VerbDecl {
    let undo = Undo::ByVerb { verb: ARCHIVE_ROOM };
    roster_move(RESTORE_ROOM, F_ROOM_ID, classes::REVERSIBLE_WORK, undo)
}
fn start_thread_decl() -> VerbDecl {
    VerbDecl {
        output: F_THREAD_ID,
        ..roster_move(
            START_THREAD,
            F_ROOM_ID,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
        )
    }
}
fn add_to_thread_decl() -> VerbDecl {
    VerbDecl {
        output: F_THREAD_SEEN,
        ..roster_move(
            ADD_TO_THREAD,
            F_THREAD_ADD,
            classes::MEMBER_ADD,
            Undo::ByVerb {
                verb: REMOVE_FROM_THREAD,
            },
        )
    }
}
fn remove_from_thread_decl() -> VerbDecl {
    VerbDecl {
        output: F_THREAD_SEEN,
        ..roster_move(
            REMOVE_FROM_THREAD,
            F_THREAD_MEMBER,
            classes::MEMBER_REMOVE,
            Undo::ByVerb {
                verb: ADD_TO_THREAD,
            },
        )
    }
}
fn leave_thread_decl() -> VerbDecl {
    roster_move(
        LEAVE_THREAD,
        F_THREAD_ID,
        classes::REVERSIBLE_WORK,
        Undo::ByVerb {
            verb: ADD_TO_THREAD,
        },
    )
}
fn give_contact_scope_decl() -> VerbDecl {
    // An agent's widening of what an outside reader sees of a world meets the guarded row (Check-in counts it for an agent only).
    VerbDecl {
        power: powers::GIVE,
        ..VerbDecl::write(
            GIVE_CONTACT_SCOPE,
            F_CONTACT_SIGHTS,
            F_CONTACT_SCOPE,
            classes::WIDEN_OTHERS_GRANT,
            Undo::ByVerb {
                verb: GIVE_CONTACT_SCOPE,
            },
            &[EFFECT_CONTACT_SCOPE, guarded::WORLD_WIDENING],
        )
    }
}

/// The read of a roster (need Roster), under the power to read at the act's place; who may read it is Scope's.
fn read_roster_decl() -> VerbDecl {
    VerbDecl {
        power: powers::READ,
        ..VerbDecl::read(READ_ROSTER, F_ROSTER_QUERY, F_ROSTER_SEEN)
    }
}

fn read_rooms_decl() -> VerbDecl {
    VerbDecl {
        power: powers::READ,
        ..VerbDecl::read(READ_ROOMS, F_NOTHING, F_ROOMS_SEEN)
    }
}

/// Authorized release of a bound derivative from explicit `sources` into `sink` (with preview mode).
fn release_decl() -> VerbDecl {
    VerbDecl {
        place: PlaceFrom::Input,
        power: powers::SHARE_OWN,
        output_placement: Some(core_pack_api::OutputPlacement::SourceSelector {
            selector: Name::new("scope.release.sink"),
        }),
        ..VerbDecl::write(
            RELEASE,
            F_RELEASE_INPUT,
            F_RELEASE_OUTPUT,
            classes::OUTBOUND_SEND,
            Undo::Unstated,
            &[EFFECT_ROSTER],
        )
    }
}

// ---------------------------------------------------------------------------------------------
// The forms
// ---------------------------------------------------------------------------------------------

/// The input of a verb that takes nothing but its frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nothing;

/// `null` and `{}` both mean the original zero-byte `Nothing`. A described making
/// has the postcard form of `Description` (kind followed by the optional title).
struct MakeRoomInput(Option<Description>);

impl Serialize for MakeRoomInput {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match &self.0 {
            None => Nothing.serialize(s),
            Some(d) => d.serialize(s),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MakeFields {
    #[serde(default, deserialize_with = "present")]
    kind: Option<Kind>,
    #[serde(default, deserialize_with = "present")]
    title: Option<String>,
}

fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

impl<'de> Deserialize<'de> for MakeRoomInput {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        if !d.is_human_readable() {
            return d.deserialize_tuple(2, MakeBytes);
        }
        match Option::<MakeFields>::deserialize(d)? {
            Some(MakeFields {
                kind: Some(kind),
                title,
            }) => Ok(Self(Some(Description { kind, title }))),
            Some(MakeFields { title: Some(_), .. }) => Err(de::Error::missing_field("kind")),
            _ => Ok(Self(None)),
        }
    }
}

struct MakeBytes;

impl<'de> Visitor<'de> for MakeBytes {
    type Value = MakeRoomInput;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("nothing or a room description")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        // In postcard only EOF can fail a single byte read. Each of the five enum
        // indices fits one byte. Once it is present, require the rest of the form.
        let Ok(Some(tag)) = seq.next_element::<u8>() else {
            return Ok(MakeRoomInput(None));
        };
        let kind = Kind::deserialize(u32::from(tag).into_deserializer())?;
        let title = seq
            .next_element()?
            .ok_or_else(|| de::Error::missing_field("title"))?;
        Ok(MakeRoomInput(Some(Description { kind, title })))
    }
}

/// The input and answer of an Owner's link or move of an extra room.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkRoomProject {
    pub room: Id,
    pub project: Id,
}

/// A room whose roster the caller can read. An Owner need not be a member.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeRoom {
    pub room: Id,
    pub place: core_rows::scope::Place,
    pub in_now: bool,
}

/// The flat JSON entry. Keep `ScopeRoom` itself as the original three-field wire type.
#[derive(Serialize, Deserialize)]
struct RoomEntry {
    room: Id,
    place: core_rows::scope::Place,
    in_now: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<Kind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    /// On every entry of a list, or on none ([`rooms_seen`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<RoomStatus>,
}

impl RoomEntry {
    fn new(base: ScopeRoom, description: Option<Description>, status: Option<RoomStatus>) -> Self {
        Self {
            room: base.room,
            place: base.place,
            in_now: base.in_now,
            kind: description.as_ref().map(|d| d.kind),
            title: description.and_then(|d| d.title),
            status,
        }
    }
}

struct RoomsSeen(Vec<RoomEntry>);

// A legacy reader still reads the complete directory prefix. Only a described list
// appends a version byte and one optional description per room, in the same order.
const ROOMS_WITH_DESCRIPTIONS: u8 = 1;
// A list with statuses appends the descriptions, then this byte and one status per room, in the
// same order. So a reader that knows no status still reads the rooms and what describes them.
const ROOMS_WITH_STATUSES: u8 = 2;

impl Serialize for RoomsSeen {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            return self.0.serialize(s);
        }
        let rooms: Vec<_> = self
            .0
            .iter()
            .map(|r| ScopeRoom {
                room: r.room,
                place: r.place,
                in_now: r.in_now,
            })
            .collect();
        let has_status = self.0.iter().any(|r| r.status.is_some());
        if !has_status && self.0.iter().all(|r| r.kind.is_none()) {
            return rooms.serialize(s);
        }
        let descriptions: Vec<_> = self
            .0
            .iter()
            .map(|r| r.kind.map(|k| (k, &r.title)))
            .collect();
        if !has_status {
            return (rooms, ROOMS_WITH_DESCRIPTIONS, descriptions).serialize(s);
        }
        let statuses: Vec<_> = self
            .0
            .iter()
            .map(|r| r.status.unwrap_or(RoomStatus::Active))
            .collect();
        (
            rooms,
            ROOMS_WITH_DESCRIPTIONS,
            descriptions,
            ROOMS_WITH_STATUSES,
            statuses,
        )
            .serialize(s)
    }
}

impl<'de> Deserialize<'de> for RoomsSeen {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        if d.is_human_readable() {
            return Vec::deserialize(d).map(Self);
        }
        d.deserialize_tuple(5, RoomBytes)
    }
}

struct RoomBytes;

impl<'de> Visitor<'de> for RoomBytes {
    type Value = RoomsSeen;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a room list with optional descriptions and statuses")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<RoomsSeen, A::Error> {
        let rooms: Vec<ScopeRoom> = seq
            .next_element()?
            .ok_or_else(|| de::Error::missing_field("rooms"))?;
        let Ok(Some(version)) = seq.next_element::<u8>() else {
            return Ok(RoomsSeen(
                rooms
                    .into_iter()
                    .map(|r| RoomEntry::new(r, None, None))
                    .collect(),
            ));
        };
        if version != ROOMS_WITH_DESCRIPTIONS {
            return Err(de::Error::custom("unknown room list version"));
        }
        let descriptions: Vec<Option<Description>> = seq
            .next_element()?
            .ok_or_else(|| de::Error::missing_field("descriptions"))?;
        if descriptions.len() != rooms.len() {
            return Err(de::Error::custom("the room and description counts differ"));
        }
        let mut seen: Vec<_> = rooms
            .into_iter()
            .zip(descriptions)
            .map(|(r, d)| RoomEntry::new(r, d, None))
            .collect();
        let Ok(Some(version)) = seq.next_element::<u8>() else {
            return Ok(RoomsSeen(seen));
        };
        if version != ROOMS_WITH_STATUSES {
            return Err(de::Error::custom("unknown room list version"));
        }
        let statuses: Vec<RoomStatus> = seq
            .next_element()?
            .ok_or_else(|| de::Error::missing_field("statuses"))?;
        if statuses.len() != seen.len() {
            return Err(de::Error::custom("the room and status counts differ"));
        }
        for (entry, status) in seen.iter_mut().zip(statuses) {
            entry.status = Some(status);
        }
        Ok(RoomsSeen(seen))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomAdd {
    pub room: Id,
    pub who: Id,
    pub history: History,
    /// A role other than the one given on add needs the power to set roles in the room.
    pub role: Option<Name>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomRole {
    pub room: Id,
    pub who: Id,
    pub role: Name,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomMember {
    pub room: Id,
    pub who: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadAdd {
    pub thread: Id,
    pub who: Id,
    pub history: History,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadMember {
    pub thread: Id,
    pub who: Id,
}

/// What the mover of a private thread's people is answered. Someone in the thread reads who is in it. The vault's Owner
/// or an Admin who moved it from outside is answered the five facts they may see of it (design chapter 6, "The releases:
/// a closed list"; `core_scope::thread::ThreadFacts`), never who is in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThreadSeen {
    Roster(Roster),
    FromOutside {
        thread: Id,
        starter: Id,
        started: Moment,
        changed: Moment,
        members: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactSights {
    pub contact: Id,
    pub sights: Vec<Sight>,
}

/// Input to `scope.release(sources, derivative, sink)` with `preview` mode.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseInput {
    pub sources: Vec<core_scope::placement::SourceDependency>,
    pub derivative: core_scope::placement::DerivativeSpec,
    pub sink: core_rows::scope::Place,
    /// When `true`, computes whether release is permitted and what target scope/sink applies
    /// without mutating or publishing.
    #[serde(default)]
    pub preview: bool,
}

/// Output of `scope.release(sources, derivative, sink)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseOutput {
    pub preview: bool,
    pub permitted: bool,
    pub published: bool,
    pub sink: core_rows::scope::Place,
    pub target_band: u8,
    pub derivative_id: Id,
    pub bound_digest: Id,
    pub source_count: usize,
    pub disclosure_profile: core_scope::disclosure::DisclosureProfile,
    pub presence_notice: bool,
}

// ---------------------------------------------------------------------------------------------
// The rows, written here from Scope's pure moves
// ---------------------------------------------------------------------------------------------

/// The batch that writes a roster row, expecting the row exactly as it was read (or absent).
fn put_row(
    found: Option<&Row>,
    key: RowKey,
    table: &Name,
    place: core_rows::scope::Place,
    body: Vec<u8>,
) -> Batch {
    let is = found.map_or(Expected::Absent, |r| Expected::Version(r.version()));
    Batch::new()
        .expect(key.clone(), is)
        .put(Draft::new(key, kind_of(table), place, body))
}

fn room_key(room: Id) -> RowKey {
    RowKey::by_id(TABLE_ROOM, room)
}
fn thread_key(thread: Id) -> RowKey {
    RowKey::by_id(TABLE_THREAD, thread)
}

fn no_roster(what: &str) -> Refusal {
    Refusal::new(words::NO_SUCH_ROSTER, format!("no such {what}"))
}

/// A room's roster, inside the act's place.
fn read_room(view: &dyn View, cx: &ActContext, room: Id) -> Result<(Row, RoomRoster), Refusal> {
    let row = view.get(&room_key(room)).ok_or_else(|| no_roster("room"))?;
    let roster = RoomRoster::from_bytes(&row.body)?;
    inside_act_place(cx, roster.place())?;
    Ok((row, roster))
}

fn read_thread(
    view: &dyn View,
    cx: &ActContext,
    thread: Id,
) -> Result<(Row, PrivateThread), Refusal> {
    let row = view
        .get(&thread_key(thread))
        .ok_or_else(|| no_roster("private thread"))?;
    let roster = PrivateThread::of_thread(&thread, &row.body)?;
    inside_act_place(cx, roster.place())?;
    Ok((row, roster))
}

/// How a roster's change leaves the body. In a rooted vault it is Scope's signed act (the Gate's
/// commit signs the draft, and the fold of that act writes the roster's row); with no root nothing
/// is signed and the row is written here.
fn change_of(
    facts: &CoreFacts<'_>,
    (kind, payload): (Name, Vec<u8>),
    row: Batch,
) -> (Batch, Vec<ActDraft>) {
    match facts.folded.rooted {
        true => (Batch::new(), vec![ActDraft { kind, payload }]),
        false => (row, Vec::new()),
    }
}

fn room_row(found: Option<&Row>, roster: &RoomRoster) -> Batch {
    put_row(
        found,
        room_key(roster.room()),
        &TABLE_ROOM,
        *roster.place(),
        roster.to_bytes(),
    )
}

fn write_room(
    facts: &CoreFacts<'_>,
    found: Option<&Row>,
    changed: &Changed<RoomRoster>,
) -> CoreAnswer {
    let (batch, acts) = change_of(facts, changed.as_act(), room_row(found, &changed.roster));
    CoreAnswer {
        acts,
        ..answer(&changed.roster.roster(), batch)
    }
}

fn thread_row(found: Option<&Row>, roster: &PrivateThread) -> Batch {
    put_row(
        found,
        thread_key(roster.thread()),
        &TABLE_THREAD,
        *roster.place(),
        roster.to_bytes(),
    )
}

/// The answer of a move of a thread's people, by what the mover may see of the thread after it.
fn write_thread(
    facts: &CoreFacts<'_>,
    found: &Row,
    changed: &Changed<PrivateThread>,
    mover: &Actor,
    standing: VaultStanding,
) -> Result<CoreAnswer, Refusal> {
    let after = &changed.roster;
    let seen = if after.state_of(&mover.who) == ThreadState::In {
        ThreadSeen::Roster(after.roster())
    } else {
        let f = after.facts(standing).ok_or_else(|| {
            Refusal::new(
                core_scope::words::NOT_A_MEMBER,
                "the mover is not in the thread and is no Owner or Admin of the vault",
            )
        })?;
        ThreadSeen::FromOutside {
            thread: f.thread,
            starter: f.starter,
            started: f.started,
            changed: f.changed,
            members: f.members as u64,
        }
    };
    let (batch, acts) = change_of(facts, changed.as_act(), thread_row(Some(found), after));
    Ok(CoreAnswer {
        acts,
        ..answer(&seen, batch)
    })
}

/// Scope's part of an erase of a person (SC5), for the erase's own commit: in every room and every
/// private thread that names `who`, the line that they were erased from the vault, written by the
/// one who erased. People judges the erasure; no later add brings them back.
pub(crate) fn roster_erasures(
    view: &dyn View,
    facts: &CoreFacts<'_>,
    who: Id,
    by: Id,
    at: Moment,
) -> (Batch, Vec<ActDraft>) {
    let (mut rows, mut acts) = (Batch::new(), Vec::new());
    let mut join = |(batch, drafts): (Batch, Vec<ActDraft>)| {
        rows = std::mem::take(&mut rows).and(batch);
        acts.extend(drafts);
    };
    for (_, row) in view.scan(&TABLE_ROOM, b"") {
        if let Some(roster) = RoomRoster::from_bytes(&row.body)
            .ok()
            .filter(|r| r.state_of(&who) != RoomState::NotIn)
        {
            let changed = roster.erase(who, by, at);
            join(change_of(
                facts,
                changed.as_act(),
                room_row(Some(&row), &changed.roster),
            ));
        }
    }
    for (_, row) in view.scan(&TABLE_THREAD, b"") {
        if let Some(roster) = PrivateThread::from_bytes(&row.body)
            .ok()
            .filter(|r| r.state_of(&who) != ThreadState::NotIn)
        {
            let changed = roster.erase(who, by, at);
            join(change_of(
                facts,
                changed.as_act(),
                thread_row(Some(&row), &changed.roster),
            ));
        }
    }
    (rows, acts)
}

/// True for a person People put out and let back in, as this machine's heads know it: a roster's add of them is taken
/// again by its own act (Scope's `add_let_back_in`). Anyone still out stays refused by Scope's erasure.
fn let_back_in(facts: &CoreFacts<'_>, who: Id) -> bool {
    let person = core_people::PersonId(who);
    facts.folded.people.is_in(&person) && !facts.folded.people.erased_by(&person).is_empty()
}

/// The proved person as Scope's `Actor`: who, and whether a human or an agent (People's answer).
fn actor(cx: &ActContext, facts: &CoreFacts<'_>) -> Result<Actor, Refusal> {
    let (person, kind) = person_of(cx, facts)?;
    let kind = match kind {
        core_people::PersonKind::Human => ActorKind::Human,
        core_people::PersonKind::Agent => ActorKind::Agent,
    };
    Ok(Actor {
        who: person.0,
        kind,
    })
}

/// Whether the proved mover stands as an Owner of the vault, the implicit owner of every room, judged as the fold of
/// Scope's signed acts judges it (`core-gate-read`, `fold_scope` with `owner_grade_at`): an Owner by Grant's answer AND
/// proved at owner grade by the key that signs the act (`CoreFacts::signer`: this machine's key when it speaks for the
/// mover, else the key on the mover's own device; People's `whom_signer_proves`: an owner key or the first Owner's
/// sign-in, never a device key or a limited key). With no root nothing is signed and no fold judges the move: Grant's
/// answer stands alone. A line written on a standing the fold rebuilds otherwise (Outside against Roster) would count
/// for nothing; an Owner whom no key here signs for stands as anyone else, and the Gate refuses the act's drafts.
fn proved_signer(
    facts: &CoreFacts<'_>,
    person: core_people::PersonId,
) -> Option<core_people::SignerProves> {
    let key = facts.signer.as_ref()?;
    core_people::whom_signer_proves(
        &facts.folded.people,
        &facts.folded.rooting(),
        &core_people::SignerSeen::key_now(*key),
    )
    .filter(|s| s.person == person)
}

/// The mover's vault standing together with whether an Owner opening would actually open this call.
/// An `Owner` standing can never be `eligible_closed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CheckedStanding {
    Owner,
    Admin { eligible_closed: bool },
    Other { eligible_closed: bool },
}

impl CheckedStanding {
    fn standing(self) -> VaultStanding {
        match self {
            Self::Owner => VaultStanding::Owner,
            Self::Admin { .. } => VaultStanding::Admin,
            Self::Other { .. } => VaultStanding::Other,
        }
    }

    fn eligible_closed(self) -> bool {
        match self {
            Self::Owner => false,
            Self::Admin { eligible_closed } | Self::Other { eligible_closed } => eligible_closed,
        }
    }

    fn deny_if_eligible(self, _facts: &CoreFacts<'_>, refusal: Refusal) -> Refusal {
        let _ = self.eligible_closed();
        refusal
    }
}

fn map_room_move(
    _checked: CheckedStanding,
    _facts: &CoreFacts<'_>,
    err: core_scope::room::RoomMoveRefusal,
) -> Refusal {
    match err {
        core_scope::room::RoomMoveRefusal::Authority(r)
        | core_scope::room::RoomMoveRefusal::Other(r) => r,
    }
}

fn map_thread_move(
    _checked: CheckedStanding,
    _facts: &CoreFacts<'_>,
    err: core_scope::thread::ThreadMoveRefusal,
) -> Refusal {
    match err {
        core_scope::thread::ThreadMoveRefusal::Authority(r)
        | core_scope::thread::ThreadMoveRefusal::Other(r) => r,
    }
}

fn read_standing(facts: &CoreFacts<'_>) -> VaultStanding {
    if facts.grant_basis().is_granted() {
        VaultStanding::Owner
    } else {
        VaultStanding::Other
    }
}

fn standing_for_proved(
    proved: core_people::SignerProves,
    facts: &CoreFacts<'_>,
) -> CheckedStanding {
    let (can_direct, can_open) = (proved.owner_grade(), proved.how().more_than_a_sign_in());
    if !can_direct && !can_open {
        return CheckedStanding::Other {
            eligible_closed: false,
        };
    }
    match facts.grant_basis() {
        core_decls::grant::GrantBasis::Owner { .. } => {
            if can_direct {
                CheckedStanding::Owner
            } else {
                CheckedStanding::Other {
                    eligible_closed: false,
                }
            }
        }
        core_decls::grant::GrantBasis::Role { .. }
        | core_decls::grant::GrantBasis::Explicit { .. }
        | core_decls::grant::GrantBasis::LegacyOpening { .. }
        | core_decls::grant::GrantBasis::Once { .. } => {
            if can_open {
                CheckedStanding::Owner
            } else {
                CheckedStanding::Other {
                    eligible_closed: false,
                }
            }
        }
        core_decls::grant::GrantBasis::None => CheckedStanding::Other {
            eligible_closed: can_open,
        },
    }
}

fn owner_standing(cx: &ActContext, facts: &CoreFacts<'_>) -> CheckedStanding {
    let Some(person) = cx.actor.as_person() else {
        return CheckedStanding::Other {
            eligible_closed: false,
        };
    };
    if !facts.folded.rooted {
        return if facts.grant_basis().is_granted() {
            CheckedStanding::Owner
        } else {
            CheckedStanding::Other {
                eligible_closed: true,
            }
        };
    }
    proved_signer(facts, person).map_or(
        CheckedStanding::Other {
            eligible_closed: false,
        },
        |proved| standing_for_proved(proved, facts),
    )
}

/// The mover's proved standing in the vault, for a private thread's people (design chapter 6: "anyone in the thread or
/// the Owner or an Admin may add or remove people"): an Owner by Grant's answer; an Admin when Grant's judgement on use
/// says a Grant of the Admin role over the whole vault gives the mover one of that role's powers now. So a Grant that ran
/// out, was narrowed or taken back, and a Delegate whose parent Grant has ended, make no Admin.
// TRIAL[join-admin-1]: Grant has no judgement of a role on use; asked power by power of the Admin role, and Grant names the first Grant that gives a power, so an Admin whose every power an earlier Grant of theirs also gives is not seen as one.
fn is_vault_admin(cx: &ActContext, facts: &CoreFacts<'_>) -> bool {
    let (f, table) = (facts.folded, facts.folded.role_table());
    let of_admin = |id: core_grant::GrantId| {
        f.grant.grant(&id).is_some_and(|(g, _)| {
            g.role == Some(core_decls::grant::roles::ADMIN) && g.reach == core_grant::Reach::Vault
        })
    };
    let given_now = |power: &Name| {
        core_gate_read::judge::judge_with_table_max_hops_folded(
            f,
            &facts.tables.keys,
            &cx.actor,
            power,
            &core_grant::Reach::Vault,
            table,
            &core_scope::ParentChain::default(),
            facts.times.authority,
        )
        .into_result()
        .is_ok_and(|yes| {
            yes.under
                .iter()
                .any(|u| matches!(u.basis, core_grant::Basis::Grant(id) if of_admin(id)))
        })
    };
    table
        .ok()
        .and_then(|t| t.powers_of(&core_decls::grant::roles::ADMIN))
        .is_some_and(|powers| powers.iter().any(given_now))
}

fn vault_standing(cx: &ActContext, facts: &CoreFacts<'_>) -> CheckedStanding {
    owner_standing(cx, facts)
}

fn vault_standing_for_add(
    cx: &ActContext,
    facts: &CoreFacts<'_>,
    history: History,
) -> CheckedStanding {
    let owner = owner_standing(cx, facts);
    if owner == CheckedStanding::Owner {
        return owner;
    }
    if history == History::FromNow && is_vault_admin(cx, facts) {
        return CheckedStanding::Admin {
            eligible_closed: owner.eligible_closed(),
        };
    }
    owner
}

// ---------------------------------------------------------------------------------------------
// The bodies
// ---------------------------------------------------------------------------------------------

/// A room at the act's place, with the shipped room roles; its maker is its first member. The
/// room's id is the fingerprint of its making (`RoomRoster::make_at`), which the fold of
/// `scope.room.made` judges it by; the same act run again makes the same room.
/// A place holds one room (q43): a room at a place where another room stands is refused by name, with the place, the room
/// that stands there and the way out. The Gate finds a post's audience as the roster of the room at the act's place
/// (`core-gate-read`, `destination_roster`), so a second room there would read the first room's people as its own.
// TRIAL[scope-1]: the room's place is the act's, handed in when it is made; no axis of a place names a room.
fn make_room(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let bytes = super::frame_args(&make_room_decl(), cx, input)?;
    let Ok((MakeRoomInput(description), [])) = postcard::take_from_bytes(&bytes) else {
        return Err(Refusal::new(
            words::INPUT_UNREADABLE,
            "expected scope.make_room_input",
        ));
    };
    let made = RoomRoster::make_at(cx.place, RoomRoles::shipped(), &actor(cx, facts)?, cx.at)?;
    let room = made.roster.room();
    if let Some(standing) = room_at(view, &cx.place) {
        let place = place_text(&cx.place);
        return Err(Refusal::new(
            core_scope::words::PLACE_HAS_A_ROOM,
            format!(
                "the place {place} holds the room {} already, and a place holds one room: draw a place for the new room (`id` prints one) and make it there, as tools/m2/attach.sh does for a company",
                standing.to_hex()
            ),
        ));
    }
    let act = core_scope::acts::room_made(&made.roster, description.as_ref());
    let mut rows = room_row(None, &made.roster);
    if let Some(description) = &description {
        rows = rows.and(description::put(&made.roster, description));
    }
    if !facts.folded.rooted && cx.place == core_gate_read::folded::house_room_place() {
        let agents = core_gate_read::folded::house_room_agents(&cx.place, &facts.folded.people);
        rows = rows.and(core_scope::house_agents::rewrite_rows(
            view,
            Some((room, cx.place)),
            &agents,
        ));
    }
    let (batch, acts) = change_of(facts, act, rows);
    Ok(CoreAnswer {
        acts,
        ..answer(&room, batch)
    })
}

fn link_room_project(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let pair: LinkRoomProject = args(&link_room_project_decl(), cx, input)?;
    let not_the_owner = || {
        Refusal::new(
            core_scope::words::NOT_THE_OWNER,
            "a room is linked only in a rooted vault, by a person (not an agent) who holds scope.power.link_room_project: every Owner, or anyone an Owner gave it to",
        )
    };
    if !facts.folded.rooted || actor(cx, facts)?.kind != ActorKind::Human {
        return Err(not_the_owner());
    }
    let checked = owner_standing(cx, facts);
    if checked.standing() != VaultStanding::Owner {
        return Err(checked.deny_if_eligible(facts, not_the_owner()));
    }
    read_room(view, cx, pair.room)?;
    if core_project::read_in_force(view, core_project::ProjectId(pair.project))
        .filter(|state| inside_act_place(cx, &state.place).is_ok())
        .is_none()
    {
        return Err(Refusal::new(
            core_project::words::UNKNOWN_PROJECT,
            "no state in force of this project on this machine",
        ));
    }
    let mut result = answer(&pair, Batch::new());
    if core_scope::room::linked_project(view, pair.room) != Some(pair.project) {
        result.acts.push(ActDraft {
            kind: core_scope::acts::ACT_ROOM_LINKED,
            payload: core_scope::acts::head_payload(&pair),
        });
    }
    Ok(result)
}

/// The room that stands at exactly this place, if any (the place `destination_roster` binds a post's readers by).
fn room_at(view: &dyn View, place: &core_rows::scope::Place) -> Option<Id> {
    view.scan(&TABLE_ROOM, b"")
        .into_iter()
        .find_map(|(_, row)| {
            RoomRoster::from_bytes(&row.body)
                .ok()
                .filter(|r| r.place() == place)
                .map(|r| r.room())
        })
}

/// A place as the door's `--place` takes it and `id` prints it (the place's JSON).
fn place_text(place: &core_rows::scope::Place) -> String {
    use core_rows::scope::Axis;
    let axis = |a: &Axis| match a {
        Axis::Whole => "\"Whole\"".to_string(),
        Axis::One(id) => format!("{{\"One\":\"{}\"}}", id.to_hex()),
    };
    format!(
        "{{\"world\":\"{}\",\"facet\":{},\"relationship\":{},\"project\":{}}}",
        place.world.to_hex(),
        axis(&place.facet),
        axis(&place.relationship),
        axis(&place.project)
    )
}

/// What an add of someone else to a room or a thread reaches beyond its verb's declaration (card T15, Check-in's
/// `room_add_reaches`): an agent's add that shows the newcomer the earlier history widens a world, so the door holds
/// it for an ask; an add from now on, and a person's add, reach nothing more. An actor who is no person of the vault
/// reaches nothing here: the body refuses that add itself.
pub(crate) fn add_reaches(
    verb: &Name,
    cx: &ActContext,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<std::collections::BTreeSet<Name>, Refusal> {
    let history = if *verb == ADD_TO_ROOM {
        args::<RoomAdd>(&add_to_room_decl(), cx, input)?.history
    } else {
        args::<ThreadAdd>(&add_to_thread_decl(), cx, input)?.history
    };
    let Ok((adder, adder_kind)) = person_of(cx, facts) else {
        return Ok(Default::default());
    };
    Ok(core_checkin::room_add_reaches(&core_checkin::RoomAdd {
        adder,
        adder_kind,
        full_history: history == History::Full,
        closed_room_owners: None,
    }))
}

fn add_to_room(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: RoomAdd = args(&add_to_room_decl(), cx, input)?;
    let (row, roster) = read_room(view, cx, a.room)?;
    let mover = actor(cx, facts)?;
    let checked = owner_standing(cx, facts);
    let standing = checked.standing();
    let changed = match let_back_in(facts, a.who) {
        true => roster.add_let_back_in_checked(&mover, standing, a.who, a.history, a.role, cx.at),
        false => roster.add_by_checked(&mover, standing, a.who, a.history, a.role, cx.at),
    }
    .map_err(|err| map_room_move(checked, facts, err))?;
    Ok(write_room(facts, Some(&row), &changed))
}

fn set_room_role(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: RoomRole = args(&set_room_role_decl(), cx, input)?;
    let (row, roster) = read_room(view, cx, a.room)?;
    let mover = actor(cx, facts)?;
    let checked = owner_standing(cx, facts);
    let changed = roster
        .set_role_by_checked(&mover, checked.standing(), a.who, a.role, cx.at)
        .map_err(|err| map_room_move(checked, facts, err))?;
    Ok(write_room(facts, Some(&row), &changed))
}

fn remove_from_room(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: RoomMember = args(&remove_from_room_decl(), cx, input)?;
    let (row, roster) = read_room(view, cx, a.room)?;
    let mover = actor(cx, facts)?;
    let checked = owner_standing(cx, facts);
    let implicit =
        core_gate_read::folded::is_house_room_agent(roster.place(), a.who, &facts.folded.people);
    let changed = roster
        .remove_by_checked_with_implicit(&mover, checked.standing(), a.who, implicit, cx.at)
        .map_err(|err| map_room_move(checked, facts, err))?;
    Ok(write_room(facts, Some(&row), &changed))
}

fn leave_room(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let room: Id = args(&leave_room_decl(), cx, input)?;
    let (row, roster) = read_room(view, cx, room)?;
    let mover = actor(cx, facts)?;
    let implicit = core_gate_read::folded::is_house_room_agent(
        roster.place(),
        mover.who,
        &facts.folded.people,
    );
    let changed = roster.leave_with_implicit(&mover, implicit, cx.at)?;
    Ok(write_room(facts, Some(&row), &changed))
}

/// Archives a room or makes it active again, by whoever may set its roles. The status is all that
/// changes: an archived room is listed, read and written as before. A room that has the status
/// already is left as it is.
fn set_room_status(
    decl: &VerbDecl,
    status: RoomStatus,
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let room: Id = args(decl, cx, input)?;
    let (row, roster) = read_room(view, cx, room)?;
    let mover = actor(cx, facts)?;
    let standing = owner_standing(cx, facts).standing();
    let changed = roster.set_status_by(&mover, standing, status)?;
    Ok(changed.map_or_else(
        || answer(&roster.roster(), Batch::new()),
        |changed| write_room(facts, Some(&row), &changed),
    ))
}

fn archive_room(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let decl = archive_room_decl();
    set_room_status(&decl, RoomStatus::Archived, cx, view, input, facts)
}

fn restore_room(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let decl = restore_room_decl();
    set_room_status(&decl, RoomStatus::Active, cx, view, input, facts)
}

/// A private thread in a room, at the act's place, which shares no row with the room's. Scope's
/// checked start (`PrivateThread::start_in`) judges it: the room is known, the starter is in it or
/// is the vault's Owner, and the thread's id is the fingerprint of its start.
fn start_thread_standing(
    room: &RoomRoster,
    starter: &Actor,
    implicit_member: bool,
    cx: &ActContext,
    facts: &CoreFacts<'_>,
) -> CheckedStanding {
    if room.state_of_with_implicit(&starter.who, implicit_member) == RoomState::In {
        CheckedStanding::Other {
            eligible_closed: false,
        }
    } else {
        owner_standing(cx, facts)
    }
}

fn start_thread(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let room: Id = args(&start_thread_decl(), cx, input)?;
    let starter = actor(cx, facts)?;
    let row = view.get(&room_key(room)).ok_or_else(|| no_roster("room"))?;
    let room_roster = RoomRoster::from_bytes(&row.body)?;
    let implicit = core_gate_read::folded::is_house_room_agent(
        room_roster.place(),
        starter.who,
        &facts.folded.people,
    );
    let checked = start_thread_standing(&room_roster, &starter, implicit, cx, facts);
    let started = PrivateThread::start_in_checked_with_implicit(
        &room_roster,
        cx.place,
        &starter,
        checked.standing(),
        implicit,
        cx.at,
    )
    .map_err(|err| map_thread_move(checked, facts, err))?;
    let thread = started.roster.thread();
    if view.get(&thread_key(thread)).is_some() {
        return Ok(answer(&thread, Batch::new()));
    }
    let (batch, acts) = change_of(facts, started.as_act(), thread_row(None, &started.roster));
    Ok(CoreAnswer {
        acts,
        ..answer(&thread, batch)
    })
}

fn add_to_thread(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: ThreadAdd = args(&add_to_thread_decl(), cx, input)?;
    let (row, roster) = read_thread(view, cx, a.thread)?;
    let mover = actor(cx, facts)?;
    // The vault standing, in the thread or not, as the fold judges the signed line (`owner_standing`): a line written
    // on another standing (Outside against Roster) would count for nothing.
    let checked = vault_standing_for_add(cx, facts, a.history);
    let standing = checked.standing();
    let changed = match let_back_in(facts, a.who) {
        true => roster.add_let_back_in_checked(&mover, standing, a.who, a.history, cx.at),
        false => roster.add_by_checked(&mover, standing, a.who, a.history, cx.at),
    }
    .map_err(|err| map_thread_move(checked, facts, err))?;
    write_thread(facts, &row, &changed, &mover, standing)
}

fn remove_from_thread(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: ThreadMember = args(&remove_from_thread_decl(), cx, input)?;
    let (row, roster) = read_thread(view, cx, a.thread)?;
    let mover = actor(cx, facts)?;
    // The vault standing, in the thread or not, as the fold judges the signed line (`owner_standing`): a line written
    // on another standing (Outside against Roster) would count for nothing.
    let checked = vault_standing(cx, facts);
    let standing = checked.standing();
    let changed = roster
        .remove_by_checked(&mover, standing, a.who, cx.at)
        .map_err(|err| map_thread_move(checked, facts, err))?;
    write_thread(facts, &row, &changed, &mover, standing)
}

fn leave_thread(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let thread: Id = args(&leave_thread_decl(), cx, input)?;
    let (row, roster) = read_thread(view, cx, thread)?;
    let changed = roster.leave(&actor(cx, facts)?, cx.at)?;
    let (batch, acts) = change_of(
        facts,
        changed.as_act(),
        thread_row(Some(&row), &changed.roster),
    );
    Ok(CoreAnswer {
        acts,
        ..answer(&changed.roster.roster(), batch)
    })
}

fn contact_scope_outside_act_place(
    cx: &ActContext,
    existing: Option<&Row>,
    requested: &[Sight],
) -> bool {
    if requested
        .iter()
        .any(|s| inside_act_place(cx, &s.place).is_err())
    {
        return true;
    }
    let Some(row) = existing else {
        return false;
    };
    match ContactScope::from_bytes(&row.body) {
        Ok(scope) => scope
            .sights()
            .iter()
            .any(|s| inside_act_place(cx, &s.place).is_err()),
        Err(_) => true,
    }
}

/// The owner gives a contact its scope; the giver is an Owner as every signed move of Scope's judges one
/// (`owner_standing`: Grant's answer AND a signing key of owner grade), so a device key widens no contact's reach.
fn give_contact_scope(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: ContactSights = args(&give_contact_scope_decl(), cx, input)?;
    let (person, _) = person_of(cx, facts)?;
    let key = RowKey::by_id(TABLE_CONTACT, a.contact);
    let found = view.get(&key);
    if contact_scope_outside_act_place(cx, found.as_ref(), &a.sights)
        && !(facts.folded.rooted
            || matches!(
                facts.grant_basis(),
                core_decls::grant::GrantBasis::Owner { .. }
            ))
    {
        return Err(Refusal::new(
            core_scope::words::NOT_THE_OWNER,
            "giving contact sights outside the judged act place requires vault-wide authority",
        ));
    }
    let checked = owner_standing(cx, facts);
    let is_owner = checked.standing() == VaultStanding::Owner;
    let given = ContactScope::give(
        a.contact,
        a.sights,
        &Giver {
            who: person.0,
            is_owner,
        },
        cx.at,
    )
    .map_err(|r| checked.deny_if_eligible(facts, r))?;
    let batch = put_row(
        found.as_ref(),
        key,
        &TABLE_CONTACT,
        cx.place,
        given.to_bytes(),
    );
    Ok(answer(&given, batch))
}

/// The people of a room or a private thread as the proved actor may see them (`core_pack_api::roster`): Scope's
/// `read_by` judges the reader on the roster's fold. One answer, `None`, for a roster that is not there, one outside
/// the act's place, one the reader may not read and an actor who is no person in the vault now. A thread's id reads
/// the thread's own row, never its room's. It can NOT reach a roster line, a mover, a basis or any other row.
/// The same reads of the store on every path: the room's row and the thread's row are both asked for, whatever the id.
/// What still differs in work is the decode and the fold of a row that was found, which grow with that roster's log:
/// a caller who times its reads can tell that a roster stands at an id it already holds (a fingerprint of the room's
/// making or the thread's start), never who is in it, how many, or since when.
fn read_roster(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let query: ScopeRosterQuery = args(&read_roster_decl(), cx, input)?;
    Ok(read_answer(&roster_seen(cx, view, facts, &query)))
}

fn room_roster_seen(
    cx: &ActContext,
    row: &Row,
    reader: &Id,
    within: &Window,
    facts: &CoreFacts<'_>,
) -> Option<(
    core_rows::scope::Place,
    Option<Vec<core_scope::roster_read::SeenMember>>,
)> {
    let room = RoomRoster::from_bytes(&row.body).ok()?;
    let place = *room.place();
    inside_act_place(cx, &place).ok()?;
    let implicit = core_gate_read::folded::house_room_agents(&place, &facts.folded.people);
    Some((
        place,
        room.read_by_with_implicit(reader, read_standing(facts), within, &implicit),
    ))
}

fn build_scope_roster(
    facts: &CoreFacts<'_>,
    query: &ScopeRosterQuery,
    private_thread: bool,
    seen: Vec<core_scope::roster_read::SeenMember>,
) -> ScopeRoster {
    let people = &facts.folded.people;
    let mut aliases = Vec::new();
    let members = seen
        .into_iter()
        .map(|m| {
            // A person People put out of the vault is in no room now, whatever the roster's own log still says.
            let person = core_people::PersonId(m.who);
            let in_vault = people.is_in(&person);
            let label = if query.labels && in_vault {
                if let Some((shown_label, member_aliases)) = (facts.person_labels_of)(&person) {
                    for alias in member_aliases {
                        aliases.push((m.who, alias));
                    }
                    shown_label
                } else {
                    None
                }
            } else {
                None
            };
            ScopeRosterMember {
                who: m.who,
                agent: people.kind(&person) == Some(core_people::PersonKind::Agent),
                label,
                in_now: m.in_now && in_vault,
                role: m.role.filter(|_| in_vault),
                stretches: m.stretches,
            }
        })
        .collect();
    aliases.sort();
    aliases.dedup();
    ScopeRoster {
        of: query.of,
        private_thread,
        members,
        aliases,
    }
}

/// Intersection of [`PrivateThread::read_by`] across all threads covering one place: admits
/// `reader` only when `reader` is in every thread now, and lists only members seen in every thread.
fn threads_read_by(
    threads: &[PrivateThread],
    reader: &Id,
    within: &Window,
) -> Option<Vec<core_scope::roster_read::SeenMember>> {
    use core_scope::stricter::Meet;
    let first = threads.first()?;
    let mut common = first.read_by(reader, within)?;
    for thread in &threads[1..] {
        let next = thread.read_by(reader, within)?;
        common = common
            .into_iter()
            .filter_map(|a| {
                let b = next.iter().find(|m| m.who == a.who)?;
                let stretches: Vec<Window> = a
                    .stretches
                    .iter()
                    .flat_map(|sa| b.stretches.iter().filter_map(move |sb| sa.meet(sb)))
                    .collect();
                (!stretches.is_empty()).then_some(core_scope::roster_read::SeenMember {
                    who: a.who,
                    in_now: a.in_now && b.in_now,
                    role: None,
                    stretches,
                })
            })
            .collect();
    }
    Some(common)
}

/// When `cx.place` itself holds one or more private threads hanging in room `query.of` (as real
/// `pack-talk` private-thread posts ask `of: room` at `thread_place`), resolves the private
/// thread(s)' roster at `cx.place` without touching `room_key(query.of)` at `room_place`.
/// Returns `None` when `cx.place` holds no thread of `query.of` (fall through to normal lookup);
/// returns `Some(None)` when `cx.place` holds thread(s) of `query.of` and `reader` is outside them
/// (including room members and the Owner) or another thread there is corrupt or foreign.
fn private_threads_of_room_at_place(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    reader: &Id,
    query: &ScopeRosterQuery,
) -> Option<Option<ScopeRoster>> {
    let at_place: Vec<Row> = core_gate_read::judge::thread_rows_at_place(view, &cx.place)
        .into_iter()
        .filter(|(_, row)| row.place == cx.place)
        .map(|(_, row)| row)
        .collect();
    if at_place.is_empty() {
        return None;
    }
    let mut threads = Vec::with_capacity(at_place.len());
    for row in &at_place {
        let Ok(thread) = PrivateThread::from_bytes(&row.body) else {
            return Some(None);
        };
        if *thread.place() != cx.place {
            continue;
        }
        threads.push(thread);
    }
    if threads.is_empty() || !threads.iter().any(|t| t.room() == query.of) {
        return None;
    }
    if threads.iter().any(|t| t.room() != query.of) {
        return Some(None);
    }
    let Some(seen) = threads_read_by(&threads, reader, &query.within) else {
        return Some(None);
    };
    Some(Some(build_scope_roster(facts, query, true, seen)))
}

/// Need ROOM-N3 (Design 12:33 + 14:01): `scope.read_roster` asked from a hearing entry's act.
/// Answers as a heard turn's author (strictly from `row.stamp.who`, never from an argument or row
/// body) is answered NOW, only for the room or private thread of a turn in THIS act's stretch:
/// current standing members with the agent mark — no label, no stretch of history, no role,
/// nothing of who added whom.
fn heard_roster_seen(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    heard_rows: &[core_gate_read::types::HeardRow],
    query: &ScopeRosterQuery,
) -> Option<ScopeRoster> {
    use core_gate_read::types::HeardRoster;
    let people = &facts.folded.people;
    let build_now = |seen: Vec<core_scope::roster_read::SeenMember>, private_thread: bool| {
        let members = seen
            .into_iter()
            .filter_map(|m| {
                let person = core_people::PersonId(m.who);
                let in_vault = people.is_in(&person);
                (m.in_now && in_vault).then(|| ScopeRosterMember {
                    who: m.who,
                    agent: people.kind(&person) == Some(core_people::PersonKind::Agent),
                    label: None,
                    in_now: true,
                    role: None,
                    stretches: Vec::new(),
                })
            })
            .collect();
        ScopeRoster {
            of: query.of,
            private_thread,
            members,
            aliases: Vec::new(),
        }
    };

    // Case 1: query directly names a private thread id belonging to a heard turn in this stretch.
    let thread_writers: Vec<Id> = heard_rows
        .iter()
        .filter_map(|h| match &h.roster {
            HeardRoster::Threads { threads, .. } if threads.contains(&query.of) => Some(h.writer),
            _ => None,
        })
        .collect();
    if !thread_writers.is_empty() {
        let row = view.get(&thread_key(query.of))?;
        let thread = PrivateThread::of_thread(&query.of, &row.body).ok()?;
        if !cx.place.is_inside(thread.place()) {
            return None;
        }
        let seen = thread_writers.into_iter().find_map(|writer| {
            people
                .is_in(&core_people::PersonId(writer))
                .then(|| thread.read_by(&writer, &Window::ALWAYS))
                .flatten()
        })?;
        return Some(build_now(seen, true));
    }

    // Case 2: query names a room id at the exact place of a heard turn of that room covered by
    // private thread(s) (real `pack-talk` private-thread posts, including strict sub-places and
    // nested covering threads at different ancestor places). Never widens to the room's own roster
    // at `room_place` or `vault_place()`.
    let pt_groups: Vec<(&[Id], Id)> = heard_rows
        .iter()
        .filter_map(|h| match &h.roster {
            HeardRoster::Threads {
                room: Some(r),
                threads,
                place,
            } if *r == query.of && *place == cx.place => Some((threads.as_slice(), h.writer)),
            _ => None,
        })
        .collect();
    if !pt_groups.is_empty() {
        for (thread_ids, writer) in pt_groups {
            if !people.is_in(&core_people::PersonId(writer)) {
                continue;
            }
            let mut loaded = Vec::with_capacity(thread_ids.len());
            let mut all_fit = !thread_ids.is_empty();
            for &tid in thread_ids {
                let Some(row) = view.get(&thread_key(tid)) else {
                    all_fit = false;
                    break;
                };
                let Ok(thread) = PrivateThread::of_thread(&tid, &row.body) else {
                    all_fit = false;
                    break;
                };
                if !cx.place.is_inside(thread.place()) {
                    all_fit = false;
                    break;
                }
                loaded.push(thread);
            }
            if all_fit && let Some(seen) = threads_read_by(&loaded, &writer, &Window::ALWAYS) {
                return Some(build_now(seen, true));
            }
        }
        return None;
    }

    // Case 3: query names a room id of a heard room turn (not inside any private thread).
    let room_writers: Vec<Id> = heard_rows
        .iter()
        .filter_map(|h| match &h.roster {
            HeardRoster::Room(r) if *r == query.of => Some(h.writer),
            _ => None,
        })
        .collect();
    if room_writers.is_empty() {
        return None;
    }
    let row = view.get(&room_key(query.of))?;
    let room = RoomRoster::from_bytes(&row.body).ok()?;
    let place = *room.place();
    if !cx.place.is_inside(&place) {
        return None;
    }
    let implicit = core_gate_read::folded::house_room_agents(&place, people);
    let seen = room_writers.into_iter().find_map(|writer| {
        let person = core_people::PersonId(writer);
        if !people.is_in(&person) {
            return None;
        }
        let standing = if core_grant::is_owner(person, &facts.folded.grant, people) {
            VaultStanding::Owner
        } else {
            VaultStanding::Other
        };
        room.read_by_with_implicit(&writer, standing, &Window::ALWAYS, &implicit)
    })?;
    Some(build_now(seen, false))
}

fn roster_seen(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    query: &ScopeRosterQuery,
) -> Option<ScopeRoster> {
    if let Some(heard_rows) = facts.heard_rows {
        return heard_roster_seen(cx, view, facts, heard_rows, query);
    }
    let person = person_of(cx, facts).ok()?.0;
    let reader = person.0;
    if let Some(found) = private_threads_of_room_at_place(cx, view, facts, &reader, query) {
        return found;
    }
    let (private_thread, place, seen) = match (
        view.get(&room_key(query.of)),
        view.get(&thread_key(query.of)),
    ) {
        (Some(row), _) => {
            let (place, seen) = room_roster_seen(cx, &row, &reader, &query.within, facts)?;
            (false, place, seen)
        }
        (None, Some(row)) => {
            let thread = PrivateThread::of_thread(&query.of, &row.body).ok()?;
            (
                true,
                *thread.place(),
                thread.read_by(&reader, &query.within),
            )
        }
        (None, None) => return None,
    };
    inside_act_place(cx, &place).ok()?;
    Some(build_scope_roster(facts, query, private_thread, seen?))
}

fn read_rooms(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let Nothing = args(&read_rooms_decl(), cx, input)?;
    Ok(read_answer(&RoomsSeen(rooms_seen(cx, view, facts))))
}

fn active_disclosure_profile(
    view: &dyn View,
    facts: &CoreFacts<'_>,
) -> core_scope::disclosure::DisclosureProfile {
    use core_scope::disclosure::DisclosureProfile;
    let Ok(in_force) = core_setting::value_in_force(
        view,
        &facts.tables.keys,
        &core_scope::KEY_DISCLOSURE_PROFILE,
        &core_setting::ReadAt::vault(),
    ) else {
        return DisclosureProfile::MeetAllReaders;
    };
    if !matches!(
        in_force.standing,
        core_setting::SlotStanding::Empty | core_setting::SlotStanding::Settled
    ) {
        return DisclosureProfile::MeetAllReaders;
    }
    in_force
        .value
        .as_text()
        .and_then(|t| DisclosureProfile::parse(t).ok())
        .unwrap_or(DisclosureProfile::MeetAllReaders)
}

fn stored_row_level(view: &dyn View, key: &RowKey, row: &Row) -> u8 {
    use core_rows::scope::level;
    match core_memory::word_band::mark_state(view, key) {
        core_memory::word_band::MarkState::Redacted
        | core_memory::word_band::MarkState::Unproved => return level::SEALED,
        core_memory::word_band::MarkState::None
        | core_memory::word_band::MarkState::ManualDelete => {}
    }
    let t = &key.table;
    if core_memory::shapes::is_content_table(t)
        || core_memory::keys::row_of_side_key(key).is_some()
        || t.is_under(&core_memory::index::INDEX_PREFIX)
    {
        return core_memory::shapes::level_of(view, key, row)
            .filter(|&b| core_memory::word_band::is_valid_band(b))
            .unwrap_or(level::SEALED);
    }
    if let Some(band) = core_rows::conversation::stamped_level(t, &row.body) {
        return if core_memory::word_band::is_valid_band(band) {
            band
        } else {
            level::SEALED
        };
    }
    if *t == TABLE_RELEASE {
        return row
            .read::<core_scope::placement::ReleaseRecord>()
            .map(|r| r.target_band)
            .filter(|&b| core_memory::word_band::is_valid_band(b))
            .unwrap_or(level::SEALED);
    }
    match core_memory::word_band::plain_band_of(view, key, row) {
        core_memory::word_band::PlainBand::Stamped(b)
            if core_memory::word_band::is_valid_band(b) =>
        {
            b
        }
        core_memory::word_band::PlainBand::Unstamped => level::UNSTAMPED,
        _ => level::SEALED,
    }
}

fn sink_present_readers(
    view: &dyn View,
    sink: &core_rows::scope::Place,
    act_place: &core_rows::scope::Place,
    caller_person: Id,
    caller_scope: &core_rows::scope::ScopeValue,
    at: Moment,
    facts: &CoreFacts<'_>,
) -> Vec<core_scope::disclosure::PresentReader> {
    use core_scope::disclosure::{PresentReader, ReaderClass};
    use std::collections::BTreeMap;

    let mut by_reader: BTreeMap<Id, Vec<Sight>> = BTreeMap::new();
    let is_out = |who: Id| {
        facts.folded.people.standing(&core_people::PersonId(who))
            == Some(core_people::Standing::Out)
    };

    for (_, row) in view.scan(&TABLE_ROOM, b"") {
        let Ok(room) = RoomRoster::from_bytes(&row.body) else {
            continue;
        };
        if !sink.is_inside(room.place()) {
            continue;
        }
        let implicit =
            core_gate_read::folded::house_room_agents(room.place(), &facts.folded.people);
        for member in &room.roster_with_implicit(&implicit).members {
            if !member.window.contains(at) || is_out(member.who) {
                continue;
            }
            let sights = room.sights_of_with_implicit(&member.who, implicit.contains(&member.who));
            by_reader.entry(member.who).or_default().extend(sights);
        }
    }

    // A release names a place, not a thread. Keep every present reader in every
    // covering thread, intersecting their thread sights across ALL vault threads so
    // narrower subplace and cross-axis overlapping threads cannot be bypassed.
    let all_threads: Vec<_> = view
        .scan(&TABLE_THREAD, b"")
        .into_iter()
        .filter_map(|(key, row)| PrivateThread::of_thread(&Id::from_stored(&key)?, &row.body).ok())
        .collect();
    let mut present = std::collections::BTreeSet::new();
    for thread in all_threads
        .iter()
        .filter(|thread| sink.is_inside(thread.place()))
    {
        for member in thread.roster().members {
            if member.window.contains(at) && !is_out(member.who) {
                present.insert(member.who);
            }
        }
    }
    for who in present {
        by_reader
            .entry(who)
            .or_default()
            .extend(core_scope::thread::sights_of_every_thread(
                &all_threads,
                &who,
            ));
    }

    for project in core_project::read::links(view).keys() {
        let (Some(f), Some(roster)) = (
            core_project::read_in_force(view, *project),
            core_project::roster(view, *project),
        ) else {
            continue;
        };
        if !sink.is_inside(&f.place) {
            continue;
        }
        for member in &roster.members {
            if !member.window.contains(at) || is_out(member.who) {
                continue;
            }
            by_reader.entry(member.who).or_default().push(Sight {
                place: f.place,
                window: member.window,
                floor: core_rows::scope::level::RESTRICTED,
            });
        }
    }

    let mut worlds = vec![sink.world];
    if act_place.world != sink.world {
        worlds.push(act_place.world);
    }
    by_reader
        .into_iter()
        .map(|(who, sights)| {
            let member_is_owner = core_grant::is_owner(
                core_people::PersonId(who),
                &facts.folded.grant,
                &facts.folded.people,
            );
            let scope = if member_is_owner {
                if who == caller_person {
                    caller_scope.clone()
                } else {
                    core_scope::reader::reader_scope(
                        who,
                        at,
                        core_scope::reader::Proved::Owner { worlds: &worlds },
                    )
                }
            } else {
                core_rows::scope::ScopeValue {
                    reader: who,
                    at,
                    sights,
                }
            };
            PresentReader {
                scope,
                class: ReaderClass::Present,
                is_owner: member_is_owner,
            }
        })
        .collect()
}

fn release(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    use core_scope::placement::{Placement, ReleaseAuthority, ReleaseRecord, SourceDependency};

    let req: ReleaseInput = args(&release_decl(), cx, input)?;
    let (person, _kind) = person_of(cx, facts)?;
    if !req.sink.is_inside(&cx.place) {
        return Err(Refusal::new(
            core_scope::words::RELEASE_UNAUTHORIZED,
            "release target sink sits outside the judged act place",
        ));
    }

    let is_owner = matches!(
        facts.grant_basis,
        core_decls::grant::GrantBasis::Owner { .. }
    );
    let profile = active_disclosure_profile(view, facts);

    // Verify EVERY declared source against the store: never trust caller-fabricated place/written/band.
    let on_roster = |of: Id, who: Id, written: Moment| {
        let room_bytes = view.get(&room_key(of)).map(|r| r.body);
        let thread_bytes = view.get(&thread_key(of)).map(|r| r.body);
        core_scope::row_readers::member_now_or_at(
            of,
            room_bytes.as_deref(),
            thread_bytes.as_deref(),
            who,
            written,
        )
    };
    let source_denied = || {
        Refusal::new(
            core_scope::words::RELEASE_UNAUTHORIZED,
            "declared source is not authorized for release",
        )
    };
    let mut verified_sources = Vec::with_capacity(req.sources.len());
    for src in &req.sources {
        let Some(row) = view.get(&src.source_key) else {
            return Err(source_denied());
        };
        if core_memory::word_band::mark_state(view, &src.source_key)
            != core_memory::word_band::MarkState::None
            || view
                .get(&core_memory::marks::archive_key_of(&src.source_key))
                .is_some()
        {
            return Err(source_denied());
        }
        let mut effective_level = stored_row_level(view, &src.source_key, &row);
        let lineage = core_memory::lineage_held(view, &src.source_key);
        match &lineage {
            core_memory::Held::Unreadable => return Err(source_denied()),
            core_memory::Held::Ground => {}
            core_memory::Held::Lineage(lin) => {
                if lin.sealed.is_some() {
                    effective_level = core_rows::scope::level::SEALED;
                }
                for (anc_key, mark) in &lin.sources {
                    if core_memory::word_band::mark_state(view, anc_key)
                        != core_memory::word_band::MarkState::None
                    {
                        return Err(source_denied());
                    }
                    let core_memory::SourceMark::Seen {
                        place: anc_place,
                        written: anc_written,
                        level: anc_level,
                    } = mark
                    else {
                        return Err(source_denied());
                    };
                    if !core_memory::word_band::is_valid_band(*anc_level)
                        || !cx.scope.admits(anc_place, *anc_written, *anc_level)
                    {
                        return Err(source_denied());
                    }
                    effective_level = effective_level.max(*anc_level);
                }
            }
        }
        let row_written = row.stamp.when;
        let store_placement = Placement {
            place: row.place,
            band: effective_level,
        };
        if !cx.scope.admits(&row.place, row_written, effective_level) {
            return Err(source_denied());
        }
        if !is_owner {
            if !core_scope::row_readers::field_admits(
                &cx.scope,
                Some(person.0),
                row.readers.as_ref(),
                core_scope::row_readers::HeldAt {
                    place: row.place,
                    written: row_written,
                },
                &on_roster,
            ) {
                return Err(source_denied());
            }
            if let Some(holders) = core_memory::holders_of(view, &src.source_key)
                && !holders.names_person(person.0)
            {
                return Err(source_denied());
            }
            if core_memory::kept_readers::names_kept(&src.source_key, &lineage)
                && !core_memory::kept_readers::roster_admits_row(view, &cx.scope, &src.source_key)
            {
                return Err(source_denied());
            }
        }
        if src.placement != store_placement || src.written != row_written {
            return Err(source_denied());
        }
        verified_sources.push(SourceDependency {
            source_key: src.source_key.clone(),
            source_id: src.source_id,
            content_hash: src.content_hash,
            placement: store_placement,
            written: row_written,
        });
    }

    let present_readers = sink_present_readers(
        view, &req.sink, &cx.place, person.0, &cx.scope, cx.at, facts,
    );

    let authority = match facts.grant_basis {
        core_decls::grant::GrantBasis::Owner { .. } => ReleaseAuthority::Owner,
        core_decls::grant::GrantBasis::Explicit { .. }
        | core_decls::grant::GrantBasis::Once { .. } => ReleaseAuthority::Explicit,
        core_decls::grant::GrantBasis::Role { .. }
        | core_decls::grant::GrantBasis::LegacyOpening { .. }
        | core_decls::grant::GrantBasis::None => ReleaseAuthority::None,
    };

    let decision = core_scope::placement::judge_release(
        &verified_sources,
        &req.derivative,
        req.sink,
        req.preview,
        &cx.scope,
        &present_readers,
        profile,
        authority,
    )?;

    let batch = if req.preview {
        Batch::new()
    } else {
        let key = RowKey::by_id(TABLE_RELEASE, decision.derivative_id);
        let existing = view.get(&key);
        let record = ReleaseRecord {
            derivative_id: decision.derivative_id,
            content_hash: req.derivative.content_hash,
            bound_digest: decision.bound_digest,
            sink: decision.sink,
            target_band: decision.target_band,
            sources: verified_sources,
            disclosure_profile: decision.disclosure_profile,
            presence_notice: decision.presence_notice,
        };
        let body = postcard::to_allocvec(&record).expect("release record encodes");
        put_row(existing.as_ref(), key, &TABLE_RELEASE, decision.sink, body)
    };

    let out = ReleaseOutput {
        preview: decision.preview,
        permitted: decision.permitted,
        published: decision.published,
        sink: decision.sink,
        target_band: decision.target_band,
        derivative_id: decision.derivative_id,
        bound_digest: decision.bound_digest,
        source_count: decision.source_count,
        disclosure_profile: decision.disclosure_profile,
        presence_notice: decision.presence_notice,
    };
    Ok(answer(&out, batch))
}

/// List exactly the rooms for which `roster_seen` would give this reader a roster. Once a room in
/// the list has a stored status every room there says its own, and one never archived is active;
/// until then the list is what it was before rooms had a status, byte for byte.
fn rooms_seen(cx: &ActContext, view: &dyn View, facts: &CoreFacts<'_>) -> Vec<RoomEntry> {
    let Ok((person, _)) = person_of(cx, facts) else {
        return Vec::new();
    };
    let reader = person.0;
    let standing = read_standing(facts);
    let rooms = view
        .scan(&TABLE_ROOM, b"")
        .into_iter()
        .filter_map(|(_, row)| RoomRoster::from_bytes(&row.body).ok());
    let mut out = Vec::new();
    for room in rooms {
        let implicit =
            core_gate_read::folded::house_room_agents(room.place(), &facts.folded.people);
        if inside_act_place(cx, room.place()).is_ok()
            && room
                .read_by_with_implicit(&reader, standing, &Window::ALWAYS, &implicit)
                .is_some()
        {
            let base = ScopeRoom {
                room: room.room(),
                place: *room.place(),
                in_now: room.state_of_with_implicit(&reader, implicit.contains(&reader))
                    == RoomState::In,
            };
            let description = description::read(view, base.room);
            out.push(RoomEntry::new(base, description, room.status()));
        }
    }
    out.sort_by_key(|r| r.room);
    if out.iter().any(|r| r.status.is_some()) {
        for entry in &mut out {
            entry.status.get_or_insert(RoomStatus::Active);
        }
    }
    out
}

/// Pure pre-judgement power selector for the 11 Scope act-power verbs, sharing Scope's exact
/// argument decoding and room/thread row checks without writing or mutating anything.
pub fn select_scope_power(
    verb: &Name,
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<core_pack_api::PowerRequirement, Refusal> {
    use core_pack_api::PowerRequirement;
    if *verb == RELEASE {
        let _: ReleaseInput = args(&release_decl(), cx, input)?;
        return Ok(PowerRequirement::optional_act_power());
    }
    if *verb == READ_ROSTER {
        let _: ScopeRosterQuery = args(&read_roster_decl(), cx, input)?;
        return Ok(PowerRequirement::optional_act_power());
    }
    if *verb == READ_ROOMS {
        let Nothing = args(&read_rooms_decl(), cx, input)?;
        return Ok(PowerRequirement::optional_act_power());
    }
    if *verb == LINK_ROOM_PROJECT {
        let pair: LinkRoomProject = args(&link_room_project_decl(), cx, input)?;
        if !facts.folded.rooted || actor(cx, facts)?.kind != ActorKind::Human {
            return Err(Refusal::new(
                core_scope::words::NOT_THE_OWNER,
                "a room is linked only in a rooted vault, by a person (not an agent) who holds scope.power.link_room_project: every Owner, or anyone an Owner gave it to",
            ));
        }
        let mut bound = Vec::new();
        if let Some(row) = view.get(&room_key(pair.room)) {
            bound.push((room_key(pair.room), row.version()));
        }
        return Ok(PowerRequirement::act_power_bound(bound));
    }
    if *verb == GIVE_CONTACT_SCOPE {
        let a: ContactSights = args(&give_contact_scope_decl(), cx, input)?;
        let _ = person_of(cx, facts)?;
        let key = RowKey::by_id(TABLE_CONTACT, a.contact);
        let found = view.get(&key);
        let mut bound = Vec::new();
        if let Some(ref row) = found {
            bound.push((key, row.version()));
        }
        if contact_scope_outside_act_place(cx, found.as_ref(), &a.sights) {
            return Ok(PowerRequirement::act_power_at(
                core_decls::grant::Reach::Vault,
                bound,
            ));
        }
        return Ok(PowerRequirement::act_power_bound(bound));
    }
    if *verb == ADD_TO_ROOM {
        let a: RoomAdd = args(&add_to_room_decl(), cx, input)?;
        let (row, roster) = read_room(view, cx, a.room)?;
        let mover = actor(cx, facts)?;
        let bound = vec![(room_key(a.room), row.version())];
        let res = match let_back_in(facts, a.who) {
            true => roster.add_let_back_in_checked(
                &mover,
                VaultStanding::Other,
                a.who,
                a.history,
                a.role,
                cx.at,
            ),
            false => roster.add_by_checked(
                &mover,
                VaultStanding::Other,
                a.who,
                a.history,
                a.role,
                cx.at,
            ),
        };
        return match res {
            Ok(_) => Ok(PowerRequirement::ordinary_bound(bound)),
            Err(core_scope::room::RoomMoveRefusal::Authority(_)) => {
                Ok(PowerRequirement::act_power_bound(bound))
            }
            Err(core_scope::room::RoomMoveRefusal::Other(r)) => Err(r),
        };
    }
    if *verb == SET_ROOM_ROLE {
        let a: RoomRole = args(&set_room_role_decl(), cx, input)?;
        let (row, roster) = read_room(view, cx, a.room)?;
        let mover = actor(cx, facts)?;
        let bound = vec![(room_key(a.room), row.version())];
        return match roster.set_role_by_checked(&mover, VaultStanding::Other, a.who, a.role, cx.at)
        {
            Ok(_) => Ok(PowerRequirement::ordinary_bound(bound)),
            Err(core_scope::room::RoomMoveRefusal::Authority(_)) => {
                Ok(PowerRequirement::act_power_bound(bound))
            }
            Err(core_scope::room::RoomMoveRefusal::Other(r)) => Err(r),
        };
    }
    if *verb == REMOVE_FROM_ROOM {
        let a: RoomMember = args(&remove_from_room_decl(), cx, input)?;
        let (row, roster) = read_room(view, cx, a.room)?;
        let mover = actor(cx, facts)?;
        let bound = vec![(room_key(a.room), row.version())];
        let implicit = core_gate_read::folded::is_house_room_agent(
            roster.place(),
            a.who,
            &facts.folded.people,
        );
        return match roster.remove_by_checked_with_implicit(
            &mover,
            VaultStanding::Other,
            a.who,
            implicit,
            cx.at,
        ) {
            Ok(_) => Ok(PowerRequirement::ordinary_bound(bound)),
            Err(core_scope::room::RoomMoveRefusal::Authority(_)) => {
                Ok(PowerRequirement::act_power_bound(bound))
            }
            Err(core_scope::room::RoomMoveRefusal::Other(r)) => Err(r),
        };
    }
    if *verb == START_THREAD {
        let room: Id = args(&start_thread_decl(), cx, input)?;
        let starter = actor(cx, facts)?;
        let key = room_key(room);
        let row = view.get(&key).ok_or_else(|| no_roster("room"))?;
        let room_roster = RoomRoster::from_bytes(&row.body)?;
        let bound = vec![(key, row.version())];
        let implicit = core_gate_read::folded::is_house_room_agent(
            room_roster.place(),
            starter.who,
            &facts.folded.people,
        );
        if room_roster.state_of_with_implicit(&starter.who, implicit) == RoomState::In {
            return Ok(PowerRequirement::ordinary_bound(bound));
        }
        return Ok(PowerRequirement::act_power_at(
            core_decls::grant::Reach::At(*room_roster.place()),
            bound,
        ));
    }
    if *verb == ADD_TO_THREAD {
        let a: ThreadAdd = args(&add_to_thread_decl(), cx, input)?;
        let (row, roster) = read_thread(view, cx, a.thread)?;
        let mover = actor(cx, facts)?;
        let bound = vec![(thread_key(a.thread), row.version())];
        let base_standing = if a.history == History::FromNow && is_vault_admin(cx, facts) {
            VaultStanding::Admin
        } else {
            VaultStanding::Other
        };
        let res = match let_back_in(facts, a.who) {
            true => roster.add_let_back_in_checked(&mover, base_standing, a.who, a.history, cx.at),
            false => roster.add_by_checked(&mover, base_standing, a.who, a.history, cx.at),
        };
        return match res {
            Ok(_) => Ok(PowerRequirement::ordinary_bound(bound)),
            Err(core_scope::thread::ThreadMoveRefusal::Authority(_)) => {
                Ok(PowerRequirement::act_power_bound(bound))
            }
            Err(core_scope::thread::ThreadMoveRefusal::Other(r)) => Err(r),
        };
    }
    if *verb == REMOVE_FROM_THREAD {
        let a: ThreadMember = args(&remove_from_thread_decl(), cx, input)?;
        let (row, roster) = read_thread(view, cx, a.thread)?;
        let mover = actor(cx, facts)?;
        let bound = vec![(thread_key(a.thread), row.version())];
        return match roster.remove_by_checked(&mover, VaultStanding::Other, a.who, cx.at) {
            Ok(_) => Ok(PowerRequirement::ordinary_bound(bound)),
            Err(core_scope::thread::ThreadMoveRefusal::Authority(_)) => {
                Ok(PowerRequirement::act_power_bound(bound))
            }
            Err(core_scope::thread::ThreadMoveRefusal::Other(r)) => Err(r),
        };
    }
    Ok(PowerRequirement::act_power())
}

#[cfg(test)]
mod tests {
    use super::super::testing::{Bench, id, output, world};
    use super::*;
    use core_people::PersonKind;
    use core_rows::scope::{Axis, Place, Window};
    use core_scope::ScopeValueRules;

    fn roster_of(answer: &CoreAnswer) -> Roster {
        match output(answer) {
            ThreadSeen::Roster(roster) => roster,
            outside => panic!("a mover in the thread is answered its roster, not {outside:?}"),
        }
    }

    fn room_place() -> Place {
        Place {
            relationship: Axis::One(id("kitchen talk")),
            ..world()
        }
    }

    fn stored_room(b: &Bench, room: Id) -> RoomRoster {
        RoomRoster::from_bytes(&b.view().get(&room_key(room)).expect("the room's row").body)
            .expect("the row reads")
    }

    #[test]
    fn a_room_is_made_and_its_roster_moves_by_scopes_rules() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let dreamer = b.person("dreamer", PersonKind::Agent);
        let bob = b.person("bob", PersonKind::Human);
        let room: Id = output(&b.call(&MAKE_ROOM, ana, room_place(), &Nothing).unwrap());
        assert_eq!(
            room,
            RoomRoster::id_of(&room_place(), &RoomRoles::shipped(), &ana.id, b.now()),
            "the room's id is the fingerprint of its making"
        );
        assert_eq!(
            stored_room(&b, room).roster().members.len(),
            1,
            "the maker is its first member"
        );
        assert_eq!(b.view().get(&room_key(room)).unwrap().place, room_place());

        let add = RoomAdd {
            room,
            who: dreamer.id,
            history: History::FromNow,
            role: None,
        };
        let roster: Roster = output(&b.call(&ADD_TO_ROOM, ana, room_place(), &add).unwrap());
        assert!(roster.member(&dreamer.id).is_some());
        assert_eq!(
            stored_room(&b, room).roster(),
            roster,
            "the row holds the roster the answer shows"
        );

        let role = RoomRole {
            room,
            who: dreamer.id,
            role: core_scope::roles::ADMIN,
        };
        b.call(&SET_ROOM_ROLE, ana, room_place(), &role).unwrap();
        assert_eq!(
            stored_room(&b, room).role_of(&dreamer.id),
            Some(core_scope::roles::ADMIN)
        );

        let add_bob = RoomAdd {
            room,
            who: bob.id,
            history: History::Full,
            role: None,
        };
        b.call(&ADD_TO_ROOM, dreamer, room_place(), &add_bob)
            .unwrap();
        b.call(
            &REMOVE_FROM_ROOM,
            ana,
            room_place(),
            &RoomMember { room, who: bob.id },
        )
        .unwrap();
        assert_eq!(stored_room(&b, room).state_of(&bob.id), RoomState::Out);
        b.call(&LEAVE_ROOM, dreamer, room_place(), &room).unwrap();
        assert_eq!(stored_room(&b, room).state_of(&dreamer.id), RoomState::Out);
    }

    #[test]
    fn a_private_thread_is_started_in_a_room_and_its_audience_moves() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let bob = b.person("bob", PersonKind::Human);
        let cat = b.person("cat", PersonKind::Human);
        let room: Id = output(&b.call(&MAKE_ROOM, ana, room_place(), &Nothing).unwrap());
        // A place inside the room's would show the thread to the room: Scope's checked start refuses it.
        let inside_the_room = Place {
            facet: Axis::One(id("a private word")),
            ..room_place()
        };
        assert_eq!(
            b.call(&START_THREAD, ana, inside_the_room, &room)
                .unwrap_err()
                .word,
            core_scope::words::THREAD_PLACE_IN_ROOM
        );
        let thread_place = Place {
            relationship: Axis::One(id("a private word")),
            ..world()
        };
        assert_eq!(
            b.call(&START_THREAD, bob, thread_place, &room)
                .unwrap_err()
                .word,
            core_scope::words::NOT_A_MEMBER
        );
        let thread: Id = output(&b.call(&START_THREAD, ana, thread_place, &room).unwrap());
        assert_eq!(
            thread,
            PrivateThread::id_of(&room, &thread_place, &ana.id, b.now()),
            "the thread's id is the fingerprint of its start"
        );
        let roster = roster_of(
            &b.call(
                &ADD_TO_THREAD,
                ana,
                thread_place,
                &ThreadAdd {
                    thread,
                    who: bob.id,
                    history: History::FromNow,
                },
            )
            .unwrap(),
        );
        assert!(roster.member(&bob.id).is_some());
        // Anyone in the thread adds people, the starter or not; someone outside it with no standing in the vault does not.
        let by_an_outsider = ThreadAdd {
            thread,
            who: cat.id,
            history: History::FromNow,
        };
        assert_eq!(
            b.call(&ADD_TO_THREAD, cat, thread_place, &by_an_outsider)
                .unwrap_err()
                .word,
            core_scope::words::NOT_A_MEMBER
        );
        let by_a_member = ThreadAdd {
            thread,
            who: cat.id,
            history: History::Full,
        };
        let roster = roster_of(
            &b.call(&ADD_TO_THREAD, bob, thread_place, &by_a_member)
                .unwrap(),
        );
        assert!(
            roster.member(&cat.id).is_some(),
            "the member is not the starter"
        );
        b.call(&LEAVE_THREAD, bob, thread_place, &thread).unwrap();
        // Someone who left is outside again: they change the thread's people no more.
        let after_leaving = b.call(
            &REMOVE_FROM_THREAD,
            bob,
            thread_place,
            &ThreadMember {
                thread,
                who: cat.id,
            },
        );
        assert_eq!(
            after_leaving.unwrap_err().word,
            core_scope::words::NOT_A_MEMBER
        );
        let roster = roster_of(
            &b.call(
                &REMOVE_FROM_THREAD,
                ana,
                thread_place,
                &ThreadMember {
                    thread,
                    who: cat.id,
                },
            )
            .unwrap(),
        );
        assert_eq!(
            roster.members.iter().map(|m| m.who).collect::<Vec<_>>(),
            vec![ana.id]
        );
        let stored =
            PrivateThread::from_bytes(&b.view().get(&thread_key(thread)).unwrap().body).unwrap();
        assert_eq!(stored.roster(), roster);
        assert_eq!(stored.room(), room);
    }

    /// In a rooted vault a roster's change leaves the body as Scope's signed act, which the Gate's
    /// commit signs and the fold writes out; the body writes no row beside it.
    #[test]
    fn in_a_rooted_vault_a_rosters_change_is_one_draft_of_scopes_kind_and_no_row() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let bob = b.person("bob", PersonKind::Human);
        let room: Id = output(&b.call(&MAKE_ROOM, ana, room_place(), &Nothing).unwrap());
        b.folded.rooted = true;
        let kinds = |a: &CoreAnswer| a.acts.iter().map(|d| d.kind.clone()).collect::<Vec<_>>();
        let made = b
            .call(
                &MAKE_ROOM,
                ana,
                Place {
                    relationship: Axis::One(id("another room")),
                    ..world()
                },
                &Nothing,
            )
            .unwrap();
        assert!(made.batch.is_empty());
        assert_eq!(kinds(&made), vec![core_scope::acts::ACT_ROOM_MADE]);
        let added = b
            .call(
                &ADD_TO_ROOM,
                ana,
                room_place(),
                &RoomAdd {
                    room,
                    who: bob.id,
                    history: History::Full,
                    role: None,
                },
            )
            .unwrap();
        assert!(added.batch.is_empty());
        assert_eq!(kinds(&added), vec![core_scope::acts::ACT_ROOM_LINE]);
        let started = b
            .call(
                &START_THREAD,
                ana,
                Place {
                    relationship: Axis::One(id("a private word")),
                    ..world()
                },
                &room,
            )
            .unwrap();
        assert!(started.batch.is_empty());
        assert_eq!(kinds(&started), vec![core_scope::acts::ACT_THREAD_STARTED]);
    }

    #[test]
    fn only_the_owner_gives_a_contact_its_scope() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let dreamer = b.person("dreamer", PersonKind::Agent);
        b.owner(ana);
        let sights = ContactSights {
            contact: id("hana"),
            sights: vec![Sight {
                place: room_place(),
                window: Window::ALWAYS,
                floor: 1,
            }],
        };
        assert_eq!(
            b.call(&GIVE_CONTACT_SCOPE, dreamer, world(), &sights)
                .unwrap_err()
                .word,
            core_scope::words::NOT_THE_OWNER
        );
        let given: ContactScope =
            output(&b.call(&GIVE_CONTACT_SCOPE, ana, world(), &sights).unwrap());
        let stored = ContactScope::from_bytes(
            &b.view()
                .get(&RowKey::by_id(TABLE_CONTACT, id("hana")))
                .unwrap()
                .body,
        )
        .unwrap();
        assert_eq!(stored, given);
        let value =
            core_scope::contact::contact_scope_value(id("hana"), Some(&stored), b.now(), &[]);
        assert!(value.admits(&room_place(), b.now(), 1));
    }

    #[test]
    fn the_same_act_makes_the_same_room_once() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let room: Id = output(&b.call(&MAKE_ROOM, ana, room_place(), &Nothing).unwrap());
        assert_eq!(kinds().len(), 4);
        assert!(
            kinds().iter().all(|k| k.travels()),
            "Scope's rows travel: their logs merge"
        );
        // A different act makes a different room: at another place, as a place holds one room (q43).
        assert_eq!(
            b.call(&MAKE_ROOM, ana, room_place(), &Nothing)
                .unwrap_err()
                .word,
            core_scope::words::PLACE_HAS_A_ROOM
        );
        let other: Id = output(&b.call(&MAKE_ROOM, ana, world(), &Nothing).unwrap());
        assert_ne!(room, other);
    }

    /// The door before a world widens (card T15, Check-in's rule for an add of someone else): an agent's add that
    /// shows the newcomer the earlier history reaches the widening of a world, in a room and in a thread, so the
    /// door holds it for an ask; an agent's add from now on and a person's add with the history reach nothing more.
    #[test]
    fn an_agents_add_with_the_earlier_history_reaches_the_widening_of_a_world() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let dreamer = b.person("dreamer", PersonKind::Agent);
        let bob = b.person("bob", PersonKind::Human);
        let to_room = |history| RoomAdd {
            room: id("a room"),
            who: bob.id,
            history,
            role: None,
        };
        let to_thread = |history| ThreadAdd {
            thread: id("a thread"),
            who: bob.id,
            history,
        };
        assert_eq!(
            b.reaches(&ADD_TO_ROOM, dreamer, room_place(), &to_room(History::Full)),
            vec![guarded::WORLD_WIDENING]
        );
        assert_eq!(
            b.reaches(
                &ADD_TO_THREAD,
                dreamer,
                room_place(),
                &to_thread(History::Full)
            ),
            vec![guarded::WORLD_WIDENING]
        );
        assert!(
            b.reaches(
                &ADD_TO_ROOM,
                dreamer,
                room_place(),
                &to_room(History::FromNow)
            )
            .is_empty(),
            "from now on"
        );
        assert!(
            b.reaches(&ADD_TO_ROOM, ana, room_place(), &to_room(History::Full))
                .is_empty(),
            "a person's add"
        );
        assert!(
            b.reaches(&ADD_TO_THREAD, ana, room_place(), &to_thread(History::Full))
                .is_empty(),
            "a person's add"
        );
    }

    #[test]
    fn hearing_entry_read_roster_answers_standing_members_only_and_none_outside_stretch() {
        use core_decls::grant::Holder;
        use core_gate_read::types::{HeardRoster, HeardRow};
        use core_pack_api::ActInput;
        use core_rows::conversation::TABLE_TURN;

        let mut b = Bench::new();
        let owner = b.person("owner", PersonKind::Human);
        b.owner(owner);
        let ana = b.person("ana", PersonKind::Human);
        let bob = b.person("bob", PersonKind::Human);
        let dreamer = b.person("dreamer", PersonKind::Agent);
        let outsider = b.person("outsider", PersonKind::Human);
        // Give ana and dreamer real labels in People's table so we prove labels stay `None`.
        for (who, label) in [(ana, "Ana"), (dreamer, "Dreamer")] {
            let row = core_people::person::PersonRow {
                person: who.as_person().unwrap(),
                kind: if who == dreamer {
                    PersonKind::Agent
                } else {
                    PersonKind::Human
                },
                standing: core_people::Standing::In,
                label: label.to_string(),
                first: false,
                face: None,
            };
            let draft = core_people::person::person_draft(&row, world());
            b.apply(owner.id, Batch::new().put(draft)).unwrap();
        }
        let room1: Id = output(&b.call(&MAKE_ROOM, ana, room_place(), &Nothing).unwrap());
        let room2_place = Place {
            relationship: Axis::One(id("other room")),
            ..world()
        };
        let room2: Id = output(&b.call(&MAKE_ROOM, owner, room2_place, &Nothing).unwrap());
        let add_bob = RoomAdd {
            room: room1,
            who: bob.id,
            history: History::Full,
            role: None,
        };
        b.call(&ADD_TO_ROOM, ana, room_place(), &add_bob).unwrap();
        let add_dreamer = RoomAdd {
            room: room1,
            who: dreamer.id,
            history: History::FromNow,
            role: None,
        };
        b.call(&ADD_TO_ROOM, ana, room_place(), &add_dreamer)
            .unwrap();
        // Bob leaves room1 before the entry runs.
        b.call(&LEAVE_ROOM, bob, room_place(), &room1).unwrap();

        let thread_place = Place {
            relationship: Axis::One(id("private word")),
            ..world()
        };
        let thread: Id = output(&b.call(&START_THREAD, ana, thread_place, &room1).unwrap());
        let add_pt = ThreadAdd {
            thread,
            who: dreamer.id,
            history: History::Full,
        };
        b.call(&ADD_TO_THREAD, ana, thread_place, &add_pt).unwrap();

        let pack_actor = Holder::pack(id("room"));
        let ask_heard = |b: &Bench,
                         place: Place,
                         query: ScopeRosterQuery,
                         heard: Option<&[HeardRow]>|
         -> Option<ScopeRoster> {
            let settings = [(core_grant::KEY_ROLE_TABLE, core_grant::default_role_table())]
                .into_iter()
                .collect();
            let cx = ActContext {
                actor: pack_actor,
                for_whom: pack_actor,
                place,
                settings,
                at: b.now(),
                act: id("heard act"),
                scope: core_rows::scope::ScopeValue::nothing(pack_actor.id, b.now()),
            };
            let input = ActInput {
                args: postcard::to_allocvec(&query).unwrap(),
                ..ActInput::default()
            }
            .encode();
            let facts = CoreFacts {
                heard_rows: heard,
                ..b.facts()
            };
            let ans = read_roster(&cx, &b.view(), &input, &facts).expect("read_roster succeeds");
            output(&ans)
        };
        let now = b.now();
        let heard_row = |writer: Id, roster: HeardRoster| HeardRow {
            key: RowKey::by_id(TABLE_TURN, id("turn")),
            basis: id("basis"),
            writer,
            writer_reader: core_gate_read::view::Reader::Value(
                core_rows::scope::ScopeValue::nothing(writer, now),
            ),
            roster,
        };

        // 1. Non-entry pack act (`heard_rows: None`): answers None.
        let q_room1 = ScopeRosterQuery {
            of: room1,
            within: Window::ALWAYS,
            labels: true,
        };
        assert_eq!(ask_heard(&b, room_place(), q_room1, None), None);

        // 2. Hearing entry with ana's turn in room1: standing members only (ana human, dreamer agent),
        // bob (who left) excluded, no label even with labels:true, no role, no stretches!
        let stretch_room1 = [heard_row(ana.id, HeardRoster::Room(room1))];
        let seen =
            ask_heard(&b, room_place(), q_room1, Some(&stretch_room1)).expect("room1 roster");
        assert!(!seen.private_thread);
        let summary: Vec<(Id, bool, bool)> = seen
            .members
            .iter()
            .map(|m| (m.who, m.agent, m.in_now))
            .collect();
        let mut expected = vec![(ana.id, false, true), (dreamer.id, true, true)];
        expected.sort_by_key(|(who, _, _)| *who);
        assert_eq!(summary, expected);
        assert!(
            seen.members
                .iter()
                .all(|m| m.label.is_none() && m.role.is_none() && m.stretches.is_empty())
        );

        // 3. Room not in stretch (room2) answers None.
        let q_room2 = ScopeRosterQuery {
            of: room2,
            within: Window::ALWAYS,
            labels: false,
        };
        assert_eq!(ask_heard(&b, world(), q_room2, Some(&stretch_room1)), None);

        // 4. Turn whose author left room1 (bob) answers None.
        let stretch_bob_left = [heard_row(bob.id, HeardRoster::Room(room1))];
        assert_eq!(
            ask_heard(&b, room_place(), q_room1, Some(&stretch_bob_left)),
            None
        );

        // 5. Private-thread turn by ana: querying `of: room1` at `thread_place` or `of: thread` gives
        // thread's standing members ONLY (private_thread: true); querying `of: room1` at `room_place`
        // or `world()` gives None (cannot widen from a private-thread turn to the room roster!).
        let pt_roster = HeardRoster::Threads {
            room: Some(room1),
            threads: vec![thread],
            place: thread_place,
        };
        let stretch_pt = [heard_row(ana.id, pt_roster.clone())];
        let pt_via_room = ask_heard(&b, thread_place, q_room1, Some(&stretch_pt))
            .expect("thread via room at thread_place");
        assert!(pt_via_room.private_thread);
        assert_eq!(pt_via_room.members.len(), 2);
        assert!(
            pt_via_room
                .members
                .iter()
                .all(|m| m.label.is_none() && m.role.is_none() && m.stretches.is_empty())
        );
        let q_thread = ScopeRosterQuery {
            of: thread,
            within: Window::ALWAYS,
            labels: true,
        };
        let pt_direct =
            ask_heard(&b, thread_place, q_thread, Some(&stretch_pt)).expect("thread direct");
        assert!(pt_direct.private_thread);
        assert_eq!(pt_direct.members, pt_via_room.members);
        assert_eq!(
            ask_heard(&b, room_place(), q_room1, Some(&stretch_pt)),
            None
        );
        assert_eq!(ask_heard(&b, world(), q_room1, Some(&stretch_pt)), None);

        // 6. Owner outside private thread: answers None both for direct call and in stretch.
        let direct_owner_pt: Option<ScopeRoster> =
            output(&b.call(&READ_ROSTER, owner, thread_place, &q_room1).unwrap());
        assert_eq!(
            direct_owner_pt, None,
            "Owner outside private thread gets None via room id"
        );
        let direct_owner_pt_id: Option<ScopeRoster> = output(
            &b.call(&READ_ROSTER, owner, thread_place, &q_thread)
                .unwrap(),
        );
        assert_eq!(
            direct_owner_pt_id, None,
            "Owner outside private thread gets None via thread id"
        );
        let direct_outsider_pt: Option<ScopeRoster> = output(
            &b.call(&READ_ROSTER, outsider, thread_place, &q_room1)
                .unwrap(),
        );
        assert_eq!(direct_outsider_pt, None);
        let stretch_owner_outside_pt = [heard_row(owner.id, pt_roster)];
        assert_eq!(
            ask_heard(&b, thread_place, q_room1, Some(&stretch_owner_outside_pt)),
            None
        );
        assert_eq!(
            ask_heard(&b, thread_place, q_thread, Some(&stretch_owner_outside_pt)),
            None
        );
    }

    // A mover judged at another place must not move this room's roster.
    #[test]
    fn a_move_on_a_room_outside_the_acts_place_is_refused() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let bob = b.person("bob", PersonKind::Human);
        let room: Id = output(&b.call(&MAKE_ROOM, ana, room_place(), &Nothing).unwrap());
        let elsewhere = Place {
            relationship: Axis::One(id("another place")),
            ..world()
        };
        let add = RoomAdd {
            room,
            who: bob.id,
            history: History::FromNow,
            role: None,
        };
        assert_eq!(
            b.call(&ADD_TO_ROOM, ana, elsewhere, &add).unwrap_err().word,
            words::OUTSIDE_THE_PLACE,
            "a move judged outside the room's place is refused"
        );
        let roster: Roster = output(&b.call(&ADD_TO_ROOM, ana, room_place(), &add).unwrap());
        assert!(
            roster.member(&bob.id).is_some(),
            "the same move at the room's place lands"
        );
    }

    #[test]
    fn roster_read_hands_aliases_only_with_labels_and_skips_unreadable_rows() {
        use core_pack_api::ActInput;
        use core_rows::memory::TABLE_ENTITY;
        use std::cell::RefCell;

        struct RecordingView<V> {
            inner: V,
            entity_reads: RefCell<Vec<RowKey>>,
        }
        impl<V: View> View for RecordingView<V> {
            fn get(&self, key: &RowKey) -> Option<Row> {
                if key.table == TABLE_ENTITY {
                    self.entity_reads.borrow_mut().push(key.clone());
                }
                self.inner.get(key)
            }
            fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
                if *table == TABLE_ENTITY {
                    self.entity_reads
                        .borrow_mut()
                        .push(RowKey::new(table.clone(), prefix.to_vec()));
                }
                self.inner.scan(table, prefix)
            }
            fn scan_range(
                &self,
                table: &Name,
                from: &[u8],
                to: Option<&[u8]>,
                limit: usize,
            ) -> Vec<(Vec<u8>, Row)> {
                if *table == TABLE_ENTITY {
                    self.entity_reads
                        .borrow_mut()
                        .push(RowKey::new(table.clone(), from.to_vec()));
                }
                self.inner.scan_range(table, from, to, limit)
            }
            fn seq(&self) -> u64 {
                self.inner.seq()
            }
        }

        let mut b = Bench::new();
        let owner = b.person("owner", PersonKind::Human);
        b.owner(owner);
        let ana = b.person("ana", PersonKind::Human);
        let corrupt = b.person("corrupt", PersonKind::Human);

        let ana_row = core_people::person::PersonRow {
            person: ana.as_person().unwrap(),
            kind: PersonKind::Human,
            standing: core_people::Standing::In,
            label: "Ariadne".into(),
            first: false,
            face: None,
        };
        b.apply(
            owner.id,
            Batch::new().put(core_people::person::person_draft(&ana_row, world())),
        )
        .unwrap();
        let add_alias = core_people::person::edit_aliases(
            &b.view(),
            &b.facts().folded.people,
            ana.as_person().unwrap(),
            &["Ari".into()],
            &[],
            world(),
        )
        .unwrap();
        b.apply(owner.id, add_alias).unwrap();

        // Corrupt People row for `corrupt`: must yield neither label nor alias.
        let bad_draft = core_rows::store::Draft {
            key: RowKey::by_id(TABLE_ENTITY, corrupt.id),
            kind: core_people::person::KIND_PERSON,
            place: world(),
            body: b"corrupt-person-body".to_vec(),
            readers: None,
        };
        b.apply(owner.id, Batch::new().put(bad_draft)).unwrap();

        let room: Id = output(&b.call(&MAKE_ROOM, ana, room_place(), &Nothing).unwrap());
        b.call(
            &ADD_TO_ROOM,
            ana,
            room_place(),
            &RoomAdd {
                room,
                who: corrupt.id,
                history: History::Full,
                role: None,
            },
        )
        .unwrap();

        let cx = ActContext {
            actor: ana,
            for_whom: ana,
            place: room_place(),
            settings: [(core_grant::KEY_ROLE_TABLE, core_grant::default_role_table())]
                .into_iter()
                .collect(),
            at: b.now(),
            act: id("roster probe"),
            scope: core_rows::scope::ScopeValue::nothing(ana.id, b.now()),
        };

        // labels: false must read zero People rows and hand back empty aliases.
        let rec_no_labels = RecordingView {
            inner: b.view(),
            entity_reads: RefCell::new(Vec::new()),
        };
        let q_no_labels = ActInput {
            args: postcard::to_allocvec(&ScopeRosterQuery {
                of: room,
                within: Window::ALWAYS,
                labels: false,
            })
            .unwrap(),
            ..ActInput::default()
        }
        .encode();
        let ans_no_labels: Option<ScopeRoster> =
            output(&read_roster(&cx, &rec_no_labels, &q_no_labels, &b.facts()).unwrap());
        let roster_no_labels = ans_no_labels.expect("roster seen");
        assert!(rec_no_labels.entity_reads.borrow().is_empty());
        assert!(roster_no_labels.aliases.is_empty());
        assert!(roster_no_labels.members.iter().all(|m| m.label.is_none()));

        // labels: true hands back Ariadne's label and alias, and nothing for the corrupt row.
        let rec_labels = RecordingView {
            inner: b.view(),
            entity_reads: RefCell::new(Vec::new()),
        };
        let q_labels = ActInput {
            args: postcard::to_allocvec(&ScopeRosterQuery {
                of: room,
                within: Window::ALWAYS,
                labels: true,
            })
            .unwrap(),
            ..ActInput::default()
        }
        .encode();
        let ans_labels: Option<ScopeRoster> =
            output(&read_roster(&cx, &rec_labels, &q_labels, &b.facts()).unwrap());
        let roster_labels = ans_labels.expect("roster with labels");
        assert_eq!(
            roster_labels.member(&ana.id).unwrap().label.as_deref(),
            Some("Ariadne")
        );
        assert_eq!(roster_labels.aliases, vec![(ana.id, "Ari".to_string())]);
        assert_eq!(roster_labels.member(&corrupt.id).unwrap().label, None);
        assert_eq!(roster_labels.aliases_of(&corrupt.id).count(), 0);
    }

    #[test]
    fn read_roster_labels_reads_no_entity_view_and_skips_non_members_and_put_out() {
        use core_decls::grant::Holder;
        use core_pack_api::ActInput;
        use core_rows::memory::TABLE_ENTITY;
        use std::cell::RefCell;

        struct RecordingView<V> {
            inner: V,
            entity_reads: RefCell<Vec<RowKey>>,
        }
        impl<V: View> View for RecordingView<V> {
            fn get(&self, key: &RowKey) -> Option<Row> {
                if key.table == TABLE_ENTITY {
                    self.entity_reads.borrow_mut().push(key.clone());
                }
                self.inner.get(key)
            }
            fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
                if *table == TABLE_ENTITY {
                    self.entity_reads
                        .borrow_mut()
                        .push(RowKey::new(table.clone(), prefix.to_vec()));
                }
                self.inner.scan(table, prefix)
            }
            fn scan_range(
                &self,
                table: &Name,
                from: &[u8],
                to: Option<&[u8]>,
                limit: usize,
            ) -> Vec<(Vec<u8>, Row)> {
                if *table == TABLE_ENTITY {
                    self.entity_reads
                        .borrow_mut()
                        .push(RowKey::new(table.clone(), from.to_vec()));
                }
                self.inner.scan_range(table, from, to, limit)
            }
            fn seq(&self) -> u64 {
                self.inner.seq()
            }
        }

        let mut b = Bench::new();
        let owner = b.person("owner", PersonKind::Human);
        b.owner(owner);
        let ana = b.person("ana", PersonKind::Human);
        let put_out = b.person("put_out", PersonKind::Human);
        let outsider = b.person("outsider", PersonKind::Human);

        let put_person = |b: &mut Bench, who: Holder, label: &str, alias: &str| {
            let pid = who.as_person().unwrap();
            let row = core_people::person::PersonRow {
                person: pid,
                kind: PersonKind::Human,
                standing: core_people::Standing::In,
                label: label.into(),
                first: false,
                face: None,
            };
            b.apply(
                owner.id,
                Batch::new().put(core_people::person::person_draft(&row, world())),
            )
            .unwrap();
            let add_alias = core_people::person::edit_aliases(
                &b.view(),
                &b.facts().folded.people,
                pid,
                &[alias.into()],
                &[],
                world(),
            )
            .unwrap();
            b.apply(owner.id, add_alias).unwrap();
        };
        put_person(&mut b, ana, "Ariadne", "Ari");
        put_person(&mut b, put_out, "Former", "OldName");
        put_person(&mut b, outsider, "Outsider", "OutAlias");

        let room: Id = output(&b.call(&MAKE_ROOM, ana, room_place(), &Nothing).unwrap());
        b.call(
            &ADD_TO_ROOM,
            ana,
            room_place(),
            &RoomAdd {
                room,
                who: put_out.id,
                history: History::Full,
                role: None,
            },
        )
        .unwrap();
        let thread_place = Place {
            relationship: Axis::One(id("private labels thread")),
            ..world()
        };
        let thread: Id = output(&b.call(&START_THREAD, ana, thread_place, &room).unwrap());
        b.call(
            &ADD_TO_THREAD,
            ana,
            thread_place,
            &ThreadAdd {
                thread,
                who: put_out.id,
                history: History::Full,
            },
        )
        .unwrap();

        // Put `put_out` out of the vault while leaving their person row + alias stored.
        b.folded.people.put_out(&put_out.as_person().unwrap());

        for (at, of, expected_private) in [
            (room_place(), room, false),
            (thread_place, room, true),
            (thread_place, thread, true),
        ] {
            let cx = ActContext {
                actor: ana,
                for_whom: ana,
                place: at,
                settings: [(core_grant::KEY_ROLE_TABLE, core_grant::default_role_table())]
                    .into_iter()
                    .collect(),
                at: b.now(),
                act: id("roster labels isolation probe"),
                scope: core_rows::scope::ScopeValue::nothing(ana.id, b.now()),
            };
            let rec = RecordingView {
                inner: b.view(),
                entity_reads: RefCell::new(Vec::new()),
            };
            let queried = RefCell::new(Vec::new());
            let base = b.facts();
            let lookup = |person: &core_people::PersonId| {
                queried.borrow_mut().push(*person);
                (base.person_labels_of)(person)
            };
            let facts = CoreFacts {
                person_labels_of: &lookup,
                ..base
            };
            let input = ActInput {
                args: postcard::to_allocvec(&ScopeRosterQuery {
                    of,
                    within: Window::ALWAYS,
                    labels: true,
                })
                .unwrap(),
                ..ActInput::default()
            }
            .encode();
            let roster: ScopeRoster =
                output::<Option<ScopeRoster>>(&read_roster(&cx, &rec, &input, &facts).unwrap())
                    .expect("roster seen");
            assert_eq!(roster.private_thread, expected_private);
            assert!(
                rec.entity_reads.borrow().is_empty(),
                "labels: true must never read TABLE_ENTITY through view"
            );
            assert_eq!(
                *queried.borrow(),
                vec![ana.as_person().unwrap()],
                "person_labels_of must only be called for proved in-vault members in seen"
            );
            assert_eq!(
                roster.member(&ana.id).unwrap().label.as_deref(),
                Some("Ariadne")
            );
            assert_eq!(roster.aliases, vec![(ana.id, "Ari".to_string())]);
            let departed = roster
                .member(&put_out.id)
                .expect("put-out member history kept");
            assert!(!departed.in_now);
            assert_eq!(departed.label, None);
            assert_eq!(roster.aliases_of(&put_out.id).count(), 0);
            assert!(roster.member(&outsider.id).is_none());
            assert_eq!(roster.aliases_of(&outsider.id).count(), 0);
        }
    }

    #[test]
    fn p10_verb_output_placement_defaults_to_caller_home_unstamped_and_scope_release_binds_derivative()
     {
        use core_decls::grant::{GrantBasis, GrantId, Holder};
        use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
        use core_memory::shapes::{KIND_RECORD, TABLE_RECORD};
        use core_pack_api::{Declaration, OutputPlacement, VerbDecl, Version};
        use core_rows::memory::{RecordBody, Source, Writer, WriterClass};
        use core_rows::scope::{Axis, Place, ScopeValue, level};
        use core_scope::placement::{
            DerivativeSpec, Placement, ReleaseRecord, SourceDependency, VerbOutputTarget,
            may_auto_echo_to_room, resolve_verb_output_placement,
        };
        use std::collections::BTreeMap;

        // 0. `scope.release` requires `powers::SHARE_OWN` and `classes::OUTBOUND_SEND`, and
        //    `TABLE_RELEASE` / `KIND_RELEASE` are declared in `core_scope::body_kinds()`.
        let decl = release_decl();
        assert_eq!(decl.power, powers::SHARE_OWN);
        assert!(matches!(
            decl.access,
            core_pack_api::Access::Write { ref class, .. } if *class == classes::OUTBOUND_SEND
        ));
        assert!(
            core_scope::body_kinds()
                .iter()
                .any(|k| k.table == TABLE_RELEASE && k.kind == core_scope::KIND_RELEASE)
        );

        // 1. Omitted & unknown VerbDecl output placement default safely to caller Home at UNSTAMPED,
        //    preserving legacy serialized bytes and Declaration pins bit-for-bit.
        let mut legacy = Declaration::new(Name::new("tools"), Version::new(0, 1, 0));
        let plain_verb = VerbDecl::read(
            Name::new("tools.fetch"),
            Name::new("tools.in"),
            Name::new("tools.out"),
        );
        assert_eq!(plain_verb.output_placement, None);
        assert_eq!(
            plain_verb.effective_output_placement(),
            OutputPlacement::CallerHome {
                band: level::UNSTAMPED,
            }
        );
        legacy.verbs.push(plain_verb);
        let legacy_bytes = legacy.encode();
        assert!(
            !legacy_bytes
                .windows(b"output_placement".len())
                .any(|w| w == b"output_placement"),
            "omitted output_placement must keep legacy declaration bytes untouched"
        );
        let decoded = Declaration::decode(&legacy_bytes).expect("legacy bytes decode");
        assert_eq!(decoded.pin(), legacy.pin());
        assert_eq!(
            OutputPlacement::from_tag("unrecognized_future_placement").effective(),
            OutputPlacement::CallerHome {
                band: level::UNSTAMPED,
            }
        );

        // 2. Personal tool output defaults to caller Home at UNSTAMPED and MUST NOT auto-echo into a mixed room.
        let caller_home = Place {
            facet: Axis::One(id("ana-home")),
            ..world()
        };
        let mixed_room_place = room_place();
        let resolved_omitted = resolve_verb_output_placement(None, caller_home, None, &[]);
        assert_eq!(
            resolved_omitted,
            Placement {
                place: caller_home,
                band: level::UNSTAMPED,
            }
        );
        let resolved_act = resolve_verb_output_placement(
            Some(VerbOutputTarget::ProducingAct),
            caller_home,
            Some(Placement {
                place: mixed_room_place,
                band: level::PRIVATE,
            }),
            &[],
        );
        assert_eq!(resolved_act.place, mixed_room_place);
        assert_eq!(resolved_act.band, level::PRIVATE);

        let mut bench_decl = super::super::testing::core_declaration();
        bench_decl.keys.push(
            KeyDecl::new(
                core_scope::KEY_DISCLOSURE_PROFILE,
                Value::Text("meet_all_readers".into()),
                Value::Text("meet_all_readers".into()),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        );
        let mut b = Bench::of(&bench_decl);
        let ana = b.person("ana", PersonKind::Human);
        let member = b.person("member", PersonKind::Agent);
        let guest = b.person("guest", PersonKind::Human);
        b.owner(ana);

        let room: Id = output(&b.call(&MAKE_ROOM, ana, mixed_room_place, &Nothing).unwrap());
        for who in [member.id, guest.id] {
            b.call(
                &ADD_TO_ROOM,
                ana,
                mixed_room_place,
                &RoomAdd {
                    room,
                    who,
                    history: History::Full,
                    role: None,
                },
            )
            .unwrap();
        }

        // Write real stored source rows (PRIVATE, RESTRICTED, UNSTAMPED, and SEALED) into the store.
        let write_record =
            |b: &mut Bench, tag: &str, place: Place, band: u8, writer_id: Id| -> SourceDependency {
                let rec_id = id(tag);
                let key = RowKey::by_id(TABLE_RECORD, rec_id);
                let body = postcard::to_allocvec(&RecordBody {
                    text: format!("source-{tag}"),
                    fields: BTreeMap::new(),
                    writer: Writer {
                        id: writer_id,
                        class: WriterClass::Human,
                    },
                    source: Source::UserStated,
                    level: band,
                    occurred: None,
                })
                .expect("record encodes");
                b.apply(
                    writer_id,
                    Batch::new().put(Draft::new(key.clone(), KIND_RECORD, place, body)),
                )
                .expect("source row writes");
                let stored = b.view().get(&key).expect("stored source exists");
                SourceDependency {
                    source_key: key,
                    source_id: rec_id,
                    content_hash: stored.version(),
                    placement: Placement { place, band },
                    written: stored.stamp.when,
                }
            };

        let src_personal = write_record(
            &mut b,
            "personal-note-1",
            caller_home,
            level::PRIVATE,
            ana.id,
        );
        let src_tool = write_record(
            &mut b,
            "tool-output-1",
            caller_home,
            level::UNSTAMPED,
            ana.id,
        );
        let src_restricted = write_record(
            &mut b,
            "personal-restricted",
            caller_home,
            level::RESTRICTED,
            ana.id,
        );
        let src_sealed = write_record(
            &mut b,
            "personal-sealed",
            caller_home,
            level::SEALED,
            ana.id,
        );

        let ana_scope = ScopeValue {
            reader: ana.id,
            at: b.now(),
            sights: vec![Sight {
                place: world(),
                window: Window::ALWAYS,
                floor: level::SEALED,
            }],
        };
        let member_wide_scope = ScopeValue {
            reader: member.id,
            at: b.now(),
            sights: vec![Sight {
                place: world(),
                window: Window::ALWAYS,
                floor: level::SEALED,
            }],
        };
        let guest_scope = ScopeValue {
            reader: guest.id,
            at: b.now(),
            sights: stored_room(&b, room).sights_of(&guest.id),
        };
        assert!(
            !may_auto_echo_to_room(
                resolved_omitted,
                &[(resolved_omitted, src_tool.written)],
                mixed_room_place,
                &[ana_scope.clone(), guest_scope.clone()],
                b.now(),
            ),
            "personal tool output at caller Home must NEVER auto-echo into a mixed room"
        );
        assert!(
            !may_auto_echo_to_room(
                Placement {
                    place: world(),
                    band: level::UNSTAMPED,
                },
                &[],
                mixed_room_place,
                &[ana_scope.clone()],
                b.now(),
            ),
            "wider world-placed output must NEVER auto-echo into a narrower room"
        );
        assert!(
            !may_auto_echo_to_room(
                Placement {
                    place: mixed_room_place,
                    band: level::UNSTAMPED,
                },
                &[(resolved_omitted, src_tool.written)],
                mixed_room_place,
                &[ana_scope.clone()],
                b.now(),
            ),
            "room-placed output backed by personal Home source must NEVER auto-echo into a room"
        );

        // 3. Source dependencies propagate transitively into derivatives and bind to the exact sink.
        let intermediate = DerivativeSpec::bind(
            id("draft-summary"),
            id("draft-summary-hash"),
            vec![src_personal.clone()],
            caller_home,
        );
        let bound_derivative = DerivativeSpec::derive_from_parents(
            id("clean-release-summary"),
            id("clean-release-summary-hash"),
            &[&intermediate],
            std::slice::from_ref(&src_tool),
            mixed_room_place,
        );
        assert_eq!(bound_derivative.sources.len(), 2);
        assert!(bound_derivative.sources.contains(&src_personal));
        assert!(bound_derivative.sources.contains(&src_tool));

        let call_with_basis = |b: &mut Bench,
                               actor: Holder,
                               place: Place,
                               req: &ReleaseInput,
                               grant_basis: GrantBasis|
         -> Result<CoreAnswer, Refusal> {
            let v = CoreVerb {
                decl: release_decl(),
                run: release,
            };
            let args = postcard::to_allocvec(req).expect("req encodes");
            let (frame, cx) = b.framed(&v, actor, place, args);
            let snap = b.store.snapshot();
            let live_held_of =
                |row: &core_pack::CatalogueRow| core_pack::catalogue::live_held(&snap, row);
            let facts = CoreFacts {
                grant_basis,
                live_held_of: &live_held_of,
                ..b.facts()
            };
            let out = release(&cx, &snap, &frame, &facts)?;
            b.apply(actor.id, out.batch.clone())?;
            Ok(out)
        };

        // 4. `scope.release` preview writes zero rows (`published == false`) while authorized
        //    execute writes the durable `TABLE_RELEASE` row (`published == true`) readable from store.
        b.scope = Some(ana_scope.clone());
        let seq_before = b.view().seq();

        let preview_req = ReleaseInput {
            sources: vec![src_personal.clone(), src_tool.clone()],
            derivative: bound_derivative.clone(),
            sink: mixed_room_place,
            preview: true,
        };
        let preview_out: ReleaseOutput = output(
            &b.call(&RELEASE, ana, world(), &preview_req)
                .expect("authorized Owner preview succeeds on bound derivative"),
        );
        assert!(preview_out.preview);
        assert!(preview_out.permitted);
        assert!(!preview_out.published, "preview must not publish");
        assert_eq!(preview_out.sink, mixed_room_place);
        assert_eq!(preview_out.bound_digest, bound_derivative.binding_digest);
        assert_eq!(preview_out.source_count, 2);
        assert_eq!(
            b.view().seq(),
            seq_before,
            "preview must not mutate the store"
        );
        assert!(
            b.view()
                .get(&RowKey::by_id(
                    TABLE_RELEASE,
                    bound_derivative.derivative_id
                ))
                .is_none(),
            "preview must write zero TABLE_RELEASE rows"
        );

        let exec_req = ReleaseInput {
            preview: false,
            ..preview_req.clone()
        };
        let exec_out: ReleaseOutput = output(
            &b.call(&RELEASE, ana, world(), &exec_req)
                .expect("authorized Owner execute succeeds on bound derivative"),
        );
        assert!(!exec_out.preview);
        assert!(exec_out.permitted);
        assert!(exec_out.published);
        assert_eq!(exec_out.bound_digest, bound_derivative.binding_digest);
        let release_row = b
            .view()
            .get(&RowKey::by_id(
                TABLE_RELEASE,
                bound_derivative.derivative_id,
            ))
            .expect("published TABLE_RELEASE row must exist in store");
        assert_eq!(release_row.kind, core_scope::KIND_RELEASE);
        assert_eq!(release_row.place, mixed_room_place);
        let decoded_record: ReleaseRecord = release_row
            .read()
            .expect("stored ReleaseRecord must decode cleanly");
        assert_eq!(decoded_record.derivative_id, bound_derivative.derivative_id);
        assert_eq!(decoded_record.bound_digest, bound_derivative.binding_digest);
        assert_eq!(decoded_record.sink, mixed_room_place);
        assert_eq!(decoded_record.target_band, exec_out.target_band);
        assert_eq!(decoded_record.sources.len(), 2);

        // 5. Non-Owner room member/agent who CAN read personal PRIVATE/RESTRICTED sources is REFUSED
        //    under ordinary `GrantBasis::Role` (no self-asserted consent bypass!).
        b.scope = Some(member_wide_scope.clone());
        let role_basis = GrantBasis::Role {
            role: core_grant::roles::MEMBER,
            membership_grant: GrantId::of(&[b"member-role-grant"]),
            giver: Some(core_people::PersonId(ana.id)),
            from_default: true,
        };
        let restricted_deriv = DerivativeSpec::bind(
            id("member-restricted-release"),
            id("member-restricted-hash"),
            vec![src_restricted.clone()],
            mixed_room_place,
        );
        let member_restricted_req = ReleaseInput {
            sources: vec![src_restricted.clone()],
            derivative: restricted_deriv,
            sink: mixed_room_place,
            preview: false,
        };
        for req in [&exec_req, &member_restricted_req] {
            let err_role = call_with_basis(&mut b, member, world(), req, role_basis.clone())
                .expect_err(
                    "ordinary Role membership must NOT self-approve cross-boundary release",
                );
            assert_eq!(err_role.word, core_scope::words::RELEASE_UNAUTHORIZED);
        }

        // Explicit non-Role Gate-verified Grant CAN release non-SEALED personal source,
        // while `level::SEALED` remains strictly Owner-only (even with Explicit Grant and Owner present).
        let explicit_basis = GrantBasis::Explicit {
            grant: GrantId::of(&[b"explicit-share-own"]),
            giver: Some(core_people::PersonId(ana.id)),
        };
        let explicit_ok: ReleaseOutput = output(
            &call_with_basis(
                &mut b,
                member,
                world(),
                &member_restricted_req,
                explicit_basis.clone(),
            )
            .expect("explicit non-Role SHARE_OWN grant may release non-SEALED source"),
        );
        assert!(explicit_ok.published);

        let sealed_deriv = DerivativeSpec::bind(
            id("sealed-release"),
            id("sealed-release-hash"),
            vec![src_sealed.clone()],
            mixed_room_place,
        );
        let sealed_req = ReleaseInput {
            sources: vec![src_sealed.clone()],
            derivative: sealed_deriv,
            sink: mixed_room_place,
            preview: false,
        };
        let err_sealed_explicit =
            call_with_basis(&mut b, member, world(), &sealed_req, explicit_basis).expect_err(
                "level::SEALED must remain Owner-only even with explicit Grant and Owner present",
            );
        assert_eq!(
            err_sealed_explicit.word,
            core_scope::words::RELEASE_UNAUTHORIZED
        );

        // 6. Forged `SourceDependency` (fabricated `place`/`band` with recomputed `binding_digest`)
        //    is REFUSED against `view`!
        let forged_src = SourceDependency {
            source_key: src_personal.source_key.clone(),
            source_id: src_personal.source_id,
            content_hash: src_personal.content_hash,
            placement: Placement {
                place: mixed_room_place,
                band: level::UNSTAMPED,
            },
            written: src_personal.written,
        };
        let forged_deriv = DerivativeSpec::bind(
            id("forged-deriv"),
            id("forged-hash"),
            vec![forged_src.clone()],
            mixed_room_place,
        );
        let err_forged = call_with_basis(
            &mut b,
            member,
            world(),
            &ReleaseInput {
                sources: vec![forged_src],
                derivative: forged_deriv,
                sink: mixed_room_place,
                preview: false,
            },
            role_basis.clone(),
        )
        .expect_err("forged SourceDependency disagreeing with stored row must be refused");
        assert_eq!(err_forged.word, core_scope::words::RELEASE_UNAUTHORIZED);

        // Missing source key in store is also refused.
        let missing_src = SourceDependency {
            source_key: RowKey::by_id(TABLE_RECORD, id("nonexistent-source")),
            source_id: id("nonexistent-source"),
            content_hash: id("missing-hash"),
            placement: Placement {
                place: mixed_room_place,
                band: level::UNSTAMPED,
            },
            written: Moment(1),
        };
        let missing_deriv = DerivativeSpec::bind(
            id("missing-deriv"),
            id("missing-hash"),
            vec![missing_src.clone()],
            mixed_room_place,
        );
        b.scope = Some(ana_scope.clone());
        let err_missing = b
            .call(
                &RELEASE,
                ana,
                world(),
                &ReleaseInput {
                    sources: vec![missing_src],
                    derivative: missing_deriv,
                    sink: mixed_room_place,
                    preview: false,
                },
            )
            .expect_err("missing source row in store must be refused");
        assert_eq!(err_missing.word, core_scope::words::RELEASE_UNAUTHORIZED);

        // 7. Tampered content hash, dropped source, or wrong sink fails with `scope.release_unbound_derivative`.
        let mut tampered_content = bound_derivative.clone();
        tampered_content.content_hash = id("tampered-payload-hash");
        let err_tampered = b
            .call(
                &RELEASE,
                ana,
                world(),
                &ReleaseInput {
                    derivative: tampered_content,
                    ..exec_req.clone()
                },
            )
            .expect_err("tampered derivative must fail");
        assert_eq!(
            err_tampered.word,
            core_scope::words::RELEASE_UNBOUND_DERIVATIVE
        );

        let err_dropped_source = b
            .call(
                &RELEASE,
                ana,
                world(),
                &ReleaseInput {
                    sources: vec![src_tool.clone()],
                    ..exec_req.clone()
                },
            )
            .expect_err("omitted source must fail");
        assert_eq!(
            err_dropped_source.word,
            core_scope::words::RELEASE_UNBOUND_DERIVATIVE
        );

        let other_sink = Place {
            relationship: Axis::One(id("other-mixed-room")),
            ..world()
        };
        let err_wrong_sink = b
            .call(
                &RELEASE,
                ana,
                world(),
                &ReleaseInput {
                    sink: other_sink,
                    ..exec_req.clone()
                },
            )
            .expect_err("wrong sink must fail binding check");
        assert_eq!(
            err_wrong_sink.word,
            core_scope::words::RELEASE_UNBOUND_DERIVATIVE
        );

        // 8. Private-thread sinks (`TABLE_THREAD`) and present Owners are accurately included in the clamp:
        //    (a) Private thread with Owner + Guest under `owner_present_tier_b` sets `presence_notice == true`.
        //    (b) Non-Owner room/thread where NO Owner is present never claims `presence_notice == true`
        //        even when an absent Owner calls `scope.release`, and clamps non-Owner readers accurately.
        let thread_place = Place {
            relationship: Axis::One(id("private-sink-thread")),
            ..world()
        };
        let thread_id: Id = output(
            &b.call(&START_THREAD, ana, thread_place, &room)
                .expect("start private thread"),
        );
        b.call(
            &ADD_TO_THREAD,
            ana,
            thread_place,
            &ThreadAdd {
                thread: thread_id,
                who: guest.id,
                history: History::FromNow,
            },
        )
        .expect("add guest to private thread");

        // Enable `owner_present_tier_b` at vault to observe Owner presence in the clamp accurately.
        let opt_in_batch = core_setting::set(
            &b.store.snapshot(),
            &b.tables.keys,
            &core_scope::KEY_DISCLOSURE_PROFILE,
            core_setting::SettingPlace::Vault,
            core_decls::setting::Value::Text("owner_present_tier_b".into()),
        )
        .expect("set owner_present_tier_b");
        b.apply(ana.id, opt_in_batch).expect("apply opt-in profile");

        // Present Owner in private thread: Tier B source produces `presence_notice == true`.
        let thread_deriv = DerivativeSpec::bind(
            id("thread-release"),
            id("thread-release-hash"),
            vec![src_personal.clone()],
            thread_place,
        );
        b.scope = Some(ana_scope.clone());
        let thread_out: ReleaseOutput = output(
            &b.call(
                &RELEASE,
                ana,
                world(),
                &ReleaseInput {
                    sources: vec![src_personal.clone()],
                    derivative: thread_deriv,
                    sink: thread_place,
                    preview: true,
                },
            )
            .expect("Owner preview into private thread succeeds"),
        );
        assert!(
            thread_out.presence_notice,
            "present Owner + Guest in private thread under owner_present_tier_b must set presence_notice"
        );

        // Private thread with NO Owner present (Owner leaves): absent Owner calling release must NOT
        // claim Owner presence (`presence_notice == false`), and Role member trying same-place release
        // of a pre-join thread source that Guest cannot read is refused!
        let src_in_thread = write_record(
            &mut b,
            "thread-pre-join",
            thread_place,
            level::PRIVATE,
            ana.id,
        );
        let newcomer = b.person("thread-newcomer", PersonKind::Human);
        b.call(
            &ADD_TO_THREAD,
            ana,
            thread_place,
            &ThreadAdd {
                thread: thread_id,
                who: newcomer.id,
                history: History::FromNow,
            },
        )
        .expect("add newcomer FromNow after src_in_thread");
        b.call(
            &ADD_TO_THREAD,
            ana,
            thread_place,
            &ThreadAdd {
                thread: thread_id,
                who: member.id,
                history: History::Full,
            },
        )
        .expect("add member Full");
        b.call(&LEAVE_THREAD, ana, thread_place, &thread_id)
            .expect("Owner leaves thread");

        let no_owner_deriv = DerivativeSpec::bind(
            id("no-owner-thread-release"),
            id("no-owner-thread-hash"),
            vec![src_in_thread.clone()],
            thread_place,
        );
        let absent_owner_out: ReleaseOutput = output(
            &b.call(
                &RELEASE,
                ana,
                world(),
                &ReleaseInput {
                    sources: vec![src_in_thread.clone()],
                    derivative: no_owner_deriv.clone(),
                    sink: thread_place,
                    preview: true,
                },
            )
            .expect("absent Owner still has Owner authority for release"),
        );
        assert!(
            !absent_owner_out.presence_notice,
            "absent Owner must NOT be treated as present at sink"
        );

        b.scope = Some(member_wide_scope);
        let err_thread_clamped = call_with_basis(
            &mut b,
            member,
            world(),
            &ReleaseInput {
                sources: vec![src_in_thread],
                derivative: no_owner_deriv,
                sink: thread_place,
                preview: false,
            },
            role_basis,
        )
        .expect_err(
            "private-thread readers (newcomer FromNow) must clamp Role member's same-place release",
        );
        assert_eq!(
            err_thread_clamped.word,
            core_scope::words::RELEASE_UNAUTHORIZED
        );

        // Owner actor WITHOUT Gate-proved Owner/Explicit `grant_basis` (e.g. nested pack without
        // `scope.power.release`) MUST NOT bypass via `core_grant::is_owner`!
        b.scope = Some(ana_scope.clone());
        let err_owner_no_basis = call_with_basis(&mut b, ana, world(), &exec_req, GrantBasis::None)
            .expect_err("Owner actor without GrantBasis::Owner/Explicit must be refused");
        assert_eq!(
            err_owner_no_basis.word,
            core_scope::words::RELEASE_UNAUTHORIZED
        );

        // Guest lacking read access to personal source is also refused.
        b.scope = Some(guest_scope);
        let err_unauth_caller = b
            .call(&RELEASE, guest, world(), &exec_req)
            .expect_err("guest lacking source read/release authority must fail");
        assert_eq!(
            err_unauth_caller.word,
            core_scope::words::RELEASE_UNAUTHORIZED
        );
    }

    #[test]
    fn contact_scope_outside_place_requires_vault_authority_and_release_checks_lineage_and_archive()
    {
        use core_decls::grant::{GrantBasis, GrantId, Holder, Reach};
        use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
        use core_memory::holders::holders_key;
        use core_memory::lineage::{Lineage, SealCause, SourceMark, lineage_key};
        use core_memory::marks::{ArchiveMark, Mark, archive_key_of, mark_key_of};
        use core_memory::shapes::{
            KIND_ARCHIVE_MARK, KIND_DELETE_MARK, KIND_LINEAGE, KIND_RECORD, KIND_REDACTION_MARK,
            TABLE_RECORD,
        };
        use core_pack_api::PowerRequirement;
        use core_people::{PersonId, PersonKind};
        use core_project::{ProjectId, Revision, RevisionKind, Seats, SignedRevision, Slice};
        use core_rows::conversation::{ConversationId, SessionId, TABLE_TURN, TurnBody};
        use core_rows::memory::{Holders, KIND_HOLDERS, RecordBody, Source, Writer, WriterClass};
        use core_rows::scope::{Axis, Place, ScopeValue, level};
        use core_scope::placement::{DerivativeSpec, Placement, SourceDependency};
        use std::collections::{BTreeMap, BTreeSet};

        let mut bench_decl = super::super::testing::core_declaration();
        bench_decl.keys.push(
            KeyDecl::new(
                core_scope::KEY_DISCLOSURE_PROFILE,
                Value::Text("meet_all_readers".into()),
                Value::Text("meet_all_readers".into()),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        );
        let mut b = Bench::of(&bench_decl);
        let owner = b.person("owner", PersonKind::Human);
        let helper = b.person("helper", PersonKind::Human);
        let outsider = b.person("outsider", PersonKind::Human);
        let proj_member = b.person("proj-member", PersonKind::Human);
        let out_member = b.person("out-member", PersonKind::Human);
        b.owner(owner);
        b.folded.people.put_out(&PersonId(out_member.id));

        let place_a = Place {
            relationship: Axis::One(id("hardening-place-a")),
            ..world()
        };
        let place_b = Place {
            relationship: Axis::One(id("hardening-place-b")),
            ..world()
        };
        let sink_sub = Place {
            relationship: Axis::One(id("hardening-place-a")),
            facet: Axis::One(id("hardening-sink-sub")),
            ..world()
        };

        // 1. `link_room_project`: project outside `cx.place` is refused with UNKNOWN_PROJECT.
        let room_a: Id = output(&b.call(&MAKE_ROOM, owner, place_a, &Nothing).unwrap());
        let proj_outside = ProjectId::of(&[b"hardening-proj-outside"]);
        let proj_outside_place = Place {
            project: Axis::One(proj_outside.0),
            ..world()
        };
        let rev_out = SignedRevision::unsigned(
            Revision {
                project: proj_outside,
                kind: RevisionKind::Birth,
                follows: None,
                seats: core_project::normalized(&Seats {
                    lead: Some(PersonId(owner.id)),
                    board: vec![PersonId(owner.id)],
                    members: vec![
                        PersonId(owner.id),
                        PersonId(proj_member.id),
                        PersonId(out_member.id),
                    ],
                    parents: vec![],
                }),
                goal: None,
                home_room: id("hardening-proj-out-home"),
                place: proj_outside_place,
                slice: Slice::whole(),
                at: Moment(1),
            },
            PersonId(owner.id),
        );
        b.apply(
            owner.id,
            Batch::new().put(Draft::of(
                core_project::read::revision_key(proj_outside, rev_out.id()),
                core_project::KIND_REVISION,
                proj_outside_place,
                &rev_out,
            )),
        )
        .unwrap();
        let handed = core_project::Handed::new(&b.folded.people, [PersonId(owner.id)], false);
        let refresh = core_project::moves::refresh(&b.view(), proj_outside, &handed).unwrap();
        b.apply(owner.id, refresh).unwrap();

        let explicit_basis = GrantBasis::Explicit {
            grant: GrantId(id("explicit-grant")),
            giver: None,
        };
        let owner_basis = GrantBasis::Owner {
            grant: GrantId(id("owner-grant")),
        };
        b.folded.rooted = true;
        let mut ks = core_secret::Keystore::in_memory();
        let hh = ks.generate();
        let helper_pub = ks.public(&hh).unwrap();
        b.folded.people.bind_key(PersonId(helper.id), helper_pub);
        b.signer = Some(helper_pub);
        let call_link = |b: &mut Bench, at_place: Place, pair: &LinkRoomProject| {
            let v = CoreVerb {
                decl: link_room_project_decl(),
                run: link_room_project,
            };
            let args_bytes = postcard::to_allocvec(pair).unwrap();
            let (frame, cx) = b.framed(&v, helper, at_place, args_bytes);
            let snap = b.store.snapshot();
            let live_held_of =
                |row: &core_pack::CatalogueRow| core_pack::catalogue::live_held(&snap, row);
            let facts = CoreFacts {
                grant_basis: explicit_basis.clone(),
                live_held_of: &live_held_of,
                ..b.facts()
            };
            link_room_project(&cx, &snap, &frame, &facts)
        };

        let link_pair = LinkRoomProject {
            room: room_a,
            project: proj_outside.0,
        };
        let err_proj_outside = call_link(&mut b, place_a, &link_pair)
            .expect_err("project outside act place must be refused");
        assert_eq!(err_proj_outside.word, core_project::words::UNKNOWN_PROJECT);

        // Linking at `world()` (which covers both `place_a` and `proj_outside_place`) succeeds.
        call_link(&mut b, world(), &link_pair).expect("project inside act place succeeds");
        b.folded.rooted = false;
        b.signer = None;

        // 2. `start_thread` power selector binds authority to the room's place for non-members.
        let select_power = |b: &Bench,
                            verb: &Name,
                            decl: &VerbDecl,
                            actor: Holder,
                            at_place: Place,
                            args_bytes: Vec<u8>| {
            let v = CoreVerb {
                decl: decl.clone(),
                run: start_thread,
            };
            let (frame, cx) = b.framed(&v, actor, at_place, args_bytes);
            let snap = b.store.snapshot();
            let live_held_of =
                |row: &core_pack::CatalogueRow| core_pack::catalogue::live_held(&snap, row);
            let facts = CoreFacts {
                live_held_of: &live_held_of,
                ..b.facts()
            };
            select_scope_power(verb, &cx, &snap, &frame, &facts).unwrap()
        };
        let room_a_row = b.view().get(&room_key(room_a)).unwrap();
        let req_member = select_power(
            &b,
            &START_THREAD,
            &start_thread_decl(),
            owner,
            place_b,
            postcard::to_allocvec(&room_a).unwrap(),
        );
        assert_eq!(
            req_member,
            PowerRequirement::ordinary_bound(vec![(room_key(room_a), room_a_row.version())])
        );
        let req_non_member = select_power(
            &b,
            &START_THREAD,
            &start_thread_decl(),
            outsider,
            place_b,
            postcard::to_allocvec(&room_a).unwrap(),
        );
        assert_eq!(
            req_non_member,
            PowerRequirement::act_power_at(
                Reach::At(place_a),
                vec![(room_key(room_a), room_a_row.version())],
            )
        );

        // 3. `give_contact_scope`: selector AND body enforce vault-wide authority for sights outside `cx.place`
        //    (both requested sights and existing stored sights).
        let call_give_contact = |b: &mut Bench,
                                 actor: Holder,
                                 at_place: Place,
                                 sights: &ContactSights,
                                 grant_basis: &GrantBasis|
         -> Result<CoreAnswer, Refusal> {
            let v = CoreVerb {
                decl: give_contact_scope_decl(),
                run: give_contact_scope,
            };
            let args_bytes = postcard::to_allocvec(sights).unwrap();
            let (frame, cx) = b.framed(&v, actor, at_place, args_bytes);
            let snap = b.store.snapshot();
            let live_held_of =
                |row: &core_pack::CatalogueRow| core_pack::catalogue::live_held(&snap, row);
            let facts = CoreFacts {
                grant_basis: grant_basis.clone(),
                live_held_of: &live_held_of,
                ..b.facts()
            };
            let out = give_contact_scope(&cx, &snap, &frame, &facts)?;
            b.apply(actor.id, out.batch.clone())?;
            Ok(out)
        };
        let contact_id = id("hardening-contact");
        let contact_key = RowKey::by_id(TABLE_CONTACT, contact_id);

        let inside_sights = ContactSights {
            contact: contact_id,
            sights: vec![Sight {
                place: sink_sub,
                window: Window::ALWAYS,
                floor: level::PRIVATE,
            }],
        };
        assert_eq!(
            select_power(
                &b,
                &GIVE_CONTACT_SCOPE,
                &give_contact_scope_decl(),
                helper,
                place_a,
                postcard::to_allocvec(&inside_sights).unwrap(),
            ),
            PowerRequirement::act_power_bound(vec![])
        );

        let outside_sights = ContactSights {
            contact: contact_id,
            sights: vec![Sight {
                place: place_b,
                window: Window::ALWAYS,
                floor: level::PRIVATE,
            }],
        };
        assert_eq!(
            select_power(
                &b,
                &GIVE_CONTACT_SCOPE,
                &give_contact_scope_decl(),
                helper,
                place_a,
                postcard::to_allocvec(&outside_sights).unwrap(),
            ),
            PowerRequirement::act_power_at(Reach::Vault, vec![])
        );
        let err_contact_req =
            call_give_contact(&mut b, helper, place_a, &outside_sights, &explicit_basis)
                .expect_err("non-owner explicit basis cannot give out-of-place contact sights");
        assert_eq!(err_contact_req.word, core_scope::words::NOT_THE_OWNER);
        assert!(err_contact_req.why.contains(
            "giving contact sights outside the judged act place requires vault-wide authority"
        ));

        // Owner writes the out-of-place contact sights.
        call_give_contact(&mut b, owner, place_a, &outside_sights, &owner_basis)
            .expect("owner basis may write out-of-place contact sights");
        let stored_contact = b.view().get(&contact_key).unwrap();

        // Attempting to overwrite that existing out-of-place contact from `place_a` with empty/inside sights
        // STILL requires `Reach::Vault` (binding existing version) and refuses non-owner explicit basis!
        let clear_sights = ContactSights {
            contact: contact_id,
            sights: vec![],
        };
        assert_eq!(
            select_power(
                &b,
                &GIVE_CONTACT_SCOPE,
                &give_contact_scope_decl(),
                helper,
                place_a,
                postcard::to_allocvec(&clear_sights).unwrap(),
            ),
            PowerRequirement::act_power_at(
                Reach::Vault,
                vec![(contact_key.clone(), stored_contact.version())],
            )
        );
        let err_contact_existing =
            call_give_contact(&mut b, helper, place_a, &clear_sights, &explicit_basis).expect_err(
                "existing out-of-place contact sights also require vault-wide authority",
            );
        assert_eq!(err_contact_existing.word, core_scope::words::NOT_THE_OWNER);

        // 4. `release`: uniform error wording, mark/archive rejection, lineage checks, holders/kept_readers,
        //    and covering rooms/threads/projects in `sink_present_readers`.
        let write_rec =
            |b: &mut Bench, tag: &str, place: Place, band: u8, writer: Id| -> SourceDependency {
                let rec_id = id(tag);
                let key = RowKey::by_id(TABLE_RECORD, rec_id);
                let body = postcard::to_allocvec(&RecordBody {
                    text: format!("rec-{tag}"),
                    fields: BTreeMap::new(),
                    writer: Writer {
                        id: writer,
                        class: WriterClass::Human,
                    },
                    source: Source::UserStated,
                    level: band,
                    occurred: None,
                })
                .unwrap();
                b.apply(
                    writer,
                    Batch::new().put(Draft::new(key.clone(), KIND_RECORD, place, body)),
                )
                .unwrap();
                let stored = b.view().get(&key).unwrap();
                SourceDependency {
                    source_key: key,
                    source_id: rec_id,
                    content_hash: stored.version(),
                    placement: Placement { place, band },
                    written: stored.stamp.when,
                }
            };
        let call_release = |b: &mut Bench,
                            actor: Holder,
                            at_place: Place,
                            req: &ReleaseInput,
                            grant_basis: &GrantBasis|
         -> Result<CoreAnswer, Refusal> {
            let v = CoreVerb {
                decl: release_decl(),
                run: release,
            };
            let args_bytes = postcard::to_allocvec(req).unwrap();
            let (frame, cx) = b.framed(&v, actor, at_place, args_bytes);
            let snap = b.store.snapshot();
            let live_held_of =
                |row: &core_pack::CatalogueRow| core_pack::catalogue::live_held(&snap, row);
            let facts = CoreFacts {
                grant_basis: grant_basis.clone(),
                live_held_of: &live_held_of,
                ..b.facts()
            };
            let out = release(&cx, &snap, &frame, &facts)?;
            b.apply(actor.id, out.batch.clone())?;
            Ok(out)
        };
        let assert_uniform_denied = |res: Result<CoreAnswer, Refusal>, label: &str| {
            let err = res.expect_err(label);
            assert_eq!(err.word, core_scope::words::RELEASE_UNAUTHORIZED, "{label}");
            assert_eq!(
                err.why, "declared source is not authorized for release",
                "uniform denial wording for {label}"
            );
        };

        let owner_scope = ScopeValue {
            reader: owner.id,
            at: b.now(),
            sights: vec![Sight {
                place: world(),
                window: Window::ALWAYS,
                floor: level::SEALED,
            }],
        };
        let helper_scope = ScopeValue {
            reader: helper.id,
            at: b.now(),
            sights: vec![Sight {
                place: world(),
                window: Window::ALWAYS,
                floor: level::RESTRICTED,
            }],
        };
        let rel_req = |src: SourceDependency, sink: Place| ReleaseInput {
            derivative: DerivativeSpec::bind(
                id("hardening-deriv"),
                id("hardening-deriv-hash"),
                vec![src.clone()],
                sink,
            ),
            sources: vec![src],
            sink,
            preview: true,
        };

        // 4a. Archived source is refused with uniform wording.
        let src_archived = write_rec(&mut b, "archived-src", place_a, level::PRIVATE, owner.id);
        b.apply(
            owner.id,
            Batch::new().put(Draft::of(
                archive_key_of(&src_archived.source_key),
                KIND_ARCHIVE_MARK,
                place_a,
                &ArchiveMark { at: b.now() },
            )),
        )
        .unwrap();
        b.scope = Some(owner_scope.clone());
        assert_uniform_denied(
            call_release(
                &mut b,
                owner,
                world(),
                &rel_req(src_archived, place_a),
                &owner_basis,
            ),
            "archived source",
        );

        // 4b. Marked sources are refused with uniform wording by the `mark_state` check
        //     (both match `store_placement` so only `mark_state != None` catches them):
        //     (1) `MarkState::ManualDelete` (`KIND_DELETE_MARK`, `by_retention: false`)
        //         does not elevate `stored_row_level`.
        let src_manual_del = write_rec(&mut b, "manual-del-src", place_a, level::PRIVATE, owner.id);
        b.apply(
            owner.id,
            Batch::new().put(Draft::of(
                mark_key_of(&src_manual_del.source_key),
                KIND_DELETE_MARK,
                world(),
                &Mark::Deleted {
                    at: b.now(),
                    by_retention: false,
                    parts: vec![],
                    kind: None,
                },
            )),
        )
        .unwrap();
        assert_uniform_denied(
            call_release(
                &mut b,
                owner,
                world(),
                &rel_req(src_manual_del, place_a),
                &owner_basis,
            ),
            "manually deleted (marked) source",
        );

        //     (2) `MarkState::Redacted` elevates `stored_row_level` to `SEALED`; Owner
        //         declaring `band: level::SEALED` still fails solely on `mark_state`.
        let src_marked = write_rec(&mut b, "marked-src", place_a, level::PRIVATE, owner.id);
        b.apply(
            owner.id,
            Batch::new().put(Draft::of(
                mark_key_of(&src_marked.source_key),
                KIND_REDACTION_MARK,
                world(),
                &Mark::Redacted { at: b.now() },
            )),
        )
        .unwrap();
        let src_marked_sealed = SourceDependency {
            placement: Placement {
                place: place_a,
                band: level::SEALED,
            },
            ..src_marked
        };
        assert_uniform_denied(
            call_release(
                &mut b,
                owner,
                world(),
                &rel_req(src_marked_sealed, place_a),
                &owner_basis,
            ),
            "redacted (marked) source declaring matching SEALED band",
        );

        // 4c. Unreadable lineage is refused with uniform wording.
        let src_bad_lin = write_rec(&mut b, "bad-lin-src", place_a, level::PRIVATE, owner.id);
        b.apply(
            owner.id,
            Batch::new().put(Draft::new(
                lineage_key(&src_bad_lin.source_key),
                KIND_LINEAGE,
                place_a,
                vec![0xff, 0xff, 0xff],
            )),
        )
        .unwrap();
        assert_uniform_denied(
            call_release(
                &mut b,
                owner,
                world(),
                &rel_req(src_bad_lin, place_a),
                &owner_basis,
            ),
            "unreadable lineage",
        );

        // 4d. Lineage with `SourceMark::Unknown` is refused.
        let src_unknown_anc = write_rec(&mut b, "unk-anc-src", place_a, level::PRIVATE, owner.id);
        let anc_key = RowKey::by_id(TABLE_RECORD, id("unknown-ancestor"));
        let unk_lin = Lineage {
            written_from: BTreeSet::from([anc_key.clone()]),
            sources: BTreeMap::from([(anc_key, SourceMark::Unknown)]),
            sealed: None,
            kept_levels: BTreeMap::new(),
        };
        b.apply(
            owner.id,
            Batch::new().put(Draft::of(
                lineage_key(&src_unknown_anc.source_key),
                KIND_LINEAGE,
                place_a,
                &unk_lin,
            )),
        )
        .unwrap();
        assert_uniform_denied(
            call_release(
                &mut b,
                owner,
                world(),
                &rel_req(src_unknown_anc, place_a),
                &owner_basis,
            ),
            "unknown lineage ancestor",
        );

        // 4e. Lineage with higher-band ancestor raises `effective_level` and marked ancestor is refused.
        let anc_high = write_rec(&mut b, "high-anc", place_a, level::RESTRICTED, owner.id);
        let src_derived = write_rec(&mut b, "derived-src", place_a, level::PRIVATE, owner.id);
        let derived_lin = Lineage {
            written_from: BTreeSet::from([anc_high.source_key.clone()]),
            sources: BTreeMap::from([(
                anc_high.source_key.clone(),
                SourceMark::Seen {
                    place: anc_high.placement.place,
                    written: anc_high.written,
                    level: level::RESTRICTED,
                },
            )]),
            sealed: None,
            kept_levels: BTreeMap::new(),
        };
        b.apply(
            owner.id,
            Batch::new().put(Draft::of(
                lineage_key(&src_derived.source_key),
                KIND_LINEAGE,
                place_a,
                &derived_lin,
            )),
        )
        .unwrap();
        // Declaring row's own lower PRIVATE band fails because lineage raises effective_level to RESTRICTED.
        assert_uniform_denied(
            call_release(
                &mut b,
                owner,
                world(),
                &rel_req(src_derived.clone(), place_a),
                &owner_basis,
            ),
            "under-declared band against higher-band ancestor",
        );
        // Declaring effective_level = RESTRICTED succeeds.
        let src_derived_raised = SourceDependency {
            placement: Placement {
                place: place_a,
                band: level::RESTRICTED,
            },
            ..src_derived.clone()
        };
        call_release(
            &mut b,
            owner,
            world(),
            &rel_req(src_derived_raised.clone(), place_a),
            &owner_basis,
        )
        .expect("matching raised effective_level succeeds");
        // Marking the ancestor redacted causes release of the derived row to be refused!
        b.apply(
            owner.id,
            Batch::new().put(Draft::of(
                mark_key_of(&anc_high.source_key),
                KIND_REDACTION_MARK,
                world(),
                &Mark::Redacted { at: b.now() },
            )),
        )
        .unwrap();
        assert_uniform_denied(
            call_release(
                &mut b,
                owner,
                world(),
                &rel_req(src_derived_raised, place_a),
                &owner_basis,
            ),
            "marked lineage ancestor",
        );

        // 4f. Sealed lineage raises effective_level to SEALED -> non-owner refused.
        let src_sealed_lin = write_rec(&mut b, "sealed-lin-src", place_a, level::PRIVATE, owner.id);
        let sealed_lin = Lineage {
            written_from: BTreeSet::new(),
            sources: BTreeMap::new(),
            sealed: Some(SealCause::SourceDropped),
            kept_levels: BTreeMap::new(),
        };
        b.apply(
            owner.id,
            Batch::new().put(Draft::of(
                lineage_key(&src_sealed_lin.source_key),
                KIND_LINEAGE,
                place_a,
                &sealed_lin,
            )),
        )
        .unwrap();
        b.scope = Some(helper_scope.clone());
        assert_uniform_denied(
            call_release(
                &mut b,
                helper,
                world(),
                &rel_req(src_sealed_lin, place_a),
                &explicit_basis,
            ),
            "sealed lineage non-owner",
        );

        // 4g. Non-owner holders_of check and kept_readers roster check.
        let src_held = write_rec(&mut b, "held-src", place_a, level::PRIVATE, owner.id);
        b.apply(
            owner.id,
            Batch::new().put(Draft::of(
                holders_key(&src_held.source_key),
                KIND_HOLDERS,
                place_a,
                &Holders::of_writer(owner.id),
            )),
        )
        .unwrap();
        b.scope = Some(helper_scope.clone());
        assert_uniform_denied(
            call_release(
                &mut b,
                helper,
                world(),
                &rel_req(src_held, place_a),
                &explicit_basis,
            ),
            "non-owner missing from holders_of",
        );

        let turn_key = RowKey::by_id(TABLE_TURN, id("kept-turn"));
        let turn_body = TurnBody {
            conversation: ConversationId(id("kept-conv")),
            session: SessionId(id("kept-sess")),
            author: owner.id,
            at: b.now(),
            follows: None,
            thread: None,
            text: "secret turn".into(),
            level: level::PRIVATE,
            kept: vec![],
        };
        b.apply(
            owner.id,
            Batch::new().put(Draft::of(turn_key.clone(), TABLE_TURN, place_a, &turn_body)),
        )
        .unwrap();
        let stored_turn = b.view().get(&turn_key).unwrap();
        let src_turn = SourceDependency {
            source_key: turn_key,
            source_id: id("kept-turn"),
            content_hash: stored_turn.version(),
            placement: Placement {
                place: place_a,
                band: level::PRIVATE,
            },
            written: stored_turn.stamp.when,
        };
        b.scope = Some(helper_scope.clone());
        assert_uniform_denied(
            call_release(
                &mut b,
                helper,
                world(),
                &rel_req(src_turn, place_a),
                &explicit_basis,
            ),
            "non-owner refused by kept_readers roster_admits_row",
        );

        // 4h. Sink audience scans covering rooms, covering threads, AND covering in-force projects
        //     (all tested with same-place sources so `has_cross_boundary_source == false` and each
        //     scan in `sink_present_readers` is exercised non-vacuously).
        let role_basis = GrantBasis::Role {
            role: core_decls::grant::roles::MEMBER,
            membership_grant: GrantId(id("role-grant")),
            giver: None,
            from_default: false,
        };

        // Covering room (`room_a` at `place_a`, sink = `sink_sub` inside `place_a`):
        let src_sink_sub = write_rec(&mut b, "sink-sub-src", sink_sub, level::PRIVATE, owner.id);
        b.scope = Some(helper_scope.clone());
        let room_before_ok: ReleaseOutput = output(
            &call_release(
                &mut b,
                helper,
                world(),
                &rel_req(src_sink_sub.clone(), sink_sub),
                &role_basis,
            )
            .expect("same-place release into sink_sub succeeds before outsider joins room_a"),
        );
        assert!(room_before_ok.permitted);

        b.call(
            &ADD_TO_ROOM,
            owner,
            place_a,
            &RoomAdd {
                room: room_a,
                who: outsider.id,
                history: History::FromNow,
                role: None,
            },
        )
        .unwrap();
        assert!(
            b.now() > src_sink_sub.written,
            "outsider must join room_a strictly after src_sink_sub was written"
        );
        b.scope = Some(helper_scope.clone());
        let err_room_cover = call_release(
            &mut b,
            helper,
            world(),
            &rel_req(src_sink_sub, sink_sub),
            &role_basis,
        )
        .expect_err("covering room at wider place_a must clamp same-place release into sink_sub");
        assert_eq!(err_room_cover.word, core_scope::words::RELEASE_UNAUTHORIZED);

        // Covering private thread (`thread_wide`, sink = `thread_sub_sink` inside `thread_wide`):
        let thread_wide = Place {
            relationship: Axis::One(id("hardening-thread-wide")),
            ..world()
        };
        let thread_sub_sink = Place {
            relationship: Axis::One(id("hardening-thread-wide")),
            facet: Axis::One(id("hardening-thread-sub-sink")),
            ..world()
        };
        let thread_id: Id = output(&b.call(&START_THREAD, owner, thread_wide, &room_a).unwrap());
        let src_thread_sub = write_rec(
            &mut b,
            "thread-sub-src",
            thread_sub_sink,
            level::PRIVATE,
            owner.id,
        );
        b.scope = Some(helper_scope.clone());
        let thread_before_ok: ReleaseOutput = output(
            &call_release(
                &mut b,
                helper,
                world(),
                &rel_req(src_thread_sub.clone(), thread_sub_sink),
                &role_basis,
            )
            .expect("same-place release into thread_sub_sink succeeds before outsider joins"),
        );
        assert!(thread_before_ok.permitted);

        b.call(
            &ADD_TO_THREAD,
            owner,
            thread_wide,
            &ThreadAdd {
                thread: thread_id,
                who: outsider.id,
                history: History::FromNow,
            },
        )
        .unwrap();
        assert!(
            b.now() > src_thread_sub.written,
            "outsider must join thread_wide strictly after src_thread_sub was written"
        );
        b.scope = Some(helper_scope.clone());
        let err_thread_cover = call_release(
            &mut b,
            helper,
            world(),
            &rel_req(src_thread_sub, thread_sub_sink),
            &role_basis,
        )
        .expect_err("covering thread must clamp same-place release into subplace sink");
        assert_eq!(
            err_thread_cover.word,
            core_scope::words::RELEASE_UNAUTHORIZED
        );

        // Covering in-force projects (`proj_outside` has active `proj_member` and
        // `out_member` Out; `proj_out_only` has only `owner` and `out_member` Out):
        let proj_sub_sink = Place {
            project: Axis::One(proj_outside.0),
            facet: Axis::One(id("proj-sub-sink")),
            ..world()
        };
        let proj_out_only = ProjectId::of(&[b"hardening-proj-out-only"]);
        let proj_out_only_place = Place {
            project: Axis::One(proj_out_only.0),
            ..world()
        };
        let proj_out_only_sub = Place {
            project: Axis::One(proj_out_only.0),
            facet: Axis::One(id("proj-out-only-sub")),
            ..world()
        };
        let rev_out_only = SignedRevision::unsigned(
            Revision {
                project: proj_out_only,
                kind: RevisionKind::Birth,
                follows: None,
                seats: core_project::normalized(&Seats {
                    lead: Some(PersonId(owner.id)),
                    board: vec![PersonId(owner.id)],
                    members: vec![PersonId(owner.id), PersonId(out_member.id)],
                    parents: vec![],
                }),
                goal: None,
                home_room: id("hardening-proj-out-only-home"),
                place: proj_out_only_place,
                slice: Slice::whole(),
                at: Moment(1),
            },
            PersonId(owner.id),
        );
        b.apply(
            owner.id,
            Batch::new().put(Draft::of(
                core_project::read::revision_key(proj_out_only, rev_out_only.id()),
                core_project::KIND_REVISION,
                proj_out_only_place,
                &rev_out_only,
            )),
        )
        .unwrap();
        let handed = core_project::Handed::new(&b.folded.people, [PersonId(owner.id)], false);
        let refresh_out_only =
            core_project::moves::refresh(&b.view(), proj_out_only, &handed).unwrap();
        b.apply(owner.id, refresh_out_only).unwrap();

        let src_proj_sub = write_rec(
            &mut b,
            "proj-sub-src",
            proj_sub_sink,
            level::PRIVATE,
            owner.id,
        );
        let src_proj_out_only = write_rec(
            &mut b,
            "proj-out-only-src",
            proj_out_only_sub,
            level::PRIVATE,
            owner.id,
        );

        let opt_in_batch = core_setting::set(
            &b.store.snapshot(),
            &b.tables.keys,
            &core_scope::KEY_DISCLOSURE_PROFILE,
            core_setting::SettingPlace::Vault,
            core_decls::setting::Value::Text("owner_present_tier_b".into()),
        )
        .expect("set owner_present_tier_b");
        b.apply(owner.id, opt_in_batch)
            .expect("apply opt-in profile");

        b.scope = Some(owner_scope.clone());
        let proj_sub_out: ReleaseOutput = output(
            &call_release(
                &mut b,
                owner,
                world(),
                &rel_req(src_proj_sub, proj_sub_sink),
                &owner_basis,
            )
            .expect("owner preview into proj_sub_sink succeeds"),
        );
        assert!(
            proj_sub_out.presence_notice,
            "active proj_member in covering proj_outside must produce presence_notice == true"
        );

        let proj_out_only_out: ReleaseOutput = output(
            &call_release(
                &mut b,
                owner,
                world(),
                &rel_req(src_proj_out_only, proj_out_only_sub),
                &owner_basis,
            )
            .expect("owner preview into proj_out_only_sub succeeds"),
        );
        assert!(
            !proj_out_only_out.presence_notice,
            "Standing::Out member in proj_out_only must be filtered (presence_notice == false)"
        );

        let snap = b.store.snapshot();
        let live_held_of =
            |row: &core_pack::CatalogueRow| core_pack::catalogue::live_held(&snap, row);
        let facts = CoreFacts {
            grant_basis: owner_basis.clone(),
            live_held_of: &live_held_of,
            ..b.facts()
        };
        let proj_readers = sink_present_readers(
            &snap,
            &proj_sub_sink,
            &world(),
            owner.id,
            &owner_scope,
            b.now(),
            &facts,
        );
        let proj_reader_ids: BTreeSet<Id> = proj_readers.iter().map(|r| r.scope.reader).collect();
        assert!(
            proj_reader_ids.contains(&proj_member.id),
            "sink_present_readers on proj_sub_sink must contain active proj_member"
        );
        assert!(
            !proj_reader_ids.contains(&out_member.id),
            "sink_present_readers on proj_sub_sink must filter out Standing::Out out_member"
        );
    }

    #[test]
    fn release_sink_present_readers_intersects_narrower_overlapping_thread() {
        use core_decls::grant::{GrantBasis, GrantId, Holder};
        use core_memory::shapes::{KIND_RECORD, TABLE_RECORD};
        use core_people::PersonKind;
        use core_rows::memory::{RecordBody, Source, Writer, WriterClass};
        use core_rows::scope::{Axis, Place, ScopeValue, level};
        use core_scope::placement::{DerivativeSpec, Placement, SourceDependency};
        use std::collections::BTreeMap;

        let mut b = Bench::new();
        let owner = b.person("owner", PersonKind::Human);
        let alice = b.person("alice", PersonKind::Human);
        let bob = b.person("bob", PersonKind::Human);
        b.owner(owner);

        let parent_place = Place {
            relationship: Axis::One(id("narrow-thread-parent")),
            ..world()
        };
        let sub_place = Place {
            relationship: Axis::One(id("narrow-thread-parent")),
            facet: Axis::One(id("narrow-thread-sub")),
            ..world()
        };
        assert!(sub_place.is_inside(&parent_place));
        assert!(!parent_place.is_inside(&sub_place));

        let parent_place_2 = Place {
            relationship: Axis::One(id("narrow-thread-parent-2")),
            ..world()
        };
        let cross_place = Place {
            project: Axis::One(id("narrow-thread-cross-project")),
            ..world()
        };
        assert!(!parent_place_2.is_inside(&cross_place));
        assert!(cross_place.stricter(&parent_place_2).is_some());

        // Disjoint host room so all four test threads can be started without overlapping the room.
        let host_place = Place {
            relationship: Axis::One(id("narrow-thread-host-rel")),
            project: Axis::One(id("narrow-thread-host-proj")),
            ..world()
        };
        let world_room: Id = output(&b.call(&MAKE_ROOM, alice, world(), &Nothing).unwrap());
        let host_room: Id = output(&b.call(&MAKE_ROOM, alice, host_place, &Nothing).unwrap());

        let write_rec =
            |b: &mut Bench, tag: &str, place: Place, band: u8, writer: Id| -> SourceDependency {
                let rec_id = id(tag);
                let key = RowKey::by_id(TABLE_RECORD, rec_id);
                let body = postcard::to_allocvec(&RecordBody {
                    text: format!("rec-{tag}"),
                    fields: BTreeMap::new(),
                    writer: Writer {
                        id: writer,
                        class: WriterClass::Human,
                    },
                    source: Source::UserStated,
                    level: band,
                    occurred: None,
                })
                .unwrap();
                b.apply(
                    writer,
                    Batch::new().put(Draft::new(key.clone(), KIND_RECORD, place, body)),
                )
                .unwrap();
                let stored = b.view().get(&key).unwrap();
                SourceDependency {
                    source_key: key,
                    source_id: rec_id,
                    content_hash: stored.version(),
                    placement: Placement { place, band },
                    written: stored.stamp.when,
                }
            };

        let call_release = |b: &mut Bench,
                            actor: Holder,
                            at_place: Place,
                            req: &ReleaseInput,
                            grant_basis: &GrantBasis|
         -> Result<CoreAnswer, Refusal> {
            let v = CoreVerb {
                decl: release_decl(),
                run: release,
            };
            let args_bytes = postcard::to_allocvec(req).unwrap();
            let (frame, cx) = b.framed(&v, actor, at_place, args_bytes);
            let snap = b.store.snapshot();
            let live_held_of =
                |row: &core_pack::CatalogueRow| core_pack::catalogue::live_held(&snap, row);
            let facts = CoreFacts {
                grant_basis: grant_basis.clone(),
                live_held_of: &live_held_of,
                ..b.facts()
            };
            let out = release(&cx, &snap, &frame, &facts)?;
            b.apply(actor.id, out.batch.clone())?;
            Ok(out)
        };

        let rel_req = |tag: &str, src: SourceDependency, sink: Place| ReleaseInput {
            derivative: DerivativeSpec::bind(
                id(tag),
                id(&format!("{tag}-hash")),
                vec![src.clone()],
                sink,
            ),
            sources: vec![src],
            sink,
            preview: true,
        };

        // Write both `PRIVATE` sources at `t0` BEFORE `bob` joins the `world()` room.
        let src_s = write_rec(
            &mut b,
            "narrow-src-s",
            parent_place,
            level::PRIVATE,
            alice.id,
        );
        let src_s2 = write_rec(
            &mut b,
            "narrow-src-s2",
            parent_place_2,
            level::PRIVATE,
            alice.id,
        );

        // Add `bob` to the `world()` room with `History::FromNow` strictly after `t0`:
        // `bob` is present at `t_now`, yet his room sight cannot read `S` or `S2` at `t0`.
        b.call(
            &ADD_TO_ROOM,
            alice,
            world(),
            &RoomAdd {
                room: world_room,
                who: bob.id,
                history: History::FromNow,
                role: None,
            },
        )
        .unwrap();
        assert!(b.now() > src_s.written);
        assert!(b.now() > src_s2.written);

        // Covering thread `T_wide` at `parent_place`: `alice` (Full) + `bob` (Full).
        let t_wide: Id = output(
            &b.call(&START_THREAD, alice, parent_place, &host_room)
                .unwrap(),
        );
        b.call(
            &ADD_TO_THREAD,
            alice,
            parent_place,
            &ThreadAdd {
                thread: t_wide,
                who: bob.id,
                history: History::Full,
            },
        )
        .unwrap();

        let alice_scope = ScopeValue {
            reader: alice.id,
            at: b.now(),
            sights: vec![Sight {
                place: world(),
                window: Window::ALWAYS,
                floor: level::RESTRICTED,
            }],
        };
        let role_basis = GrantBasis::Role {
            role: core_decls::grant::roles::MEMBER,
            membership_grant: GrantId(id("narrow-role-grant")),
            giver: None,
            from_default: false,
        };

        // Positive control (before adding `T_narrow`): `T_wide` gives `bob` `History::Full` at
        // `parent_place`, so `bob` already reads `S` and `alice`'s Role release succeeds.
        b.scope = Some(alice_scope.clone());
        let before_narrow: ReleaseOutput = output(
            &call_release(
                &mut b,
                alice,
                world(),
                &rel_req("before-narrow", src_s.clone(), parent_place),
                &role_basis,
            )
            .expect("positive control: release succeeds while T_wide gives bob Full history"),
        );
        assert!(before_narrow.permitted);

        // Narrower subplace thread `T_narrow` at `sub_place` (`alice` Full, `bob` absent):
        // `sights_of_every_thread(&all_threads, &bob)` meets `T_wide` with `T_narrow`, preventing
        // `bob` from reading `S` at `(parent_place, t0)`.
        let t_narrow: Id = output(&b.call(&START_THREAD, alice, sub_place, &host_room).unwrap());
        b.scope = Some(alice_scope.clone());
        let err_narrow_absent = call_release(
            &mut b,
            alice,
            world(),
            &rel_req("narrow-absent", src_s.clone(), parent_place),
            &role_basis,
        )
        .expect_err("narrower overlapping thread excluding bob must clamp Role release");
        assert_eq!(
            err_narrow_absent.word,
            core_scope::words::RELEASE_UNAUTHORIZED
        );

        // Second subcase: `bob` joins `T_narrow` with `History::FromNow` strictly after `t0`:
        // meeting `T_wide` with `T_narrow` still blocks `bob` from `S` at `(parent_place, t0)`.
        b.call(
            &ADD_TO_THREAD,
            alice,
            sub_place,
            &ThreadAdd {
                thread: t_narrow,
                who: bob.id,
                history: History::FromNow,
            },
        )
        .unwrap();
        assert!(b.now() > src_s.written);
        b.scope = Some(alice_scope.clone());
        let err_narrow_from_now = call_release(
            &mut b,
            alice,
            world(),
            &rel_req("narrow-from-now", src_s, parent_place),
            &role_basis,
        )
        .expect_err("narrower overlapping thread with bob FromNow must still clamp Role release");
        assert_eq!(
            err_narrow_from_now.word,
            core_scope::words::RELEASE_UNAUTHORIZED
        );

        // Cross-axis overlapping thread restriction on disjoint `parent_place_2`:
        // `T_wide_2` sits at `parent_place_2` (`alice` Full, `bob` Full).
        let t_wide_2: Id = output(
            &b.call(&START_THREAD, alice, parent_place_2, &host_room)
                .unwrap(),
        );
        b.call(
            &ADD_TO_THREAD,
            alice,
            parent_place_2,
            &ThreadAdd {
                thread: t_wide_2,
                who: bob.id,
                history: History::Full,
            },
        )
        .unwrap();

        // Positive control (before `T_cross`): `T_wide_2` does not overlap `T_wide`/`T_narrow`,
        // so `bob` reads `S2` and same-place Role release succeeds.
        b.scope = Some(alice_scope.clone());
        let before_cross: ReleaseOutput = output(
            &call_release(
                &mut b,
                alice,
                world(),
                &rel_req("before-cross", src_s2.clone(), parent_place_2),
                &role_basis,
            )
            .expect("positive control: release at parent_place_2 succeeds before T_cross"),
        );
        assert!(before_cross.permitted);

        // Start cross-axis thread `T_cross` at `cross_place` (`alice` Full, `bob` absent):
        // `!parent_place_2.is_inside(&cross_place)` while `cross_place.stricter(...)` is Some.
        let _t_cross: Id = output(
            &b.call(&START_THREAD, alice, cross_place, &host_room)
                .unwrap(),
        );
        b.scope = Some(alice_scope);
        let err_cross = call_release(
            &mut b,
            alice,
            world(),
            &rel_req("after-cross", src_s2, parent_place_2),
            &role_basis,
        )
        .expect_err("cross-axis overlapping thread excluding bob must clamp Role release");
        assert_eq!(err_cross.word, core_scope::words::RELEASE_UNAUTHORIZED);
    }
}

/// The forms of this notion's verbs, once each (the FormWalker seam, `crate::forms`).
pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<Nothing>(F_NOTHING);
    w.form::<MakeRoomInput>(F_MAKE_ROOM);
    w.form::<Id>(F_ROOM_ID);
    w.form::<Id>(F_THREAD_ID);
    w.form::<LinkRoomProject>(F_ROOM_PROJECT_PAIR);
    w.form::<RoomAdd>(F_ROOM_ADD);
    w.form::<RoomRole>(F_ROOM_ROLE);
    w.form::<RoomMember>(F_ROOM_MEMBER);
    w.form::<ThreadAdd>(F_THREAD_ADD);
    w.form::<ThreadMember>(F_THREAD_MEMBER);
    w.form::<Roster>(F_ROSTER);
    w.form::<ThreadSeen>(F_THREAD_SEEN);
    w.form::<ContactSights>(F_CONTACT_SIGHTS);
    w.form::<ContactScope>(F_CONTACT_SCOPE);
    w.form::<ScopeRosterQuery>(F_ROSTER_QUERY);
    // `None` for a roster that is not there or that the reader may not read.
    w.form::<Option<ScopeRoster>>(F_ROSTER_SEEN);
    w.form::<RoomsSeen>(F_ROOMS_SEEN);
    w.form::<ReleaseInput>(F_RELEASE_INPUT);
    w.form::<ReleaseOutput>(F_RELEASE_OUTPUT);
}
