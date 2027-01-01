//! Shared pins through the real Gate, with a room made by Scope and notes kept by Memory.

#[path = "board/fixtures.rs"]
mod fixtures;
#[path = "board/room.rs"]
mod room;

use core_gate::core_body::part_a::memory::ARCHIVE;
use core_pack_api::decls::people::PersonId;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use fixtures::{home, note, step};
use pack_context_board::forms::{Frame, Part, RoomPin, RoomPinPutArgs};
use pack_context_board::{kinds, verbs};
use proofs_host::{Vault, done, models::id, refused};
use room::{hosted, pins, place, signed};

fn setup() -> (Vault, PersonId, Place, RoomPinPutArgs) {
    let mut vault = hosted();
    let at = place("workshop");
    let room = vault.make_room(at, &[]);
    let args = RoomPinPutArgs {
        room,
        row: note(&mut vault, "tool list", at),
        reason: "needed for repairs".into(),
    };
    let ada = vault.let_in_by_account("Ada", Some(home()));
    vault.add_to_room(at, room, ada);
    (vault, ada, at, args)
}

fn stored_pins(vault: &mut Vault) -> Vec<(RowKey, Row)> {
    vault
        .rows_and_reopen()
        .into_iter()
        .filter(|(k, _)| k.table == kinds::ROOM_PIN)
        .collect()
}

#[test]
fn memory_refuses_a_hidden_source_and_a_pin_cannot_make_it_readable() {
    let (mut vault, ada, at, mut args) = setup();
    let east = Place::whole_world(id("east"));
    args.row = note(&mut vault, "tool list", east);
    let hidden = vault.signed_in(ada, verbs::ROOM_PIN_PUT, &args, at);
    assert_eq!(refused(hidden).word.as_str(), "memory.source_not_shown");
    assert!(stored_pins(&mut vault).is_empty());

    // The room maker can see both worlds, but the other member still sees no such pin.
    let pin: RoomPin = vault.owner(verbs::ROOM_PIN_PUT, &args, at);
    let rows = stored_pins(&mut vault);
    assert_eq!(rows.len(), 1);
    let row = &rows[0].1;
    assert_eq!(row.place, at);
    assert_eq!(row.kind, kinds::ROOM_PIN);
    assert_eq!(row.read_in_form::<RoomPin>().unwrap(), pin);
    let build = step("hidden", Part::State, None);
    let built: Frame = signed(&mut vault, ada, verbs::FRAME_BUILD, &build, at);
    assert!(!built.sections.iter().any(|s| s.key == "pins"));
    assert!(!built.state_text.contains(&args.reason));
}

// Loss: any room member reading the room's pins gets the key, reason and byline of a pin on a row they may not read.
#[test]
fn a_pin_of_a_row_the_reader_may_not_read_is_left_out_whole() {
    let (mut vault, ada, at, args) = setup();
    let visible: RoomPin = signed(&mut vault, ada, verbs::ROOM_PIN_PUT, &args, at);
    let east = Place::whole_world(id("east"));
    let hidden = RoomPinPutArgs {
        room: args.room,
        row: note(&mut vault, "tool list", east),
        reason: "east only".into(),
    };
    let _: RoomPin = vault.owner(verbs::ROOM_PIN_PUT, &hidden, at);
    // A pin of a row in Ada's world, archived after the pin: the Gate still gives her the pin row, her view no longer gives the pinned row.
    let kept = RoomPinPutArgs {
        room: args.room,
        row: note(&mut vault, "tool list", at),
        reason: "kept only".into(),
    };
    let _: RoomPin = vault.owner(verbs::ROOM_PIN_PUT, &kept, at);
    done(vault.call_at(None, ARCHIVE, &kept.row, at), &ARCHIVE);
    assert_eq!(pins(&mut vault, ada, at, args.room), [visible]);
}
