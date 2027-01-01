//! An answer in a room is linked to the ask it answers: in the page, in the turn and in the asker's next openings,
//! where the answers stand whole, in order, before what is recalled, until a turn of the asker's has ended. Who came
//! to the room after the ask is told of no link.
use crate::kept::Desk;
use proofs_host::program::{Home, Seat, text, with};
use proofs_host::seats::shows;
use proofs_host::shows;
use serde_json::{Value, json};

fn turn(home: &Home, seat: &Seat, room: &Value, turn: &Value) -> Value {
    home.by(seat, "talk.read.turn", json!({"room": room, "turn": turn}))["turn"].take()
}

#[test]
fn linked_room_answers() {
    let desk = Desk::new();
    let (home, lead, room) = (&desk.home, &desk.seat, &desk.room);
    let late = home.seat("late");
    home.member(&late);

    let answer = |root: &Value, message: &Value, words: &str| {
        let mut post = home.post(room, words, json!([{"Person":lead.id}]));
        let link = json!({"thread":root, "head":root,"answers":message});
        post["placing"] = with(&post["placing"], link);
        home.owner("talk.turn.post", post)["turn"].take()
    };
    let linked = |seat: &Seat, id: &Value, expected: Value| {
        let args =
            json!({"room": room, "order": "NewestFirst", "after": null, "rows": 1, "limit": 0});
        let page = home.by(seat, "talk.read.room", args);
        shows(&page["turn_headers"][0], expected.clone());
        shows(&turn(home, seat, room, id), expected);
    };

    let owner = json!([{"Person": home.first_person()}]);
    let mut post = home.post(room, "Which colour? Blue?", owner);
    post["parts"] = json!([{"text": "Which colour? Blue?", "quote": null}, {"text": "And the border?", "quote": null}]);
    let ask = &home.by(lead, "talk.turn.post", post);

    let words = "Use blue.\n\nKeep the white border.";
    let carried = |words: &str| {
        let args = json!({"room":room,"ask":ask["turn"],"text":words});
        home.owner("talk.turn.carry_answer", args)["turn"].take()
    };
    let first = answer(&ask["turn"], &ask["messages"][0], words);
    let link = json!({"message": ask["messages"][0], "turn": ask["turn"], "author": lead.id});
    linked(lead, &first, json!({"turn":first,"answered":link}));

    let start = || home.briefing(lead, room, "paint", "blue");
    let count = |shown: &str, n: usize| {
        let line = format!("the answers to your asks and requests ({n})");
        assert_eq!(shown.contains("the answers to your asks"), n > 0, "{shown}");
        assert!(n == 0 || shown.contains(&line), "{shown}");
    };
    let byline = |turn: &Value| {
        format!(
            "- the answer to your ask {}: turn {}",
            text(&ask["turn"]),
            text(turn)
        )
    };
    for shown in [start(), start()] {
        count(&shown, 1);
        assert!(
            shown.contains("  | Use blue.\n  | \n  | Keep the white border."),
            "{shown}"
        );
        let (answers, recalled) = shown.split_once("\nrecalled:\n").unwrap();
        assert!(answers.contains(&byline(&first)), "{shown}");
        // The Owner's words, first of all, give the answer too: its own block holds it once, the recall never.
        let (_, block) = answers
            .split_once("the answers to your asks and requests (")
            .unwrap();
        assert_eq!(block.matches("Use blue.").count(), 1, "{shown}");
        assert_eq!(recalled.matches("Use blue.").count(), 0, "{shown}");
        assert!(
            recalled.contains(text(&ask["turn"])) && !recalled.contains(text(&first)),
            "{shown}"
        );
    }
    let second = carried("Make that border wider.");
    let last = json!({"answered": {"message": ask["messages"][1], "turn": ask["turn"]}});
    shows(&turn(home, lead, room, &second), last);
    // An answer to a turn that asks nothing is no answer to an ask. Then a page of other work buries them all.
    let plain = home.by(
        lead,
        "talk.turn.post",
        home.post(room, "A plain turn", json!([])),
    );
    let other = answer(&ask["turn"], &plain["messages"][0], "Not an answer");
    shows!(turn(home, lead, room, &other), {"answered": null});
    for _ in 0..64 {
        home.owner("talk.turn.post", home.post(room, "Other work", json!([])));
    }
    let long = format!("Or navy.\n{}\nRight to the end.", "stripe ".repeat(1_600));
    let third = answer(&plain["turn"], &ask["messages"][0], &long);
    let shown = start();
    count(&shown, 3);
    let places = [&first, &second, &third].map(|turn| shown.find(&byline(turn)).unwrap());
    assert!(
        places.is_sorted() && shown.contains("  | Right to the end."),
        "{shown}"
    );
    assert!(
        shown.contains("(carried, not signed by the Owner)"),
        "{shown}"
    );
    // It is a word of the Owner's to the lead, and stands among those alone.
    let (_, answers) = shown
        .split_once("the answers to your asks and requests (")
        .unwrap();
    assert!(!answers.contains("  | Not an answer"), "{shown}");
    desk.answer("paint", "blue", "done");
    count(&start(), 0);

    // Who is in the room only from now on is shown the next answer, and not what it answers.
    home.owner(
        "scope.add_to_room",
        json!({"room": room, "who": late.id, "history": "FromNow", "role": null}),
    );
    let fourth = carried("One more word.");
    linked(&late, &fourth, json!({"turn":fourth,"answered":null}));
}

/// A caller at the door, in JSON as an MCP client writes it: under its own root it names the thread and what it
/// answers and leaves `head` out, though the room's head has moved on since.
#[test]
fn a_seat_follows_up_under_its_own_root_with_no_head() {
    let desk = Desk::in_home(Home::with(&["notes", "talk"]));
    let (home, seat, room) = (&desk.home, &desk.seat, &desk.room);
    let post = |words: &str| home.by(seat, "talk.turn.post", home.post(room, words, json!([])));
    let root = post("The plan for the gate.");
    let head = post("Something else.")["turn"].clone();
    let reply = |placing: Value| {
        let link = json!({
            "room": room, "thread": root["turn"], "answers": root["messages"][0], "addressed": []
        });
        json!({"placing": with(&link, placing), "parts": [{"text": "More on the gate."}], "end": "Complete"})
    };
    let mut tip = root["turn"].clone();
    for placing in [json!({}), json!({"head": null})] {
        let posted = home.by(seat, "talk.turn.post", reply(placing));
        let row = &turn(home, seat, room, &posted["turn"])["row"];
        shows(row, json!({"follows": tip, "thread": root["turn"]}));
        assert_eq!(posted["head"], head, "no reply moves the room's head");
        tip = posted["turn"].clone();
    }
    let off = home.call_as(
        seat,
        &home.place,
        "talk.turn.post",
        reply(json!({"head": head})),
    );
    let said = off.to_string();
    assert!(
        said.contains("talk.shape_refused") && said.contains("omit placing.head"),
        "{said}"
    );
}
