//! A seat that wakes on a turn of a room reads its words and its branch from Talk, and Talk gives each turn with the
//! marks that stand on it. A mark says nothing of a wake: a marked turn wakes a seat, and goes to its model, as a turn
//! nobody marked does (`seat_wakes_on_a_talk_turn.rs`).

mod seat_window_support;

use seat_window_support::SeatWindowVault;
use serde_json::{Value, json};

#[test]
fn a_marked_turn_wakes_a_seat_with_its_words() {
    let vault = SeatWindowVault::new("world-marked-wake-seat", 200_000);
    let place = vault.place;
    vault.slot.push_text_reply("```");
    let mut host = vault.open();

    vault.serve(&mut host, |door| {
        door.install_objective_28_packs();
        door.configure_scripted_model(place);
        let powers = [
            pack_agent_dispatch::verbs::WAKE,
            pack_agent_dispatch::verbs::ADVANCE,
            pack_agent_loop::verbs::WINDOW,
        ];
        let seat = door.enrol_agent("marked-seat", place, &powers);
        let owner = |verb: &str, args: Value| {
            door.owner_call_done(verb, Some(place), args)["output"].clone()
        };

        let room = owner("scope.make_room", Value::Null);
        let member = json!({"room": room, "who": seat.person, "history": "Full", "role": null});
        owner("scope.add_to_room", member);
        let post = |head: &Value, words: &str| {
            let placing = json!({"room": room, "head": head, "addressed": []});
            let parts = json!([{"text": words}]);
            let args = json!({"placing": placing, "parts": parts, "end": "Complete"});
            owner("talk.turn.post", args)
        };
        let before = post(&Value::Null, "the turn before the wake");
        let wake = post(&before["turn"], "wake on these words");
        let mark = |turn: &Value, message: &Value| {
            let on = json!({"room": room, "turn": turn, "message": message, "mark": "👍"});
            let put = owner("talk.reaction.put", on);
            assert_eq!(put, json!({"stands": true, "written": true}));
        };
        // Each turn as a whole and its message: every place where Talk's bytes hold marks.
        for turn in [&before, &wake] {
            mark(&turn["turn"], &Value::Null);
            mark(&turn["turn"], &turn["messages"][0]);
        }

        // The first try proves the wake and its branch. The second reads both again and asks the model.
        for expected in [0, 1] {
            let room_turn = json!({"room": room, "turn": wake["turn"]});
            let input = json!({"wake": {"Room": room_turn}, "expected": expected}).to_string();
            let at = serde_json::to_string(&place).expect("place json");
            let args = ["call", "dispatch.advance", "--place", &at, "--args-stdin"];
            let tried = door.cli_as_agent(&seat, &args, input.as_bytes());
            assert!(tried.is_done(), "try {expected}: {tried:?}");
        }
    });

    let sent = vault.slot.captured();
    assert_eq!(sent.len(), 1, "the second try asks the model once");
    assert_eq!(
        sent[0].messages[1].text_joined(),
        "Task:\nwake on these words"
    );
}
