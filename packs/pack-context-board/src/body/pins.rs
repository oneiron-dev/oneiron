//! Personal and room pins name the pinned row as their source. Only readers of that row see
//! the pin, and an erase of the row takes the pin with it.

use super::{Call, unreadable};
use crate::forms::{
    PinArgs, PinRef, Pinned, RoomPin, RoomPinDropArgs, RoomPinDropped, RoomPinPolicy,
    RoomPinPolicyReadArgs, RoomPinPolicySetArgs, RoomPinPutArgs, RoomPinReadArgs, RoomPins,
};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Moment, Place, Window};
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey};
use core_pack_api::{ActInput, InnerCall, READ_ROSTER, ScopeRoster, ScopeRosterQuery};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The most bytes of a pin's reason: a ceiling in code.
pub const REASON_MAX_BYTES: usize = 512;
/// The most pins of one reader a frame shows: a ceiling in code.
pub const PINS_SHOWN_MAX: usize = 64;

const PURPOSE_PIN: Purpose = Purpose::new("board.pin");
const PURPOSE_ROOM_PIN: Purpose = Purpose::new("board.room_pin");
const READ_ROOMS: Name = Name::new("scope.read_rooms");

/// The stored form of a `board.pin` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PinRow {
    pub row: RowKey,
    pub reason: String,
}

/// A pin's key: the pinner, then `/`, then the fingerprint of the place and of the pinned row's key. One pin of
/// one row by one reader at one place.
fn key(call: &Call<'_>, row: &RowKey) -> RowKey {
    let place = postcard::to_allocvec(&call.cx.place).expect("plain data");
    let of_row = Id::of(PURPOSE_PIN, &[&place, row.table.as_str().as_bytes(), &row.key]);
    RowKey::new(kinds::PIN, [call.cx.for_whom.id.to_stored().as_slice(), b"/", of_row.to_stored().as_slice()].concat())
}

pub(crate) fn put(call: &Call<'_>, pin: PinArgs) -> Result<(Pinned, Batch), Refusal> {
    if pin.reason.len() > REASON_MAX_BYTES {
        return Err(unreadable("a pin's reason of more than 512 bytes"));
    }
    let key = key(call, &pin.row);
    let draft = Draft::in_form(key, kinds::PIN, call.cx.place, &PinRow { row: pin.row.clone(), reason: pin.reason }).map_err(|_| unreadable("the pin row"))?;
    // Memory refuses a source the act is not shown: a pin is put only on a row the caller may already read.
    let batch = call.core.memory().put_table_row(call.view, call.kind(&kinds::PIN), &call.writer(), draft, std::slice::from_ref(&pin.row))?;
    Ok((Pinned { row: pin.row }, batch))
}

pub(crate) fn drop(call: &Call<'_>, pin: PinRef) -> (Pinned, Batch) {
    let key = key(call, &pin.row);
    let batch = if call.own_row(&key).is_some() { Batch::new().delete(key) } else { Batch::new() };
    (Pinned { row: pin.row }, batch)
}

/// One entry of `scope.read_rooms`. The roster itself does not carry the room's place.
#[derive(Deserialize)]
struct ScopeRoom {
    room: Id,
    place: Place,
    in_now: bool,
}

fn not_in_room() -> Refusal {
    Refusal::new(words::NOT_IN_ROOM, "no current room membership at this place")
}

fn read_scope<T: DeserializeOwned>(
    call: &Call<'_>,
    verb: &Name,
    args: Vec<u8>,
) -> Result<T, Refusal> {
    let input = ActInput {
        args,
        ..ActInput::default()
    };
    match call.core.call_verb(verb, &input.encode()) {
        InnerCall::Done(bytes) => postcard::from_bytes(&bytes).map_err(|_| not_in_room()),
        InnerCall::Refused(refusal) => Err(refusal),
        _ => Err(not_in_room()),
    }
}

/// The current membership of `for_whom` at the room's exact place, not the agent's role.
struct RoomMember {
    room: Id,
    place: Place,
    manager: bool,
}

