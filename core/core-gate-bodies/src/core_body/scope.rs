//! Scope supplies pure roster moves. The Gate stores one resulting roster
//! per room, thread or contact. The room's roles govern membership changes.
//! People supplies the actor's kind, so an agent cannot add itself.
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
use core_scope::room::{Changed, RoomMoveRefusal, RoomRoster, RoomState};
use core_scope::thread::{PrivateThread, ThreadMoveRefusal, ThreadState};
use core_scope::{
    Actor, ActorKind, Roster, ScopeValueRules, Sight, TABLE_CONTACT, TABLE_RELEASE, TABLE_ROOM,
    TABLE_THREAD, VaultStanding,
};
use serde::de::{self, IntoDeserializer, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub const EFFECT_ROSTER: Name = Name::new("scope.roster");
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

fn read_standing(facts: &CoreFacts<'_>) -> VaultStanding {
    if facts.grant_basis().is_granted() {
        VaultStanding::Owner
    } else {
        VaultStanding::Other
    }
}

// Match the fold's signer checks. A direct owner needs an owner-grade key, a delegated
// power needs more than sign-in. An unrooted move has no signature to check.
fn owner_standing(cx: &ActContext, facts: &CoreFacts<'_>) -> VaultStanding {
    use core_decls::grant::GrantBasis;
    let Some(person) = cx.actor.as_person() else {
        return VaultStanding::Other;
    };
    if !facts.folded.rooted {
        return read_standing(facts);
    }
    let Some(proved) = proved_signer(facts, person) else {
        return VaultStanding::Other;
    };
    let authorized = match facts.grant_basis() {
        GrantBasis::Owner { .. } => proved.owner_grade(),
        GrantBasis::Role { .. }
        | GrantBasis::Explicit { .. }
        | GrantBasis::LegacyOpening { .. }
        | GrantBasis::Once { .. } => proved.how().more_than_a_sign_in(),
        GrantBasis::None => false,
    };
    if authorized {
        VaultStanding::Owner
    } else {
        VaultStanding::Other
    }
}

// An expired, narrowed or revoked grant (including its delegates) must confer no standing.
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

fn standing_for_add(
    cx: &ActContext,
    facts: &CoreFacts<'_>,
    history: History,
    standing: VaultStanding,
) -> VaultStanding {
    if standing != VaultStanding::Owner && history == History::FromNow && is_vault_admin(cx, facts)
    {
        VaultStanding::Admin
    } else {
        standing
    }
}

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

fn link_refusal() -> Refusal {
    Refusal::new(
        core_scope::words::NOT_THE_OWNER,
        "a room is linked only in a rooted vault, by a person (not an agent) who holds scope.power.link_room_project: every Owner, or anyone an Owner gave it to",
    )
}

fn link_request(
    cx: &ActContext,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<LinkRoomProject, Refusal> {
    let pair = args(&link_room_project_decl(), cx, input)?;
    if !facts.folded.rooted || actor(cx, facts)?.kind != ActorKind::Human {
        return Err(link_refusal());
    }
    Ok(pair)
}

fn link_room_project(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let pair = link_request(cx, input, facts)?;
    if owner_standing(cx, facts) != VaultStanding::Owner {
        return Err(link_refusal());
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

impl RoomAdd {
    fn apply(
        self,
        roster: &RoomRoster,
        mover: &Actor,
        standing: VaultStanding,
        at: Moment,
        facts: &CoreFacts<'_>,
    ) -> Result<Changed<RoomRoster>, RoomMoveRefusal> {
        let add = if let_back_in(facts, self.who) {
            RoomRoster::add_let_back_in_checked
        } else {
            RoomRoster::add_by_checked
        };
        add(
            roster,
            mover,
            standing,
            self.who,
            self.history,
            self.role,
            at,
        )
    }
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
    let standing = owner_standing(cx, facts);
    let changed = a
        .apply(&roster, &mover, standing, cx.at, facts)
        .map_err(RoomMoveRefusal::into_refusal)?;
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
    let standing = owner_standing(cx, facts);
    let changed = roster
        .set_role_by_checked(&mover, standing, a.who, a.role, cx.at)
        .map_err(RoomMoveRefusal::into_refusal)?;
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
    let standing = owner_standing(cx, facts);
    let implicit =
        core_gate_read::folded::is_house_room_agent(roster.place(), a.who, &facts.folded.people);
    let changed = roster
        .remove_by_checked_with_implicit(&mover, standing, a.who, implicit, cx.at)
        .map_err(RoomMoveRefusal::into_refusal)?;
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
    let standing = owner_standing(cx, facts);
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
) -> VaultStanding {
    if room.state_of_with_implicit(&starter.who, implicit_member) == RoomState::In {
        VaultStanding::Other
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
    let standing = start_thread_standing(&room_roster, &starter, implicit, cx, facts);
    let started = PrivateThread::start_in_checked_with_implicit(
        &room_roster,
        cx.place,
        &starter,
        standing,
        implicit,
        cx.at,
    )
    .map_err(ThreadMoveRefusal::into_refusal)?;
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

impl ThreadAdd {
    fn apply(
        self,
        roster: &PrivateThread,
        mover: &Actor,
        standing: VaultStanding,
        at: Moment,
        facts: &CoreFacts<'_>,
    ) -> Result<Changed<PrivateThread>, ThreadMoveRefusal> {
        let add = if let_back_in(facts, self.who) {
            PrivateThread::add_let_back_in_checked
        } else {
            PrivateThread::add_by_checked
        };
        add(roster, mover, standing, self.who, self.history, at)
    }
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
    let standing = standing_for_add(cx, facts, a.history, owner_standing(cx, facts));
    let changed = a
        .apply(&roster, &mover, standing, cx.at, facts)
        .map_err(ThreadMoveRefusal::into_refusal)?;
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
    let standing = owner_standing(cx, facts);
    let changed = roster
        .remove_by_checked(&mover, standing, a.who, cx.at)
        .map_err(ThreadMoveRefusal::into_refusal)?;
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
    let is_owner = owner_standing(cx, facts) == VaultStanding::Owner;
    let given = ContactScope::give(
        a.contact,
        a.sights,
        &Giver {
            who: person.0,
            is_owner,
        },
        cx.at,
    )?;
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

// The caller binds a derivative to the declared placement and time. Check both against
// the stored source and its lineage before passing those same dependencies to Scope.
fn check_release_sources(
    cx: &ActContext,
    view: &dyn View,
    person: Id,
    authority: core_scope::placement::ReleaseAuthority,
    sources: &[core_scope::placement::SourceDependency],
) -> Result<(), Refusal> {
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
    for src in sources {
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
        let store_placement = core_scope::placement::Placement {
            place: row.place,
            band: effective_level,
        };
        if !cx.scope.admits(&row.place, row_written, effective_level) {
            return Err(source_denied());
        }
        if authority != core_scope::placement::ReleaseAuthority::Owner {
            if !core_scope::row_readers::field_admits(
                &cx.scope,
                Some(person),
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
                && !holders.names_person(person)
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
    }
    Ok(())
}

fn release(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    use core_scope::placement::{ReleaseAuthority, ReleaseRecord};

    let req: ReleaseInput = args(&release_decl(), cx, input)?;
    let (person, _) = person_of(cx, facts)?;
    if !req.sink.is_inside(&cx.place) {
        return Err(Refusal::new(
            core_scope::words::RELEASE_UNAUTHORIZED,
            "release target sink sits outside the judged act place",
        ));
    }

    let authority = match facts.grant_basis {
        core_decls::grant::GrantBasis::Owner { .. } => ReleaseAuthority::Owner,
        core_decls::grant::GrantBasis::Explicit { .. }
        | core_decls::grant::GrantBasis::Once { .. } => ReleaseAuthority::Explicit,
        core_decls::grant::GrantBasis::Role { .. }
        | core_decls::grant::GrantBasis::LegacyOpening { .. }
        | core_decls::grant::GrantBasis::None => ReleaseAuthority::None,
    };

    let profile = active_disclosure_profile(view, facts);
    check_release_sources(cx, view, person.0, authority, &req.sources)?;
    let present_readers = sink_present_readers(
        view, &req.sink, &cx.place, person.0, &cx.scope, cx.at, facts,
    );

    let decision = core_scope::placement::judge_release(
        &req.sources,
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
            sources: req.sources,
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
        let pair = link_request(cx, input, facts)?;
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
    let room_power = |id, row: &Row, moved| {
        let bound = vec![(room_key(id), row.version())];
        match moved {
            Ok(_) => Ok(PowerRequirement::ordinary_bound(bound)),
            Err(RoomMoveRefusal::Authority(_)) => Ok(PowerRequirement::act_power_bound(bound)),
            Err(RoomMoveRefusal::Other(r)) => Err(r),
        }
    };
    if *verb == ADD_TO_ROOM {
        let a: RoomAdd = args(&add_to_room_decl(), cx, input)?;
        let (row, roster) = read_room(view, cx, a.room)?;
        let mover = actor(cx, facts)?;
        let room = a.room;
        let moved = a.apply(&roster, &mover, VaultStanding::Other, cx.at, facts);
        return room_power(room, &row, moved);
    }
    if *verb == SET_ROOM_ROLE {
        let a: RoomRole = args(&set_room_role_decl(), cx, input)?;
        let (row, roster) = read_room(view, cx, a.room)?;
        let mover = actor(cx, facts)?;
        let moved = roster.set_role_by_checked(&mover, VaultStanding::Other, a.who, a.role, cx.at);
        return room_power(a.room, &row, moved);
    }
    if *verb == REMOVE_FROM_ROOM {
        let a: RoomMember = args(&remove_from_room_decl(), cx, input)?;
        let (row, roster) = read_room(view, cx, a.room)?;
        let mover = actor(cx, facts)?;
        let implicit = core_gate_read::folded::is_house_room_agent(
            roster.place(),
            a.who,
            &facts.folded.people,
        );
        let moved = roster.remove_by_checked_with_implicit(
            &mover,
            VaultStanding::Other,
            a.who,
            implicit,
            cx.at,
        );
        return room_power(a.room, &row, moved);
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
    let thread_power = |id, row: &Row, moved| {
        let bound = vec![(thread_key(id), row.version())];
        match moved {
            Ok(_) => Ok(PowerRequirement::ordinary_bound(bound)),
            Err(ThreadMoveRefusal::Authority(_)) => Ok(PowerRequirement::act_power_bound(bound)),
            Err(ThreadMoveRefusal::Other(r)) => Err(r),
        }
    };
    if *verb == ADD_TO_THREAD {
        let a: ThreadAdd = args(&add_to_thread_decl(), cx, input)?;
        let (row, roster) = read_thread(view, cx, a.thread)?;
        let mover = actor(cx, facts)?;
        let standing = standing_for_add(cx, facts, a.history, VaultStanding::Other);
        let moved = a.apply(&roster, &mover, standing, cx.at, facts);
        return thread_power(a.thread, &row, moved);
    }
    if *verb == REMOVE_FROM_THREAD {
        let a: ThreadMember = args(&remove_from_thread_decl(), cx, input)?;
        let (row, roster) = read_thread(view, cx, a.thread)?;
        let mover = actor(cx, facts)?;
        let moved = roster.remove_by_checked(&mover, VaultStanding::Other, a.who, cx.at);
        return thread_power(a.thread, &row, moved);
    }
    Ok(PowerRequirement::act_power())
}

#[cfg(test)]
mod tests {
    use super::super::testing::{Bench, core_declaration, id, output, registered, world};
    use super::*;
    use core_decls::grant::{GrantBasis, GrantId, Holder, Reach};
    use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
    use core_people::PersonId;
    use core_people::PersonKind;
    use core_rows::scope::{Axis, Place, Window};
    use core_rows::scope::{ScopeValue, level};
    use core_scope::ScopeValueRules;
    use core_scope::placement::{DerivativeSpec, Placement, ReleaseRecord, SourceDependency};
    use std::collections::BTreeSet;

    fn room_place() -> Place {
        relationship("kitchen talk")
    }

    fn add_member(room: Id, who: Id, history: History) -> RoomAdd {
        RoomAdd {
            room,
            who,
            history,
            role: None,
        }
    }

    #[test]
    fn a_room_is_made_and_its_roster_moves_by_scopes_rules() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let dreamer = b.person("dreamer", PersonKind::Agent);
        let bob = b.person("bob", PersonKind::Human);
        let place = room_place();
        let room = b.room(ana, place);
        assert_eq!(
            room,
            RoomRoster::id_of(&place, &RoomRoles::shipped(), &ana.id, b.now())
        );
        assert_eq!(b.stored_room(room).roster().members.len(), 1);
        let row = b.view().get(&RowKey::by_id(TABLE_ROOM, room)).unwrap();
        assert_eq!(row.place, place);
        let added = b.join_room(ana, place, room, dreamer, History::FromNow);
        assert!(added.member(&dreamer.id).is_some());
        assert_eq!(b.stored_room(room).roster(), added);

        let role = RoomRole {
            room,
            who: dreamer.id,
            role: core_scope::roles::ADMIN,
        };
        b.call(&SET_ROOM_ROLE, ana, place, &role).unwrap();
        assert_eq!(b.stored_room(room).role_of(&dreamer.id), Some(role.role));
        b.join_room(dreamer, place, room, bob, History::Full);
        let member = RoomMember { room, who: bob.id };
        b.call(&REMOVE_FROM_ROOM, ana, place, &member).unwrap();
        assert_eq!(b.stored_room(room).state_of(&bob.id), RoomState::Out);
        b.call(&LEAVE_ROOM, dreamer, place, &room).unwrap();
        assert_eq!(b.stored_room(room).state_of(&dreamer.id), RoomState::Out);
    }

    #[test]
    fn a_private_thread_is_started_in_a_room_and_its_audience_moves() {
        use core_scope::words::{NOT_A_MEMBER, THREAD_PLACE_IN_ROOM};
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let bob = b.person("bob", PersonKind::Human);
        let cat = b.person("cat", PersonKind::Human);
        let parent = b.room(ana, room_place());
        let inside = facet(room_place(), "private");
        let place = relationship("private");
        for (who, at, word) in [
            (ana, inside, THREAD_PLACE_IN_ROOM),
            (bob, place, NOT_A_MEMBER),
        ] {
            let r = b.call(&START_THREAD, who, at, &parent).unwrap_err();
            assert_eq!(r.word, word);
        }
        let thread = b.thread(ana, place, parent);
        assert_eq!(
            thread,
            PrivateThread::id_of(&parent, &place, &ana.id, b.now())
        );
        let seen = b.join_thread(ana, place, thread, bob, History::FromNow);
        assert!(roster_of(seen).member(&bob.id).is_some());

        let add = ThreadAdd {
            thread,
            who: cat.id,
            history: History::FromNow,
        };
        let denied = b.call(&ADD_TO_THREAD, cat, place, &add).unwrap_err();
        assert_eq!(denied.word, NOT_A_MEMBER);
        let seen = b.join_thread(bob, place, thread, cat, History::Full);
        assert!(roster_of(seen).member(&cat.id).is_some());
        b.call(&LEAVE_THREAD, bob, place, &thread).unwrap();
        let remove = ThreadMember {
            thread,
            who: cat.id,
        };
        let denied = b
            .call(&REMOVE_FROM_THREAD, bob, place, &remove)
            .unwrap_err();
        assert_eq!(denied.word, NOT_A_MEMBER);
        let roster = roster_of(b.ask(&REMOVE_FROM_THREAD, ana, place, &remove));
        assert_eq!(roster.members.len(), 1);
        assert_eq!(roster.members[0].who, ana.id);
        let row = b.view().get(&RowKey::by_id(TABLE_THREAD, thread)).unwrap();
        let stored = PrivateThread::from_bytes(&row.body).unwrap();
        assert_eq!(stored.roster(), roster);
        assert_eq!(stored.room(), parent);
    }

    fn roster_of(seen: ThreadSeen) -> Roster {
        let ThreadSeen::Roster(roster) = seen else {
            panic!("member denied a roster")
        };
        roster
    }

    #[test]
    fn in_a_rooted_vault_a_rosters_change_is_one_draft_of_scopes_kind_and_no_row() {
        use crate::core_body::signed_tests::single;
        use core_scope::acts::{ACT_ROOM_LINE, ACT_ROOM_MADE, ACT_THREAD_STARTED};
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let bob = b.person("bob", PersonKind::Human);
        let place = room_place();
        let room = b.room(ana, place);
        b.folded.rooted = true;
        let other = relationship("another room");
        let private = relationship("private");
        let add = add_member(room, bob.id, History::Full);
        let made = b.call(&MAKE_ROOM, ana, other, &Nothing).unwrap();
        let added = b.call(&ADD_TO_ROOM, ana, place, &add).unwrap();
        let started = b.call(&START_THREAD, ana, private, &room).unwrap();
        for (response, expected) in [
            (made, ACT_ROOM_MADE),
            (added, ACT_ROOM_LINE),
            (started, ACT_THREAD_STARTED),
        ] {
            assert!(response.batch.is_empty());
            assert_eq!(single(response).kind, expected);
        }
    }

    fn use_device(b: &mut Bench, who: Holder) {
        let mut keys = core_secret::Keystore::in_memory();
        let key = keys.generate();
        let signer = keys.public(&key).unwrap();
        b.folded.people.bind_key(PersonId(who.id), signer);
        b.folded.rooted = true;
        b.signer = Some(signer);
    }

    #[test]
    fn a_device_key_can_read_an_outside_roster_but_cannot_change_contact_sights() {
        let (mut b, owner) = Bench::new().with_owner();
        let ana = b.person("ana", PersonKind::Human);
        let room = b.room(ana, world());
        let query = roster_query(room, false);
        for actor in [Holder::machine(id("device")), Holder::pack(id("pack"))] {
            let seen: Option<ScopeRoster> = b.ask(&READ_ROSTER, actor, world(), &query);
            assert_eq!(seen, None);
        }
        let roster = |b: &mut Bench| {
            let seen: Option<ScopeRoster> = b.ask(&READ_ROSTER, owner, world(), &query);
            let members = seen.unwrap().members;
            assert_eq!(members.len(), 1);
            assert_eq!(members[0].who, ana.id);
        };
        roster(&mut b);
        let clear = ContactSights {
            contact: id("hana"),
            sights: Vec::new(),
        };
        let denied = b
            .call(&GIVE_CONTACT_SCOPE, ana, world(), &clear)
            .unwrap_err();
        assert_eq!(denied.word, core_scope::words::NOT_THE_OWNER);
        use_device(&mut b, owner);
        roster(&mut b);
        let refused = b
            .call(&GIVE_CONTACT_SCOPE, owner, world(), &clear)
            .unwrap_err();
        assert_eq!(refused.word, core_scope::words::NOT_THE_OWNER);
        b.folded.rooted = false;
        b.call(&GIVE_CONTACT_SCOPE, owner, world(), &clear).unwrap();
    }

    #[test]
    fn only_the_owner_gives_a_contact_its_scope() {
        let (mut b, owner) = Bench::new().with_owner();
        let dreamer = b.person("dreamer", PersonKind::Agent);
        let contact = id("hana");
        let sight = Sight {
            place: room_place(),
            window: Window::ALWAYS,
            floor: 1,
        };
        let sights = ContactSights {
            contact,
            sights: vec![sight],
        };
        let refusal = b
            .call(&GIVE_CONTACT_SCOPE, dreamer, world(), &sights)
            .unwrap_err();
        assert_eq!(refusal.word, core_scope::words::NOT_THE_OWNER);
        let given: ContactScope = b.ask(&GIVE_CONTACT_SCOPE, owner, world(), &sights);
        let row = b
            .view()
            .get(&RowKey::by_id(TABLE_CONTACT, contact))
            .unwrap();
        let stored = ContactScope::from_bytes(&row.body).unwrap();
        assert_eq!(stored, given);
        let value = core_scope::contact::contact_scope_value(contact, Some(&stored), b.now(), &[]);
        assert!(value.admits(&room_place(), b.now(), 1));
    }

    #[test]
    fn the_same_act_makes_the_same_room_once() {
        let (mut b, owner) = Bench::new().with_owner();
        let ana = b.person("ana", PersonKind::Human);
        let core = core_declaration();
        for table in [TABLE_ROOM, TABLE_THREAD, TABLE_CONTACT, TABLE_RELEASE] {
            let kind = core.kinds.iter().find(|k| k.table == table).unwrap();
            assert!(kind.travels());
        }

        let first = b.room(owner, world());
        b.n -= 1; // Replay the maker's act, including its stamp.
        let place = format!(
            r#"{{"world":"{}","facet":"Whole","relationship":"Whole","project":"Whole"}}"#,
            world().world.to_hex()
        );
        for who in [owner, ana] {
            let r = b.call(&MAKE_ROOM, who, world(), &Nothing).unwrap_err();
            assert_eq!(r.word, core_scope::words::PLACE_HAS_A_ROOM);
            for part in [&first.to_hex(), &place, "draw a place"] {
                assert!(r.why.contains(part), "{}", r.why);
            }
            assert_eq!(b.view().scan(&TABLE_ROOM, b"").len(), 1);
        }
        let second = b.room(ana, room_place());
        assert_ne!(first, second);
        assert_eq!(b.view().scan(&TABLE_ROOM, b"").len(), 2);
        let stored = b.stored_room(second);
        assert_eq!(stored.room(), second);
        assert_eq!(stored.place(), &room_place());
        let denied = b.call(&MAKE_ROOM, ana, room_place(), &Nothing).unwrap_err();
        assert_eq!(denied.word, core_scope::words::PLACE_HAS_A_ROOM);
        assert_ne!(second, b.room(ana, relationship("next")));
    }

    #[test]
    fn an_agents_add_with_the_earlier_history_reaches_the_widening_of_a_world() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let agent = b.person("dreamer", PersonKind::Agent);
        let who = b.person("bob", PersonKind::Human).id;
        for (by, history, expected) in [
            (agent, History::Full, vec![guarded::WORLD_WIDENING]),
            (agent, History::FromNow, vec![]),
            (ana, History::Full, vec![]),
        ] {
            let room = add_member(id("room"), who, history);
            let thread = ThreadAdd {
                thread: id("thread"),
                who,
                history,
            };
            assert_eq!(b.reaches(&ADD_TO_ROOM, by, room_place(), &room), expected);
            assert_eq!(
                b.reaches(&ADD_TO_THREAD, by, room_place(), &thread),
                expected
            );
        }
    }

    #[test]
    fn a_move_on_a_room_outside_the_acts_place_is_refused() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let bob = b.person("bob", PersonKind::Human);
        let room = b.room(ana, room_place());
        let elsewhere = relationship("another place");
        let add = add_member(room, bob.id, History::FromNow);
        let refused = b.call(&ADD_TO_ROOM, ana, elsewhere, &add).unwrap_err();
        assert_eq!(refused.word, words::OUTSIDE_THE_PLACE);
        let roster: Roster = b.ask(&ADD_TO_ROOM, ana, room_place(), &add);
        assert!(roster.member(&bob.id).is_some());
    }

    fn relationship(name: &str) -> Place {
        Place {
            relationship: Axis::One(id(name)),
            ..world()
        }
    }

    fn facet(parent: Place, name: &str) -> Place {
        Place {
            facet: Axis::One(id(name)),
            ..parent
        }
    }

    impl Bench {
        pub(crate) fn stored_room(&self, room: Id) -> RoomRoster {
            let row = self.view().get(&RowKey::by_id(TABLE_ROOM, room)).unwrap();
            RoomRoster::from_bytes(&row.body).unwrap()
        }

        pub(crate) fn room(&mut self, who: Holder, place: Place) -> Id {
            self.ask(&MAKE_ROOM, who, place, &Nothing)
        }

        fn thread(&mut self, who: Holder, place: Place, room: Id) -> Id {
            self.ask(&START_THREAD, who, place, &room)
        }

        pub(crate) fn join_room(
            &mut self,
            by: Holder,
            place: Place,
            room: Id,
            member: Holder,
            history: History,
        ) -> Roster {
            self.ask(
                &ADD_TO_ROOM,
                by,
                place,
                &add_member(room, member.id, history),
            )
        }

        fn join_thread(
            &mut self,
            by: Holder,
            place: Place,
            thread: Id,
            member: Holder,
            history: History,
        ) -> ThreadSeen {
            let add = ThreadAdd {
                thread,
                who: member.id,
                history,
            };
            self.ask(&ADD_TO_THREAD, by, place, &add)
        }
    }

    fn label(b: &mut Bench, who: Holder, label: &str, aliases: &[String]) {
        use core_people::person::{PersonRow, edit_aliases, person_draft};
        let person = who.as_person().unwrap();
        let row = PersonRow {
            person,
            kind: b.folded.people.kind(&person).unwrap(),
            standing: core_people::Standing::In,
            label: label.into(),
            first: false,
            face: None,
        };
        b.apply(who.id, Batch::new().put(person_draft(&row, world())))
            .unwrap();
        if !aliases.is_empty() {
            let edit =
                edit_aliases(&b.view(), &b.folded.people, person, aliases, &[], world()).unwrap();
            b.apply(who.id, edit).unwrap();
        }
    }

    fn roster_query(of: Id, labels: bool) -> ScopeRosterQuery {
        ScopeRosterQuery {
            of,
            within: Window::ALWAYS,
            labels,
        }
    }

    #[test]
    fn hearing_entry_read_roster_answers_standing_members_only_and_none_outside_stretch() {
        use core_gate_read::types::{HeardRoster, HeardRow};
        use core_gate_read::view::Reader;
        use core_rows::conversation::TABLE_TURN;
        let (mut b, owner) = Bench::new().with_owner();
        let ana = b.person("ana", PersonKind::Human);
        let bob = b.person("bob", PersonKind::Human);
        let dreamer = b.person("dreamer", PersonKind::Agent);
        let outsider = b.person("outsider", PersonKind::Human);
        label(&mut b, ana, "Ana", &[]);
        label(&mut b, dreamer, "Dreamer", &[]);
        let first = b.room(ana, room_place());
        let second = b.room(owner, relationship("other room"));
        b.join_room(ana, room_place(), first, bob, History::Full);
        b.join_room(ana, room_place(), first, dreamer, History::FromNow);
        b.call(&LEAVE_ROOM, bob, room_place(), &first).unwrap();
        let private = relationship("private word");
        let thread_id = b.thread(ana, private, first);
        b.join_thread(ana, private, thread_id, dreamer, History::Full);
        let verb = registered(&READ_ROSTER);
        let pack = Holder::pack(id("room"));
        let ask = |place: Place,
                   query: ScopeRosterQuery,
                   heard: Option<&[HeardRow]>|
         -> Option<ScopeRoster> {
            let (frame, mut cx) =
                b.framed(&verb, pack, place, postcard::to_allocvec(&query).unwrap());
            cx.scope = ScopeValue::nothing(pack.id, b.now());
            let facts = CoreFacts {
                heard_rows: heard,
                ..b.facts()
            };
            output(&(verb.run)(&cx, &b.view(), &frame, &facts).unwrap())
        };
        let heard = |writer, roster| {
            [HeardRow {
                key: RowKey::by_id(TABLE_TURN, id("turn")),
                basis: id("basis"),
                writer,
                writer_reader: Reader::Value(ScopeValue::nothing(writer, b.now())),
                roster,
            }]
        };
        let seen = |roster: &ScopeRoster, private: bool| {
            assert_eq!(roster.private_thread, private);
            let members = roster
                .members
                .iter()
                .map(|m| (m.who, m.agent, m.in_now))
                .collect::<Vec<_>>();
            let mut expected = vec![(ana.id, false, true), (dreamer.id, true, true)];
            expected.sort();
            assert_eq!(members, expected);
            assert!(
                roster
                    .members
                    .iter()
                    .all(|m| m.label.is_none() && m.role.is_none() && m.stretches.is_empty())
            );
            assert!(roster.aliases.is_empty());
        };
        let first_query = roster_query(first, true);
        let stretch = heard(ana.id, HeardRoster::Room(first));
        seen(
            &ask(room_place(), first_query, Some(&stretch)).unwrap(),
            false,
        );
        assert_eq!(ask(room_place(), first_query, None), None);
        assert_eq!(
            ask(world(), roster_query(second, false), Some(&stretch)),
            None
        );
        let left = heard(bob.id, HeardRoster::Room(first));
        assert_eq!(ask(room_place(), first_query, Some(&left)), None);

        let threads = HeardRoster::Threads {
            room: Some(first),
            threads: vec![thread_id],
            place: private,
        };
        let inside = heard(ana.id, threads.clone());
        let outside = heard(owner.id, threads);
        for query in [first_query, roster_query(thread_id, true)] {
            seen(&ask(private, query, Some(&inside)).unwrap(), true);
            assert_eq!(ask(private, query, Some(&outside)), None);
        }
        for place in [room_place(), world()] {
            assert_eq!(ask(place, first_query, Some(&inside)), None);
        }
        for who in [owner, outsider] {
            for query in [first_query, roster_query(thread_id, true)] {
                let direct: Option<ScopeRoster> = b.ask(&READ_ROSTER, who, private, &query);
                assert!(direct.is_none());
            }
        }
    }

    #[test]
    fn labels_and_aliases_are_requested_only_for_current_members_outside_the_entity_view() {
        use core_rows::memory::TABLE_ENTITY;
        use std::cell::RefCell;

        let (mut b, owner) = Bench::new().with_owner();
        let ana = b.person("ana", PersonKind::Human);
        let former = b.person("former", PersonKind::Human);
        let outsider = b.person("outsider", PersonKind::Human);
        let corrupt = b.person("corrupt", PersonKind::Human);
        label(&mut b, ana, "Ariadne", &["Ari".into()]);
        label(&mut b, former, "Former", &["OldName".into()]);
        label(&mut b, outsider, "Outsider", &["OutAlias".into()]);
        let bad = Draft::new(
            RowKey::by_id(TABLE_ENTITY, corrupt.id),
            core_people::person::KIND_PERSON,
            world(),
            b"corrupt-person-body".to_vec(),
        );
        b.apply(owner.id, Batch::new().put(bad)).unwrap();

        let place = room_place();
        let room_id = b.room(ana, place);
        for who in [former, corrupt] {
            b.join_room(ana, place, room_id, who, History::Full);
        }
        let private = relationship("private labels thread");
        let thread_id = b.thread(ana, private, room_id);
        b.join_thread(ana, private, thread_id, former, History::Full);
        b.folded.people.put_out(&former.as_person().unwrap());
        let verb = registered(&READ_ROSTER);
        let mut view = b.view();
        view.note_reads();
        for (at, of) in [(place, room_id), (private, room_id), (private, thread_id)] {
            for labels in [false, true] {
                let queried = RefCell::new(Vec::new());
                let base = b.facts();
                let lookup = |person: &PersonId| {
                    queried.borrow_mut().push(person.0);
                    (base.person_labels_of)(person)
                };
                let facts = CoreFacts {
                    person_labels_of: &lookup,
                    ..base
                };
                let query = roster_query(of, labels);
                let (frame, mut cx) =
                    b.framed(&verb, ana, at, postcard::to_allocvec(&query).unwrap());
                cx.scope = ScopeValue::nothing(ana.id, b.now());
                let ans = (verb.run)(&cx, &view, &frame, &facts).unwrap();
                let roster = output::<Option<ScopeRoster>>(&ans).unwrap();
                assert_eq!(roster.private_thread, at == private);
                let mut expected = Vec::new();
                if labels {
                    expected.push(ana.id);
                    if at == place {
                        expected.push(corrupt.id);
                    }
                    assert_eq!(
                        roster.member(&ana.id).unwrap().label.as_deref(),
                        Some("Ariadne")
                    );
                    assert_eq!(roster.aliases, vec![(ana.id, "Ari".into())]);
                } else {
                    assert!(roster.aliases.is_empty());
                    assert!(roster.members.iter().all(|m| m.label.is_none()));
                }
                expected.sort();
                assert_eq!(*queried.borrow(), expected);
                if at == place {
                    assert!(roster.member(&corrupt.id).unwrap().label.is_none());
                    assert_eq!(roster.aliases_of(&corrupt.id).count(), 0);
                }
                let departed = roster.member(&former.id).unwrap();
                assert!(!departed.in_now && departed.label.is_none());
                assert!(roster.member(&outsider.id).is_none());
                for who in [former, outsider] {
                    assert_eq!(roster.aliases_of(&who.id).count(), 0);
                }
            }
        }
        assert!(!view.reads_noted().unwrap().contains(&TABLE_ENTITY));
    }

    fn release_bench() -> (Bench, Holder) {
        let mut declaration = core_declaration();
        let default = Value::Text("meet_all_readers".into());
        declaration.keys.push(
            KeyDecl::new(
                core_scope::KEY_DISCLOSURE_PROFILE,
                default.clone(),
                default,
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        );
        let (mut b, owner) = Bench::of(&declaration).with_owner();
        b.scope = Some(b.visible_to(owner, world(), level::SEALED));
        (b, owner)
    }

    fn opt_in(b: &mut Bench, owner: Holder) {
        let set = core_setting::set(
            &b.view(),
            &b.tables.keys,
            &core_scope::KEY_DISCLOSURE_PROFILE,
            core_setting::SettingPlace::Vault,
            Value::Text("owner_present_tier_b".into()),
        )
        .unwrap();
        b.apply(owner.id, set).unwrap();
    }

    fn source(
        b: &mut Bench,
        writer: Holder,
        tag: &str,
        place: Place,
        band: u8,
    ) -> SourceDependency {
        use super::super::memory::PUT_RECORD;
        use super::super::testing::record_input;
        use core_rows::memory::Source;
        let mut record = record_input(&format!("source-{tag}"), Source::UserStated);
        record.level = band;
        let source_key: RowKey = b.ask(&PUT_RECORD, writer, place, &record);
        let row = b.view().get(&source_key).unwrap();
        SourceDependency {
            source_id: Id::from_stored(&source_key.key).unwrap(),
            source_key,
            content_hash: row.version(),
            placement: Placement { place, band },
            written: row.stamp.when,
        }
    }

    fn preview(src: &SourceDependency, sink: Place) -> ReleaseInput {
        let derivative = DerivativeSpec::bind(id("release"), id("digest"), vec![src.clone()], sink);
        ReleaseInput {
            sources: vec![src.clone()],
            derivative,
            sink,
            preview: true,
        }
    }

    fn role(giver: Option<Holder>) -> GrantBasis {
        GrantBasis::Role {
            role: core_decls::grant::roles::MEMBER,
            membership_grant: GrantId(id("role")),
            giver: giver.map(|who| PersonId(who.id)),
            from_default: giver.is_some(),
        }
    }

    fn explicit(giver: Option<Holder>) -> GrantBasis {
        GrantBasis::Explicit {
            grant: GrantId(id("explicit")),
            giver: giver.map(|who| PersonId(who.id)),
        }
    }

    fn invoke(
        b: &mut Bench,
        who: Holder,
        basis: GrantBasis,
        req: &ReleaseInput,
    ) -> Result<ReleaseOutput, Refusal> {
        let answer = b.call_raw_as(
            &RELEASE,
            who,
            world(),
            postcard::to_allocvec(req).unwrap(),
            basis,
        )?;
        Ok(output(&answer))
    }

    fn denied(result: Result<ReleaseOutput, Refusal>) {
        assert_eq!(
            result.unwrap_err().word,
            core_scope::words::RELEASE_UNAUTHORIZED
        );
    }

    #[test]
    fn preview_and_publish_bind_the_sources_content_and_sink() {
        use core_scope::placement::{
            VerbOutputTarget, may_auto_echo_to_room, resolve_verb_output_placement,
        };
        let decl = registered(&RELEASE).decl;
        assert_eq!(decl.power, powers::SHARE_OWN);
        assert!(
            matches!(decl.access, core_pack_api::Access::Write { class, .. } if class == classes::OUTBOUND_SEND)
        );
        assert!(
            core_scope::body_kinds()
                .iter()
                .any(|k| k.table == TABLE_RELEASE && k.kind == core_scope::KIND_RELEASE)
        );

        let (mut b, owner) = release_bench();
        let member = b.person("member", PersonKind::Agent);
        let guest = b.person("guest", PersonKind::Human);
        let sink = room_place();
        let mixed = b.room(owner, sink);
        for who in [member, guest] {
            b.join_room(owner, sink, mixed, who, History::Full);
        }
        let home = facet(world(), "home");
        let note = source(&mut b, owner, "note", home, level::PRIVATE);
        let tool = source(&mut b, owner, "tool", home, level::UNSTAMPED);
        let restricted = source(&mut b, owner, "restricted", home, level::RESTRICTED);
        let sealed = source(&mut b, owner, "sealed", home, level::SEALED);

        let owner_scope = b.visible_to(owner, world(), level::SEALED);
        let guest_scope = ScopeValue {
            reader: guest.id,
            at: b.now(),
            sights: b.stored_room(mixed).sights_of(&guest.id),
        };
        let readers = [owner_scope.clone(), guest_scope.clone()];
        let deps = [(tool.placement, tool.written)];
        let auto_echo = |output, sources: &[_], audience: &[_]| {
            may_auto_echo_to_room(output, sources, sink, audience, b.now())
        };
        let default = resolve_verb_output_placement(None, home, None, &[]);
        assert_eq!(default, tool.placement);
        assert!(!auto_echo(default, &deps, &readers));
        let outside = Placement {
            place: world(),
            ..default
        };
        let inside = Placement {
            place: sink,
            ..default
        };
        assert!(!auto_echo(outside, &[], &readers[..1]));
        assert!(!auto_echo(inside, &deps, &readers[..1]));
        let act = Placement {
            place: sink,
            band: level::PRIVATE,
        };
        let target = Some(VerbOutputTarget::ProducingAct);
        let output = resolve_verb_output_placement(target, home, Some(act), &[]);
        assert_eq!(output, act);
        assert!(auto_echo(output, &[], &readers[..1]));

        let parent = preview(&note, home).derivative;
        let derivative = DerivativeSpec::derive_from_parents(
            id("bound"),
            id("summary"),
            &[&parent],
            std::slice::from_ref(&tool),
            sink,
        );
        let mut req = ReleaseInput {
            sources: vec![note.clone(), tool],
            derivative,
            sink,
            preview: true,
        };
        assert_eq!(req.derivative.sources.len(), 2);
        assert!(
            req.sources
                .iter()
                .all(|src| req.derivative.sources.contains(src))
        );
        let key = RowKey::by_id(TABLE_RELEASE, req.derivative.derivative_id);
        let basis = b.grant_basis(&owner);
        b.scope = Some(owner_scope.clone());
        let before = b.view().seq();
        let answer = invoke(&mut b, owner, basis.clone(), &req).unwrap();
        assert!(answer.preview && answer.permitted && !answer.published);
        assert_eq!(answer.sink, sink);
        assert_eq!(answer.bound_digest, req.derivative.binding_digest);
        assert_eq!(answer.source_count, 2);
        assert_eq!(b.view().seq(), before);
        assert!(b.view().get(&key).is_none());

        req.preview = false;
        let answer = invoke(&mut b, owner, basis.clone(), &req).unwrap();
        assert!(answer.published && answer.permitted && !answer.preview);
        assert_eq!(answer.bound_digest, req.derivative.binding_digest);
        let stored = b.view().get(&key).unwrap();
        assert_eq!(stored.kind, core_scope::KIND_RELEASE);
        assert_eq!(stored.place, sink);
        let record: ReleaseRecord = stored.read().unwrap();
        assert_eq!(record.derivative_id, req.derivative.derivative_id);
        assert_eq!(record.bound_digest, req.derivative.binding_digest);
        assert_eq!(record.content_hash, req.derivative.content_hash);
        assert_eq!(record.sink, sink);
        assert_eq!(record.target_band, answer.target_band);
        assert_eq!(record.sources, req.sources);

        let mut changed = req.clone();
        changed.derivative.content_hash = id("different");
        let mut missing = req.clone();
        missing.sources.remove(0);
        let mut redirected = req.clone();
        redirected.sink = relationship("different");
        for invalid in [changed, missing, redirected] {
            let err = invoke(&mut b, owner, basis.clone(), &invalid).unwrap_err();
            assert_eq!(err.word, core_scope::words::RELEASE_UNBOUND_DERIVATIVE);
        }
        denied(invoke(&mut b, owner, GrantBasis::None, &req));
        b.scope = Some(guest_scope);
        denied(invoke(&mut b, guest, GrantBasis::None, &req));

        b.scope = Some(b.visible_to(member, world(), level::SEALED));
        let publish = |src: &SourceDependency| ReleaseInput {
            preview: false,
            ..preview(src, sink)
        };
        let mut forged = note;
        forged.placement = Placement {
            place: sink,
            band: level::UNSTAMPED,
        };
        for request in [&req, &publish(&restricted), &publish(&forged)] {
            denied(invoke(&mut b, member, role(Some(owner)), request));
        }
        let grant = explicit(Some(owner));
        assert!(
            invoke(&mut b, member, grant.clone(), &publish(&restricted))
                .unwrap()
                .published
        );
        denied(invoke(&mut b, member, grant, &publish(&sealed)));
    }

    #[test]
    fn a_present_owner_notice_stops_after_leaving_and_a_late_joiner_clamps_release() {
        let (mut b, owner) = release_bench();
        let guest = b.person("guest", PersonKind::Human);
        let newcomer = b.person("newcomer", PersonKind::Human);
        let member = b.person("member", PersonKind::Agent);
        let home = source(
            &mut b,
            owner,
            "home",
            facet(world(), "home"),
            level::PRIVATE,
        );
        let parent = b.room(owner, room_place());
        for who in [guest, member] {
            b.join_room(owner, room_place(), parent, who, History::Full);
        }
        let sink = relationship("private");
        let t = b.thread(owner, sink, parent);
        b.join_thread(owner, sink, t, guest, History::FromNow);
        opt_in(&mut b, owner);
        let basis = b.grant_basis(&owner);
        assert!(
            invoke(&mut b, owner, basis.clone(), &preview(&home, sink))
                .unwrap()
                .presence_notice
        );

        let message = source(&mut b, owner, "thread", sink, level::PRIVATE);
        b.join_thread(owner, sink, t, newcomer, History::FromNow);
        b.join_thread(owner, sink, t, member, History::Full);
        b.call(&LEAVE_THREAD, owner, sink, &t).unwrap();
        let mut req = preview(&message, sink);
        assert!(!invoke(&mut b, owner, basis, &req).unwrap().presence_notice);
        b.scope = Some(b.visible_to(member, world(), level::SEALED));
        req.preview = false;
        denied(invoke(&mut b, member, role(Some(owner)), &req));
    }

    fn project(b: &mut Bench, owner: Holder, tag: &str, others: &[Holder]) -> (Id, Place) {
        use core_project::{ProjectId, Revision, RevisionKind, Seats, SignedRevision, Slice};
        let project = ProjectId(id(tag));
        let place = Place {
            project: Axis::One(project.0),
            ..world()
        };
        let lead = PersonId(owner.id);
        let seats = Seats {
            lead: Some(lead),
            board: vec![lead],
            parents: vec![],
            members: std::iter::once(lead)
                .chain(others.iter().map(|who| PersonId(who.id)))
                .collect(),
        };
        let birth = SignedRevision::unsigned(
            Revision {
                project,
                kind: RevisionKind::Birth,
                follows: None,
                seats: core_project::normalized(&seats),
                goal: None,
                home_room: id("home"),
                place,
                slice: Slice::whole(),
                at: Moment(1),
            },
            lead,
        );
        let key = core_project::read::revision_key(project, birth.id());
        b.apply(
            owner.id,
            Batch::new().put(Draft::of(key, core_project::KIND_REVISION, place, &birth)),
        )
        .unwrap();
        let handed = core_project::Handed::new(&b.folded.people, [lead], false);
        let refresh = core_project::moves::refresh(&b.view(), project, &handed).unwrap();
        b.apply(owner.id, refresh).unwrap();
        (project.0, place)
    }

    fn select(
        b: &Bench,
        verb: &Name,
        actor: Holder,
        place: Place,
        args: &impl Serialize,
    ) -> core_pack_api::PowerRequirement {
        let (frame, cx) = b.framed(
            &registered(verb),
            actor,
            place,
            postcard::to_allocvec(args).unwrap(),
        );
        select_scope_power(verb, &cx, &b.view(), &frame, &b.facts()).unwrap()
    }

    #[test]
    fn a_link_checks_both_places_and_thread_power_is_bound_to_the_room() {
        use core_pack_api::PowerRequirement;
        let (mut b, owner) = release_bench();
        let helper = b.person("helper", PersonKind::Human);
        let outside = relationship("outside");
        let place = room_place();
        let here = b.room(owner, place);
        let (project, _) = project(&mut b, owner, "project", &[helper]);
        let pair = LinkRoomProject {
            room: here,
            project,
        };
        use_device(&mut b, helper);
        b.scope = None;
        let mut link = |at| {
            b.call_raw_as(
                &LINK_ROOM_PROJECT,
                helper,
                at,
                postcard::to_allocvec(&pair).unwrap(),
                explicit(None),
            )
        };
        assert_eq!(
            link(place).unwrap_err().word,
            core_project::words::UNKNOWN_PROJECT
        );
        let linked = link(world()).unwrap();
        assert_eq!(linked.acts.len(), 1);
        assert_eq!(linked.acts[0].kind, core_scope::acts::ACT_ROOM_LINKED);

        b.folded.rooted = false;
        b.signer = None;
        let key = RowKey::by_id(TABLE_ROOM, here);
        let bound = vec![(key.clone(), b.view().get(&key).unwrap().version())];
        assert_eq!(
            select(&b, &START_THREAD, owner, outside, &here),
            PowerRequirement::ordinary_bound(bound.clone())
        );
        assert_eq!(
            select(&b, &START_THREAD, helper, outside, &here),
            PowerRequirement::act_power_at(Reach::At(place), bound)
        );
    }

    #[test]
    fn granting_and_clearing_out_of_place_contact_sights_require_vault_authority() {
        use core_pack_api::PowerRequirement;
        let (mut b, owner) = release_bench();
        b.scope = None;
        let helper = b.person("helper", PersonKind::Human);
        let place = room_place();
        let contact = id("contact");
        let give = |place| ContactSights {
            contact,
            sights: vec![Sight {
                place,
                window: Window::ALWAYS,
                floor: level::PRIVATE,
            }],
        };
        let inside = give(facet(place, "inside"));
        let outside = give(relationship("outside"));
        let clear = ContactSights {
            contact,
            sights: vec![],
        };
        let required = |b: &Bench, sights: &ContactSights| {
            select(b, &GIVE_CONTACT_SCOPE, helper, place, sights)
        };
        assert_eq!(
            required(&b, &inside),
            PowerRequirement::act_power_bound(vec![])
        );
        assert_eq!(
            required(&b, &outside),
            PowerRequirement::act_power_at(Reach::Vault, vec![])
        );

        for sights in [&outside, &clear] {
            let err = b
                .call_raw_as(
                    &GIVE_CONTACT_SCOPE,
                    helper,
                    place,
                    postcard::to_allocvec(sights).unwrap(),
                    explicit(None),
                )
                .unwrap_err();
            assert_eq!(err.word, core_scope::words::NOT_THE_OWNER);
            assert_eq!(
                err.why,
                "giving contact sights outside the judged act place requires vault-wide authority"
            );
            b.call(&GIVE_CONTACT_SCOPE, owner, place, sights).unwrap();
            if !sights.sights.is_empty() {
                let key = RowKey::by_id(TABLE_CONTACT, contact);
                let existing = b.view().get(&key).unwrap();
                assert_eq!(
                    required(&b, &clear),
                    PowerRequirement::act_power_at(Reach::Vault, vec![(key, existing.version())])
                );
            }
        }
    }

    #[test]
    fn project_notices_count_only_current_people_in_the_covering_project() {
        let (mut b, owner) = release_bench();
        let active = b.person("active", PersonKind::Human);
        let former = b.person("former", PersonKind::Human);
        b.folded.people.put_out(&PersonId(former.id));
        opt_in(&mut b, owner);
        let basis = b.grant_basis(&owner);
        for (tag, members, notice) in [
            ("active", vec![active, former], true),
            ("former", vec![former], false),
        ] {
            let (_, parent) = project(&mut b, owner, tag, &members);
            let sink = facet(parent, "subproject");
            let src = source(&mut b, owner, tag, sink, level::PRIVATE);
            let req = preview(&src, sink);
            let out = invoke(&mut b, owner, basis.clone(), &req).unwrap();
            assert!(out.permitted);
            assert_eq!(out.presence_notice, notice);
            if notice {
                b.folded.people.put_out(&PersonId(active.id));
                assert!(
                    !invoke(&mut b, owner, basis.clone(), &req)
                        .unwrap()
                        .presence_notice
                );
            }
        }
    }

    fn source_refused(result: Result<ReleaseOutput, Refusal>) {
        let err = result.unwrap_err();
        assert_eq!(err.word, core_scope::words::RELEASE_UNAUTHORIZED);
        assert_eq!(err.why, "declared source is not authorized for release");
    }

    #[test]
    fn inaccessible_sources_and_ancestors_receive_the_same_denial() {
        use core_memory::lineage::{Lineage, SourceMark, lineage_key};
        use core_memory::marks::{ArchiveMark, Mark, archive_key_of, mark_key_of};
        use core_memory::shapes::{
            KIND_ARCHIVE_MARK, KIND_DELETE_MARK, KIND_LINEAGE, KIND_REDACTION_MARK, TABLE_RECORD,
        };
        let (mut b, owner) = release_bench();
        let place = room_place();
        let basis = b.grant_basis(&owner);
        let check = |b: &mut Bench, src: &SourceDependency| {
            invoke(b, owner, basis.clone(), &preview(src, place))
        };
        let line = |key: RowKey, mark| Lineage {
            written_from: BTreeSet::from([key.clone()]),
            sources: [(key, mark)].into(),
            sealed: None,
            kept_levels: Default::default(),
        };
        let redaction = |key: &RowKey, at| {
            Draft::of(
                mark_key_of(key),
                KIND_REDACTION_MARK,
                world(),
                &Mark::Redacted { at },
            )
        };
        let mut src = source(&mut b, owner, "derived", place, level::PRIVATE);
        assert!(check(&mut b, &src).unwrap().permitted);
        let mut missing = src.clone();
        missing.source_id = id("absent");
        missing.source_key = RowKey::by_id(TABLE_RECORD, missing.source_id);
        let before = b.view().seq();
        source_refused(check(&mut b, &missing));
        let publish = ReleaseInput {
            preview: false,
            ..preview(&missing, place)
        };
        source_refused(invoke(&mut b, owner, basis.clone(), &publish));
        assert_eq!(b.view().seq(), before);
        let mut mistimed = src.clone();
        mistimed.written = Moment(src.written.0 + 1);
        source_refused(check(&mut b, &mistimed));

        let ancestor = source(&mut b, owner, "ancestor", place, level::RESTRICTED);
        let dependency = line(
            ancestor.source_key.clone(),
            SourceMark::Seen {
                place,
                written: ancestor.written,
                level: level::RESTRICTED,
            },
        );
        let draft = Draft::of(
            lineage_key(&src.source_key),
            KIND_LINEAGE,
            place,
            &dependency,
        );
        b.apply(owner.id, Batch::new().put(draft)).unwrap();
        source_refused(check(&mut b, &src));
        src.placement.band = level::RESTRICTED;
        assert!(check(&mut b, &src).unwrap().permitted);
        b.apply(
            owner.id,
            Batch::new().put(redaction(&ancestor.source_key, b.now())),
        )
        .unwrap();
        source_refused(check(&mut b, &src));

        let mut write = |tag| source(&mut b, owner, tag, place, level::PRIVATE);
        let archived = write("archived");
        let deleted = write("deleted");
        let redacted = write("redacted");
        let corrupt = write("unreadable lineage");
        let unknown = write("unknown ancestor");
        let at = b.now();
        let archive = Draft::of(
            archive_key_of(&archived.source_key),
            KIND_ARCHIVE_MARK,
            place,
            &ArchiveMark { at },
        );
        let delete = Draft::of(
            mark_key_of(&deleted.source_key),
            KIND_DELETE_MARK,
            world(),
            &Mark::Deleted {
                at,
                by_retention: false,
                parts: vec![],
                kind: None,
            },
        );
        let redact = redaction(&redacted.source_key, at);
        let broken = Draft::new(
            lineage_key(&corrupt.source_key),
            KIND_LINEAGE,
            place,
            vec![0xff; 3],
        );
        let ancestor = Draft::of(
            lineage_key(&unknown.source_key),
            KIND_LINEAGE,
            place,
            &line(missing.source_key, SourceMark::Unknown),
        );
        for (mut src, draft) in [
            (archived, archive),
            (deleted, delete),
            (redacted, redact),
            (corrupt, broken),
            (unknown, ancestor),
        ] {
            assert!(check(&mut b, &src).unwrap().permitted);
            if draft.kind == KIND_REDACTION_MARK {
                src.placement.band = level::SEALED;
            }
            b.apply(owner.id, Batch::new().put(draft)).unwrap();
            source_refused(check(&mut b, &src));
        }
    }

    #[test]
    fn an_explicit_grant_still_checks_lineage_and_kept_readers() {
        use core_memory::holders::holders_key;
        use core_memory::lineage::{Lineage, SealCause, lineage_key};
        use core_memory::shapes::KIND_LINEAGE;
        use core_rows::conversation::{
            ConversationId, SessionId, TABLE_TURN, TurnBody, TurnId, turn_key,
        };
        use core_rows::memory::{Holders, KIND_HOLDERS};
        let (mut b, owner) = release_bench();
        let reader = b.person("helper", PersonKind::Human);
        let place = room_place();
        b.scope = Some(b.visible_to(reader, world(), level::RESTRICTED));
        let check = |b: &mut Bench, src: &SourceDependency| {
            invoke(b, reader, explicit(None), &preview(src, place))
        };
        let mut sealed = source(&mut b, owner, "sealed lineage", place, level::PRIVATE);
        let held = source(&mut b, owner, "held", place, level::PRIVATE);
        let lineage = Lineage {
            written_from: Default::default(),
            sources: Default::default(),
            sealed: Some(SealCause::SourceDropped),
            kept_levels: Default::default(),
        };
        let seal = Draft::of(
            lineage_key(&sealed.source_key),
            KIND_LINEAGE,
            place,
            &lineage,
        );
        let holders = Draft::of(
            holders_key(&held.source_key),
            KIND_HOLDERS,
            place,
            &Holders::of_writer(owner.id),
        );
        for (src, draft) in [(&sealed, seal), (&held, holders)] {
            assert!(check(&mut b, src).unwrap().permitted);
            b.apply(owner.id, Batch::new().put(draft)).unwrap();
            source_refused(check(&mut b, src));
        }
        sealed.placement.band = level::SEALED;
        source_refused(check(&mut b, &sealed));

        let turn = TurnBody {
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
        let source_key = turn_key(turn.conversation, TurnId(id("turn")));
        let draft = Draft::in_form(source_key.clone(), TABLE_TURN, place, &turn).unwrap();
        b.apply(owner.id, Batch::new().put(draft)).unwrap();
        let row = b.view().get(&source_key).unwrap();
        let src = SourceDependency {
            source_key,
            source_id: id("turn"),
            content_hash: row.version(),
            placement: Placement {
                place,
                band: level::PRIVATE,
            },
            written: row.stamp.when,
        };
        source_refused(check(&mut b, &src));
        b.scope = Some(b.visible_to(owner, world(), level::SEALED));
        let basis = b.grant_basis(&owner);
        for src in [&sealed, &held, &src] {
            assert!(
                invoke(&mut b, owner, basis.clone(), &preview(src, place))
                    .unwrap()
                    .permitted
            );
        }
    }

    #[test]
    fn a_later_joiner_in_a_covering_room_or_thread_clamps_same_place_release() {
        let (mut b, owner) = release_bench();
        let helper = b.person("helper", PersonKind::Human);
        let newcomer = b.person("newcomer", PersonKind::Human);
        let parent = room_place();
        let room_id = b.room(owner, parent);
        let private = relationship("private");
        let thread_id = b.thread(owner, private, room_id);
        for (tag, place) in [("room", parent), ("thread", private)] {
            let sink = facet(place, "narrow");
            let src = source(&mut b, owner, tag, sink, level::PRIVATE);
            let req = preview(&src, sink);
            b.scope = Some(b.visible_to(helper, world(), level::RESTRICTED));
            assert!(invoke(&mut b, helper, role(None), &req).unwrap().permitted);
            b.scope = None;
            if place == parent {
                b.join_room(owner, place, room_id, newcomer, History::FromNow);
            } else {
                b.join_thread(owner, place, thread_id, newcomer, History::FromNow);
            }
            assert!(b.now() > src.written);
            b.scope = Some(b.visible_to(helper, world(), level::RESTRICTED));
            denied(invoke(&mut b, helper, role(None), &req));
        }
    }

    #[test]
    fn release_sink_present_readers_intersects_narrower_overlapping_thread() {
        let sink = relationship("parent");
        let sub = facet(sink, "sub");
        let cross = Place {
            project: Axis::One(id("axis")),
            ..world()
        };
        assert!(sub.is_inside(&sink) && !sink.is_inside(&sub));
        assert!(
            cross.stricter(&sink).is_some() && !cross.is_inside(&sink) && !sink.is_inside(&cross)
        );
        for overlap in [sub, cross] {
            let (mut b, _) = release_bench();
            let alice = b.person("alice", PersonKind::Human);
            let bob = b.person("bob", PersonKind::Human);
            b.scope = Some(b.visible_to(alice, world(), level::RESTRICTED));
            let wide_room = b.room(alice, world());
            let host_place = Place {
                project: Axis::One(id("host")),
                ..relationship("host")
            };
            let host = b.room(alice, host_place);
            let src = source(&mut b, alice, "source", sink, level::PRIVATE);
            let req = preview(&src, sink);
            b.join_room(alice, world(), wide_room, bob, History::FromNow);
            assert!(b.now() > src.written);

            let wide = b.thread(alice, sink, host);
            b.join_thread(alice, sink, wide, bob, History::Full);
            b.scope = Some(b.visible_to(alice, world(), level::RESTRICTED));
            assert!(invoke(&mut b, alice, role(None), &req).unwrap().permitted);
            let narrow = b.thread(alice, overlap, host);
            denied(invoke(&mut b, alice, role(None), &req));
            b.join_thread(alice, overlap, narrow, bob, History::FromNow);
            assert!(b.now() > src.written);
            denied(invoke(&mut b, alice, role(None), &req));
        }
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
