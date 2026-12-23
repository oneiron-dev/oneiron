//! Filler for the `talk.room` port (`talk.room.standing`): answers whether a person is currently in
//! a room at the call's place, and how `talk.carry` stands at this place.

use super::{Call, carrier, done};
use crate::forms::{CarryStanding, RoomStandingAnswer, RoomStandingAsk};
use crate::keys;
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::{SetBy, place_key};
use core_pack_api::rows::store::Batch;

fn carry_standing(call: &Call<'_>) -> CarryStanding {
    let Ok(decided) = call.core.setting_decided(&keys::CARRY) else {
        return CarryStanding::Invalid;
    };
    if decided.by.is_empty() {
        return CarryStanding::NotSet;
    }
    if decided.mark != SetBy::Risky || decided.by.len() != 1 || decided.by[0].acts.len() != 1 {
        return CarryStanding::Invalid;
    }
    let Some(act) = carrier::verify_owner_revision_for(call, &keys::CARRY, &decided.value) else {
        return CarryStanding::Invalid;
    };
    let Some(map) = decided.value.as_map() else {
        return CarryStanding::Invalid;
    };
    let key = place_key(&call.cx.place);
    let Some(raw_entry) = map.get(&key) else {
        return CarryStanding::Invalid;
    };
    let Some(entry) = carrier::parse_entry(raw_entry) else {
        return CarryStanding::Invalid;
    };
    if carrier::room_duplicated_in_map(map, &key, entry.room) {
        return CarryStanding::Invalid;
    }
    CarryStanding::Good {
        act,
        room: entry.room,
        lead: entry.lead,
    }
}

pub(super) fn standing(call: &Call<'_>, ask: RoomStandingAsk) -> Result<Answer, Refusal> {
    let in_room = call.core.room_has_member(ask.room, ask.person);
    let carry = carry_standing(call);
    Ok(done(&RoomStandingAnswer { in_room, carry }, Batch::new()))
}
