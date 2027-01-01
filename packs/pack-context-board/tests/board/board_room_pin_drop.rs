//! Dropping a shared pin through the Gate changes only that room's entry.

use crate::fixtures::{home, note};
use crate::room::{hosted, pins, place, signed};
use core_gate::core_body::part_a::scope::{REMOVE_FROM_ROOM, RoomMember};
use pack_context_board::forms::{RoomPin, RoomPinDropArgs, RoomPinPutArgs};
use pack_context_board::verbs::{ROOM_PIN_DROP, ROOM_PIN_PUT};
use pack_context_board::words;
use proofs_host::refused;

#[test]
fn a_member_at_the_wrong_place_or_no_longer_in_the_room_cannot_drop_a_pin() {
    let mut vault = hosted();
    let ada = vault.let_in_by_account("Ada", Some(home()));
    let bea = vault.let_in_by_account("Bea", Some(home()));
    let at = place("workshop");
    let room = vault.make_room(at, &[ada, bea]);
    let target = RoomPinDropArgs {
        room,
        row: note(&mut vault, "tool list", home()),
    };
    let put = RoomPinPutArgs {
        room,
        row: target.row.clone(),
        reason: "for repairs".into(),
    };
    let shared: RoomPin = signed(&mut vault, ada, ROOM_PIN_PUT, &put, at);
    for wrong in [home(), place("lab")] {
        let answer = vault.signed_in(bea, ROOM_PIN_DROP, &target, wrong);
        assert_eq!(refused(answer).word, words::NOT_IN_ROOM);
    }
    let remove = RoomMember { room, who: bea.0 };
    let removed = vault.call_at(None, REMOVE_FROM_ROOM, &remove, at);
    vault.done_or_confirmed(removed, &REMOVE_FROM_ROOM);
    let former = vault.signed_in(bea, ROOM_PIN_DROP, &target, at);
    assert_eq!(refused(former).word, words::NOT_IN_ROOM);
    assert_eq!(pins(&mut vault, ada, at, room), [shared]);
}
