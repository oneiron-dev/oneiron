//! `io.modelcontextprotocol/events` at a seat's own server: what is new in its asks and on its board, each once, in
//! order, without a word of their content, and never what another may see.
use proofs_host::mcp::{Mcp, revision};
use proofs_host::program::{Home, Seat, task, with, world};
use serde_json::{Value, json};

struct Desk {
    home: Home,
    lead: Seat,
    peer: Seat,
}

impl Desk {
    fn new(powers: &[&str]) -> Desk {
        let home = Home::with(&["talk", "tasks", "gpu"]);
        home.never_ask();
        let [lead, peer] = ["lead", "peer"].map(|name| home.seat(name));
        home.give(lead.holder(), powers);
        home.give(peer.holder(), &["memory.read"]);
        Desk { home, lead, peer }
    }

    fn mcp(&self, seat: &Seat, budget: usize) -> Mcp {
        at(&self.home, seat, &self.home.place, budget)
    }
}

fn at(home: &Home, seat: &Seat, place: &Value, budget: usize) -> Mcp {
    let mut mcp = home.mcp_at(seat, place, &["--reply-budget", &budget.to_string()]);
    mcp.meta = revision(json!({"extensions": {"io.modelcontextprotocol/events": {}}}));
    mcp
}

fn names(mcp: &mut Mcp) -> Vec<Value> {
    let listed = mcp.result("events/list", json!({}))["events"].take();
    listed
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["name"].clone())
        .collect()
}

/// What is new after a cursor: this field of each event's data, and the whole answer.
fn poll(mcp: &mut Mcp, name: &str, cursor: &Value, field: &str) -> (Vec<Value>, Value) {
    let answer = mcp.result(
        "events/poll",
        json!({"name": name, "arguments": {}, "cursor": cursor}),
    );
    assert!(!answer.to_string().contains("SECRET"), "{answer}");
    let events = answer["events"].as_array().unwrap().iter();
    (
        events.map(|event| event["data"][field].clone()).collect(),
        answer,
    )
}

#[test]
fn only_visible_asks_resume_in_order() {
    let desk = Desk::new(&["memory.read", "talk.read.room", "talk.turn.post"]);
    let (home, lead) = (&desk.home, &desk.lead);
    let room = home.room(&[lead, &desk.peer]);
    let mut mcp = desk.mcp(lead, 0);
    assert_eq!(names(&mut mcp), ["ask.open"]);
    let mut peer = desk.mcp(&desk.peer, 0);
    assert!(names(&mut peer).is_empty());

    let ask = |room: &Value, whom: &Value, words: &str| {
        let post = home.post(room, words, json!([{ "Person": whom }]));
        home.owner("talk.turn.post", post)["turn"].clone()
    };
    ask(&room, &desk.peer.id, "SECRET for another");
    let mut asks: Vec<Value> = ["SECRET one", "SECRET two", "SECRET three"]
        .iter()
        .map(|words| ask(&room, &lead.id, words))
        .collect();

    // All at once, or one at a time where the budget holds no two; the pace is the Owner's.
    let (all, whole) = poll(&mut mcp, "ask.open", &Value::Null, "turn");
    assert_eq!((&all, &whole["nextPollMs"]), (&asks, &json!(5000)));
    let budget = whole.to_string().len() * 2 / 3;
    let mut tight = desk.mcp(lead, budget);
    let mut cursor = Value::Null;
    for (n, turn) in asks.iter().enumerate() {
        let (one, answer) = poll(&mut tight, "ask.open", &cursor, "turn");
        assert_eq!(
            (&one[..], &answer["hasMore"]),
            (&[turn.clone()][..], &json!(n < 2))
        );
        cursor = answer["cursor"].clone();
    }
    assert!(poll(&mut mcp, "ask.open", &cursor, "turn").0.is_empty());
    let poll_from = |cursor: &Value| json!({"name": "ask.open", "arguments": {}, "cursor": cursor});
    assert!(
        desk.mcp(lead, 180)
            .ask("events/poll", poll_from(&Value::Null))["error"]
            .is_object()
    );

    // An ask that was answered is gone; the others come again. A cursor serves its own reader and place alone.
    let seen = home.by(lead, "talk.read.asks", Value::Null)["asks"][0].take();
    let first = asks.remove(0);
    let mut post = home.post(&room, "answered", json!([]));
    let placing = json!({"head": first, "thread": first, "answers": seen["messages"][0]});
    post["placing"] = with(&post["placing"], placing);
    home.by(lead, "talk.turn.post", post);
    assert_eq!(poll(&mut mcp, "ask.open", &cursor, "turn").0, asks);
    for foreign in [&mut peer, &mut at(home, lead, &world(), 0)] {
        assert!(foreign.ask("events/poll", poll_from(&cursor))["error"].is_object());
    }
    mcp.meta = revision(json!({}));
    assert!(
        mcp.ask("events/list", json!({}))["error"].is_object(),
        "the add-on is not declared"
    );
}

#[test]
fn board_and_order_are_reads() {
    let desk = Desk::new(&["memory.read", "tasks.list", "gpu.order.bound"]);
    let home = &desk.home;
    let mut mcp = desk.mcp(&desk.lead, 0);
    assert_eq!(names(&mut mcp), ["board.changed", "job.changed"]);
    let mut cursor = Value::Null;
    let mut news = |mcp: &mut Mcp| {
        let (counts, answer) = poll(mcp, "board.changed", &cursor, "count");
        cursor = answer["cursor"].clone();
        (counts, answer["events"][0]["eventId"].clone())
    };
    let (counts, empty) = news(&mut mcp);
    assert_eq!(counts, [0]);
    assert!(news(&mut mcp).0.is_empty());

    let made = home.owner(
        "tasks.create",
        with(&task("SECRET line"), json!({"open_to_take": true})),
    )["task"]
        .clone();
    assert_eq!(news(&mut mcp).0, [1]);
    let unchanged = [
        "objective",
        "intent",
        "limits",
        "read_first",
        "done_means",
        "ask_when",
        "priority",
        "expected",
        "waits_on",
        "open_to_take",
    ];
    let mut revise = json!({"task": made, "line": "SECRET other line"});
    unchanged
        .iter()
        .for_each(|field| revise[*field] = Value::Null);
    home.owner("tasks.revise", revise);
    assert!(news(&mut mcp).0.is_empty(), "a line's words are no news");
    home.owner("tasks.take", json!({ "task": made }));
    assert_eq!(news(&mut mcp).0, [1]);
    home.owner("tasks.cancel", json!({"task": made, "text": "done with"}));
    let (counts, again) = news(&mut mcp);
    assert_eq!(counts, [0]);
    assert_ne!(again, empty, "empty once more is news of its own");

    // An order that is not the seat's own is refused, not shown as no news; so is a filter of the asker's.
    let order = json!({"name": "job.changed", "arguments": {"order": made}});
    assert!(mcp.ask("events/poll", order)["error"].is_object());
    let filter = json!({"name": "board.changed", "arguments": {"asked": desk.peer.id}});
    assert!(mcp.ask("events/poll", filter)["error"].is_object());
    let board = json!({"name": "board.changed", "arguments": {}});
    assert!(desk.mcp(&desk.peer, 0).ask("events/poll", board)["error"].is_object());
}