fn room_member(call: &Call<'_>, room: Id) -> Result<RoomMember, Refusal> {
    let query = ScopeRosterQuery {
        of: room,
        within: Window::ALWAYS,
        labels: false,
    };
    let args = postcard::to_allocvec(&query).expect("plain data");
    let roster: Option<ScopeRoster> = read_scope(call, &READ_ROSTER, args)?;
    let roster = roster
        .filter(|r| r.of == room && !r.private_thread)
        .ok_or_else(not_in_room)?;
    let principal = call.cx.for_whom.person_id().ok_or_else(not_in_room)?;
    let member = roster
        .member(&principal)
        .filter(|m| m.in_now)
        .ok_or_else(not_in_room)?;
    // The Gate checks both grants. A different actor must actually be an agent.
    let actor = call.cx.actor.id;
    if actor != principal && !roster.member(&actor).is_some_and(|m| m.agent) {
        return Err(not_in_room());
    }
    // Scope also allows a read from a wider place. Never write the pin there.
    let rooms: Vec<ScopeRoom> = read_scope(call, &READ_ROOMS, Vec::new())?;
    let place = rooms
        .into_iter()
        .find(|r| r.room == room && r.place == call.cx.place)
        .map(|r| r.place)
        .ok_or_else(not_in_room)?;
    Ok(RoomMember {
        room,
        place,
        manager: matches!(
            member.role.as_ref().map(Name::as_str),
            Some("scope.room_role.owner" | "scope.room_role.admin")
        ),
    })
}

impl RoomMember {
    fn require_manager(&self) -> Result<(), Refusal> {
        if self.manager {
            Ok(())
        } else {
            Err(Refusal::new(
                words::NOT_ROOM_MANAGER,
                "only the room's owner or an admin may do this",
            ))
        }
    }

    fn policy_key(&self) -> RowKey {
        RowKey::by_id(kinds::ROOM_PIN_POLICY, self.room)
    }

    fn policy(&self, call: &Call<'_>) -> Result<RoomPinPolicy, Refusal> {
        let Some(row) = call.own_row(&self.policy_key()) else {
            return Ok(RoomPinPolicy {
                room: self.room,
                managers_only: false,
            });
        };
        let policy = row
            .read_in_form::<RoomPinPolicy>()
            .map_err(|_| unreadable("the room pin policy"))?;
        if row.place != self.place || policy.room != self.room {
            return Err(not_in_room());
        }
        Ok(policy)
    }
}

pub(crate) fn read_policy(
    call: &Call<'_>,
    args: RoomPinPolicyReadArgs,
) -> Result<RoomPinPolicy, Refusal> {
    room_member(call, args.room)?.policy(call)
}

pub(crate) fn set_policy(
    call: &Call<'_>,
    args: RoomPinPolicySetArgs,
) -> Result<(RoomPinPolicy, Batch), Refusal> {
    let member = room_member(call, args.room)?;
    member.require_manager()?;
    let policy = RoomPinPolicy {
        room: args.room,
        managers_only: args.managers_only,
    };
    let draft = Draft::in_form(
        member.policy_key(),
        kinds::ROOM_PIN_POLICY,
        member.place,
        &policy,
    )
    .map_err(|_| unreadable("the room pin policy"))?;
    Ok((policy, Batch::new().put(draft)))
}

fn room_key(room: Id, row: &RowKey) -> RowKey {
    let target = Id::of(PURPOSE_ROOM_PIN, &[row.table.as_str().as_bytes(), &row.key]);
    let key = [room.to_stored().as_slice(), b"/", target.to_stored().as_slice()].concat();
    RowKey::new(kinds::ROOM_PIN, key)
}

fn room_pin_editor(call: &Call<'_>, room: Id) -> Result<RoomMember, Refusal> {
    let member = room_member(call, room)?;
    if member.policy(call)?.managers_only {
        member.require_manager()?;
    }
    Ok(member)
}

