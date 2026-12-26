//! Dropping a shared pin through the Gate changes only that room's entry.

use core_gate::core_body::part_a::scope::{self, History, Nothing, RoomAdd, RoomMember};
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::people::PersonId;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use pack_context_board::forms::{
    RoomPin, RoomPinDropArgs, RoomPinPutArgs, RoomPinReadArgs, RoomPins,
};
use pack_context_board::verbs::{ROOM_PIN_DROP, ROOM_PIN_PUT, ROOM_PIN_READ};
use pack_context_board::{body, declaration, words};
use proofs_host::{Build, Vault, decode, done, refused};
use proofs_test_client::forms::{PutArgs, PutOutput};
use proofs_test_client::verbs::PUT;
use serde::Serialize;

fn id(label: &str) -> Id {
    Id::of(
        Purpose::new("board.room_pin_drop_test"),
        &[label.as_bytes()],
    )
}

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn place(label: &str) -> Place {
    Place {
        relationship: Axis::One(id(label)),
        ..home()
    }
}

fn setup() -> Vault {
    let build = Build::default().with_pack(declaration(), body()).with_pack(
        proofs_test_client::declaration(),
        proofs_test_client::body(),
    );
    let mut vault = Vault::open_hosted(build);
    vault.install(&declaration());
    vault.install(&proofs_test_client::declaration());
    vault.never_ask_for_reversible_work();
    vault
}

fn scope_move(vault: &mut Vault, at: Place, verb: Name, args: &impl Serialize) -> CallAnswer {
    let input = ActInput {
        place: Some(at),
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    };
    vault.owner_frame(verb, input, at)
}

fn room(vault: &mut Vault, at: Place, members: &[(PersonId, Option<Name>)]) -> Id {
    let made = scope_move(vault, at, scope::MAKE_ROOM, &Nothing);
    let room = decode(&done(made, &scope::MAKE_ROOM).0);
    for (who, role) in members {
        let add = RoomAdd {
            room,
            who: who.0,
            history: History::Full,
            role: role.clone(),
        };
        let added = scope_move(vault, at, scope::ADD_TO_ROOM, &add);
        vault.done_or_confirmed(added, &scope::ADD_TO_ROOM);
    }
    room
}

fn note(vault: &mut Vault) -> RowKey {
    let args = PutArgs {
        text: "tool list".into(),
    };
    let put: PutOutput = vault.owner(PUT, &args, home());
    record_key(RecordId(put.note))
}

fn pin(vault: &mut Vault, who: PersonId, at: Place, target: &RoomPinDropArgs) -> RoomPin {
    let args = RoomPinPutArgs {
        room: target.room,
        row: target.row.clone(),
        reason: "for repairs".into(),
    };
    let answer = vault.signed_in(who, ROOM_PIN_PUT, &args, at);
    decode(&done(answer, &ROOM_PIN_PUT).0)
}

fn read(vault: &mut Vault, who: PersonId, at: Place, room: Id) -> Vec<RoomPin> {
    let answer = vault.signed_in(who, ROOM_PIN_READ, &RoomPinReadArgs { room }, at);
    decode::<RoomPins>(&done(answer, &ROOM_PIN_READ).0).pins
}

#[test]
fn a_member_at_the_wrong_place_or_no_longer_in_the_room_cannot_drop_a_pin() {
    let mut vault = setup();
    let ada = vault.let_in_by_account("Ada", Some(home()));
    let bea = vault.let_in_by_account("Bea", Some(home()));
    let at = place("workshop");
    let room = room(&mut vault, at, &[(ada, None), (bea, None)]);
    let target = RoomPinDropArgs {
        room,
        row: note(&mut vault),
    };
    let shared = pin(&mut vault, ada, at, &target);
    for wrong in [home(), place("lab")] {
        let answer = vault.signed_in(bea, ROOM_PIN_DROP, &target, wrong);
        assert_eq!(refused(answer).word, words::NOT_IN_ROOM);
    }
    let remove = RoomMember { room, who: bea.0 };
    let removed = scope_move(&mut vault, at, scope::REMOVE_FROM_ROOM, &remove);
    vault.done_or_confirmed(removed, &scope::REMOVE_FROM_ROOM);
    let former = vault.signed_in(bea, ROOM_PIN_DROP, &target, at);
    assert_eq!(refused(former).word, words::NOT_IN_ROOM);
    assert_eq!(read(&mut vault, ada, at, room), [shared]);
}
