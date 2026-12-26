//! A room read as headers says of each turn whose thread it sits in, what it answers and whom it addresses, as the whole
//! read says it to the same reader: an app folds a thread, and tells what is new for a person, without a turn read whole.

use core_pack_api::base::fingerprint::Id;
use pack_talk::forms::{BodyLimit, ReadRoomArgs, RoomPage};
use proofs_host::program::{Home, Seat, read, with};
use proofs_host::sessions::Room;
use proofs_host::shows;
use proofs_host::threads::{passed, reply};
use serde_json::{Value, json};

/// The Owner's question to B on the trunk of a room, and later B's answer to him in its thread: the room, and what each
/// post gave.
fn question_and_answer(home: &Home, b: &Seat) -> (Room, Value, Value) {
    home.never_ask();
    home.member(b);
    let room = home.room_at(&home.place, &[b]);
    let post = home.post(&room.id, "Is the gate painted?", json!([{"Person": b.id}]));
    let mut asked = home.owner_act(&room.place, "talk.turn.post", post);
    passed(&asked);
    let question = asked["output"].take();
    let mut post = reply(&room, &question["turn"], "On Friday.");
    let to_him = json!([{"Person": home.first_person()}]);
    let links = json!({"answers": question["messages"][0], "addressed": to_him});
    post["placing"] = with(&post["placing"], links);
    let answer = home.by(b, "talk.turn.post", post);
    (room, question, answer)
}

#[test]
fn a_header_hands_the_same_thread_answers_and_addressed_as_the_whole_read() {
    let home = Home::with(&["talk"]);
    let b = home.seat("b");
    let (room, question, answer) = question_and_answer(&home, &b);
    let page = |limit: Option<BodyLimit>| -> RoomPage {
        let args = ReadRoomArgs {
            room: read(&room.id),
            after: None,
            rows: None,
            order: None,
            limit,
        };
        home.typed(&b, &room.place, "talk.read.room", &args)
    };
    let headers = page(Some(BodyLimit(0))).turn_headers.into_iter();
    let headers: Vec<_> = headers
        .map(|h| (h.turn, h.thread, h.answers, h.addressed_to))
        .collect();
    let whole = page(None).turns.into_iter();
    let whole: Vec<_> = whole
        .map(|t| (t.turn, t.row.thread, t.row.answers, t.row.addressed_to))
        .collect();
    assert_eq!(headers, whole);

    let trunk: Id = read(&question["turn"]);
    let message: Id = read(&question["messages"][0]);
    let [to_b, to_him] = [&b.id, home.first_person()].map(|person| vec![read::<Id>(person)]);
    let answer: Id = read(&answer["turn"]);
    let said = [
        (trunk, None, None, to_b),
        (answer, Some(trunk), Some(message), to_him),
    ];
    assert_eq!(headers, said);
}

#[test]
fn a_header_in_the_doors_text_form_carries_the_three() {
    let home = Home::with(&["talk"]);
    let b = home.seat("b");
    let (room, question, answer) = question_and_answer(&home, &b);
    let trunk = &question["turn"];
    let newest =
        json!({"room": room.id, "after": null, "rows": 20, "order": "NewestFirst", "limit": 0});
    shows!(home.by(&b, "talk.read.room", newest), {"turn_headers": [
        {"turn": answer["turn"], "thread": trunk, "answers": question["messages"][0], "addressed_to": [home.first_person()]},
        {"turn": trunk, "thread": null, "answers": null, "addressed_to": [b.id]},
    ]});
}