pub(crate) fn put_room_pin(
    call: &Call<'_>,
    args: RoomPinPutArgs,
) -> Result<(RoomPin, Batch), Refusal> {
    if args.reason.len() > REASON_MAX_BYTES {
        return Err(unreadable("a pin's reason of more than 512 bytes"));
    }
    let member = room_pin_editor(call, args.room)?;
    let pinned_by = call.cx.for_whom.id;
    let actor = call.cx.actor.id;
    let pin = RoomPin {
        room: args.room,
        row: args.row,
        reason: args.reason,
        pinned_by,
        via_agent: (actor != pinned_by).then_some(actor),
        pinned_at: call.cx.at,
    };
    let key = room_key(pin.room, &pin.row);
    let draft = Draft::in_form(key, kinds::ROOM_PIN, member.place, &pin)
        .map_err(|_| unreadable("the room pin"))?;
    let batch = call.core.memory().put_table_row(
        call.view,
        call.kind(&kinds::ROOM_PIN),
        &call.writer(),
        draft,
        std::slice::from_ref(&pin.row),
    )?;
    Ok((pin, batch))
}

pub(crate) fn drop_room_pin(
    call: &Call<'_>,
    args: RoomPinDropArgs,
) -> Result<(RoomPinDropped, Batch), Refusal> {
    room_pin_editor(call, args.room)?;
    let key = room_key(args.room, &args.row);
    let was_there = call.own_row(&key).is_some();
    let batch = if was_there {
        Batch::new().delete(key)
    } else {
        Batch::new()
    };
    let dropped = RoomPinDropped {
        room: args.room,
        row: args.row,
        was_there,
    };
    Ok((dropped, batch))
}

/// `board.room_pin.read`: the room's own list, for a current member at the room's place. A pin is
/// shown only while this reader's view gives its pinned row; any other is left out whole (no row,
/// reason or byline). Reading the list grants no access to a pinned row.
pub(crate) fn read_room(call: &Call<'_>, args: RoomPinReadArgs) -> Result<RoomPins, Refusal> {
    room_member(call, args.room)?;
    let prefix = [args.room.to_stored().as_slice(), b"/"].concat();
    let mut pins: Vec<RoomPin> = call
        .own_rows(&kinds::ROOM_PIN, &prefix)
        .into_iter()
        .filter_map(|(_, row)| row.read_in_form::<RoomPin>().ok())
        .filter(|pin| pin.room == args.room && call.view.get(&pin.row).is_some())
        .collect();
    pins.sort_by(|a, b| pin_order(a).cmp(&pin_order(b)));
    Ok(RoomPins {
        room: args.room,
        pins,
    })
}

/// The order of a room's list: the oldest pin first, then by the pinned row's table and key.
fn pin_order(pin: &RoomPin) -> (Moment, &str, &[u8]) {
    (pin.pinned_at, pin.row.table.as_str(), &pin.row.key)
}

/// The Gate filters pins by source visibility. Also keep the shared list in its room:
/// a grant reaching the whole place does not itself make the reader a room member.
fn shared(call: &Call<'_>) -> impl Iterator<Item = PinRow> {
    let rooms: Vec<ScopeRoom> = read_scope(call, &READ_ROOMS, Vec::new()).unwrap_or_default();
    rooms
        .into_iter()
        .filter(|room| room.in_now)
        .flat_map(move |room| call.own_rows(&kinds::ROOM_PIN, &room.room.to_stored()))
        .filter_map(|(_, row)| row.read_in_form::<RoomPin>().ok())
        .map(|pin| PinRow {
            row: pin.row,
            reason: pin.reason,
        })
}

/// Personal pins first, then room pins, in key order under the same frame ceiling.
pub(crate) fn shown(call: &Call<'_>) -> Vec<(PinRow, Row)> {
    let prefix = [call.cx.for_whom.id.to_stored().as_slice(), b"/"].concat();
    call.own_rows(&kinds::PIN, &prefix)
        .into_iter()
        .filter_map(|(_, row)| row.read_in_form::<PinRow>().ok())
        .chain(shared(call))
        .filter_map(|pin| call.view.get(&pin.row).map(|row| (pin, row)))
        .take(PINS_SHOWN_MAX)
        .collect()
}
