//! Hosted members use individual sign-ins. The owner grants access independently at the place and the room.
use crate::fixtures::{build, home};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::people::PersonId;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use pack_context_board::forms::{RoomPin, RoomPinPutArgs, RoomPinReadArgs, RoomPins};
use pack_context_board::verbs::ROOM_PIN_READ;
use proofs_host::{Vault, decode, done, models::id};
use serde::{Serialize, de::DeserializeOwned};

pub fn hosted() -> Vault {
    let mut vault = Vault::open_hosted(build(pack_context_board::body()));
    for declaration in vault.build.compiled.clone() {
        vault.install(&declaration);
    }
    vault.never_ask_for_reversible_work();
    vault
}

pub fn place(label: &str) -> Place {
    Place {
        relationship: Axis::One(id(label)),
        ..home()
    }
}

#[track_caller]
pub fn signed<T: Serialize, O: DeserializeOwned>(
    v: &mut Vault,
    who: PersonId,
    verb: Name,
    args: &T,
    at: Place,
) -> O {
    let answer = v.signed_in(who, verb.clone(), args, at);
    decode(&done(answer, &verb).0)
}

pub fn room_pin(room: Id, row: RowKey, reason: &str) -> RoomPinPutArgs {
    RoomPinPutArgs {
        room,
        row,
        reason: reason.into(),
    }
}

pub fn pins(v: &mut Vault, who: PersonId, at: Place, room: Id) -> Vec<RoomPin> {
    let found: RoomPins = signed(v, who, ROOM_PIN_READ, &RoomPinReadArgs { room }, at);
    found.pins
}
