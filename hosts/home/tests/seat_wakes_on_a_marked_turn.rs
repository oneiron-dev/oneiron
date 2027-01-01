//! Both turn and message reactions must leave the wake words unchanged.
use crate::seat_window_support::{SEAT_PACKS, SeatWindowVault, room::Room, text_joined};
use pack_agent_dispatch::verbs::{ADVANCE, WAKE};
use pack_agent_loop::verbs::WINDOW;
use pack_talk::forms::End::Complete;
use serde_json::json;

#[test]
fn a_marked_turn_wakes_a_seat_with_its_words() {
    let vault = SeatWindowVault::new("world-marked-wake-seat", 200_000);
    let place = vault.place;
    vault.slot.push_text_reply("```");
    let mut host = vault.open();
    vault.serve(&mut host, |door| {
        door.install(SEAT_PACKS);
        door.configure_scripted_model(place);
        let seat = door.enrol_agent("marked-seat", place, &[WAKE, ADVANCE, WINDOW]);
        let room = Room::new(door, place);
        room.add(door, &seat, "Full");
        let prior = room.post(door, None, None, Complete, &["the turn before the wake"]);
        let wake = room.post(
            door,
            Some(prior.turn),
            None,
            Complete,
            &["wake on these words"],
        );
        for post in [&prior, &wake] {
            for message in [None, Some(post.messages[0])] {
                let on = json!({"room":room.id,"turn":post.turn,"message":message,"mark":"👍"});
                let put = door.owner_call_done("talk.reaction.put", Some(place), on);
                assert_eq!(put["output"], json!({"stands":true,"written":true}));
            }
        }
        for expected in [0, 1] {
            let tried =
                door.cli_advance_stdin(&seat, place, &room.request(wake.turn, expected), None);
            assert!(tried.is_done(), "{tried:?}");
        }
    });
    let sent = vault.slot.captured();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        text_joined(&sent[0].messages[1]),
        "Task:\nwake on these words"
    );
    host.close();
}
