//! Asks at the program's door: a handle names its person, and an answer closes its ask and opens none.
use proofs_host::program::{Home, with};
use serde_json::{Value, json};

/// The turns that ask something of the Owner and are open.
fn asks(home: &Home) -> Vec<Value> {
    let open = home.owner("talk.read.asks", Value::Null)["asks"].take();
    open.as_array()
        .unwrap()
        .iter()
        .map(|ask| ask["turn"].clone())
        .collect()
}

#[test]
fn an_ask_addressed_by_the_handle_a_person_is_named_by_is_that_persons_open_ask() {
    let home = Home::with(&["talk"]);
    let room = home.room(&[]);
    for to in [
        json!({"Person": home.first_person()}),
        json!({"Handle": "Ann"}),
    ] {
        let post = home.post(&room, "yours to decide", json!([to]));
        let turn = home.owner("talk.turn.post", post)["turn"].take();
        assert!(asks(&home).contains(&turn), "{to}");
    }
}

#[test]
fn the_kit_answer_to_a_room_ask_leaves_a_new_open_ask_of_the_asker() {
    let home = Home::with(&["talk"]);
    let room = home.room(&[]);
    let to = json!([{"Person": home.first_person()}]);
    let ask = home.owner(
        "talk.turn.post",
        home.post(&room, "how many pages?", to.clone()),
    );
    assert_eq!(asks(&home), [ask["turn"].clone()]);
    let mut answer = home.post(&room, "eight at a time", to);
    let answers = json!({"thread": ask["turn"], "answers": ask["messages"][0]});
    answer["placing"] = with(&answer["placing"], answers);
    home.owner("talk.turn.post", answer);
    assert_eq!(asks(&home), Vec::<Value>::new());
}
