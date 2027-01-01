//! A broker journals each released request before delivering its parts to the recipient.
use proofs_host::kit::{Kit, cases, list, put};
use proofs_host::program::{Seat, text, with};
use serde_json::{Value, json};

const ASK: &str = "Count seedlings in tray 2";

fn task(to: &Seat, id: &str, words: &str) -> Value {
    json!({"id":id, "kind":"delegate", "to":to.id, "title":"Seeds", "text":words, "part":1, "parts":1})
}

fn follow(kind: &str, to: &Seat, id: &str, re: &Value, words: &str) -> Value {
    json!({"id":id, "kind":kind, "to":to.id, "re":re, "text":words, "part":1, "parts":1})
}

#[test]
fn kit_piece() {
    let kit = Kit::new("bus", &["notes", "talk"]);
    let seats = ["broker", "lead", "helper", "stranger"];
    let [broker, lead, helper, stranger] = seats.map(|label| kit.member_seat(label));
    let mut roster = json!({});
    for (seat, role, assistants) in [
        (&lead, "lead", json!([helper.id])),
        (&helper, "assistant", json!([])),
        (&stranger, "assistant", json!([])),
    ] {
        let [inbox, delivery] = [(); 2].map(|()| kit.scope(&[&broker, seat]));
        roster[text(&seat.id)] =
            json!({"role":role, "assistants":assistants, "inbox":inbox, "delivery":delivery});
    }
    let profile = json!({"broker":broker.id, "seat":broker.id, "revision":"profile-1",
            "journal":kit.scope(&[&broker]), "roster":roster, "deny":["private-key"], "line_prefix":["CUSTODY:"]});

    let settings = json!({"bus":{
        "title_chars":20, "task_chars":10, "message_chars":8, "cancel_chars":6,
        "parts":3, "writes_per_minute":1000, "tasks_per_day":1000, "messages_per_day":1000,
        "pending_per_receiver":1000,
    }});
    let scope = |seat: &Seat, key: &str| &profile["roster"][text(&seat.id)][key];
    let request = |seat: &Seat, input: &Value| {
        let inbox = scope(seat, "inbox");
        let note = kit.filed(seat, &inbox["place"], "bus-in", input);
        kit.request(seat, inbox, &note, &settings, input)
    };
    let told = |frame: &Value, answers: &[&str]| {
        let op = text(&frame["input"]["kind"]);
        kit.answered(&broker, op, &profile, frame, answers)
    };
    let send = |seat: &Seat, input: &Value| told(&request(seat, input), &[]);
    let delivery = scope(&helper, "delivery");
    let counts = || {
        let count = |scope| kit.standing(scope).0.len();
        (count(&profile["journal"]), count(delivery))
    };
    let view = |seat: &Seat, note: &Value| {
        let place = &scope(seat, "delivery")["place"];
        kit.owner_at(place, "notes.brief.view", json!({"note":note}))
    };
    let delivered = |seat: &Seat, note: &Value| {
        let view = view(seat, note);
        assert_eq!(view["note"]["writer"], broker.id);
        serde_json::from_str::<Value>(text(&view["text"])).unwrap()
    };

    // The denied word straddles the boundary between two parts.
    let good = task(&helper, "ask", ASK);
    for [change] in cases(
        json!([[{"text":"abcdefprivate-keyxyz"}], [{"text":"first\nCUSTODY: hold"}], [{"title":"t".repeat(21)}],
        [{"text":"x".repeat(31)}], [{"to":stranger.id}], [{"part":2}], [{"actor":lead.id}]]),
    ) {
        let reply = send(&lead, &with(&good, change)).refused();
        assert!(!reply.reason.contains("private-key") && !reply.reason.contains("CUSTODY"));
    }
    let frame = request(&lead, &good);
    for [pointer, value] in cases(json!([
        ["/phase", "read"],
        ["/revision", "stale"],
        ["/lead", helper.id],
        ["/room", scope(&helper, "inbox")["room"]],
        ["/input/text", "Count seedlings in tray 3"],
        ["/settings/bus", []]
    ])) {
        told(&put(&frame, text(&pointer), value), &[]).refused();
    }
    kit.run(&lead, "delegate", &profile, &frame).refused();
    assert_eq!(told(&frame, &["\"stale\""]).refused().gos, 1);
    assert_eq!(counts(), (0, 0));

    let first = told(&frame, &[]).is("done");
    assert_eq!((first.writes().len(), first.gos), (4, 4));
    assert!(first.writes()[0].contains(text(&profile["journal"]["place"]["world"])));
    assert_eq!(told(&frame, &[]).is("done").refs, first.refs);
    assert_eq!(counts(), (1, 3));
    let notes = list(&first.refs);
    let ask: Vec<_> = notes.iter().map(|note| delivered(&helper, note)).collect();
    let words: Vec<_> = ask.iter().map(|part| text(&part["text"])).collect();
    assert!(words.concat() == ASK && words.iter().all(|part| part.len() <= 10));
    assert_eq!(
        (&ask[2]["actor"], &ask[2]["thread"], &ask[2]["part"]),
        (&lead.id, &ask[0]["thread"], &json!(3))
    );

    // A lost reply can leave a written note behind.
    let later = request(&lead, &task(&helper, "later", "Water beds"));
    let pin = later["revision"].to_string();
    told(&later, &[&pin, "stop"]).is("waiting");
    assert_eq!(counts(), (2, 3));
    told(&later, &[]).is("done");
    let lost = request(&lead, &task(&helper, "lost", "Label every pot"));
    let world = text(&delivery["place"]["world"]);
    kit.lose(&format!("*notes.create --place *{world}*"));
    told(&lost, &[]).is("unknown");
    kit.plainly();
    told(&lost, &[]).is("done");
    assert_eq!(counts(), (3, 6));

    let id = &ask[0]["id"];
    send(&stranger, &follow("reply", &lead, "outside", id, "Hi")).refused();
    send(&helper, &follow("cancel", &lead, "no", id, "Stop")).refused();
    let reply = send(&helper, &follow("reply", &lead, "answer", id, "Six days")).is("done");
    let reply = delivered(&lead, &reply.refs[0]);
    assert_eq!(
        (&reply["actor"], &reply["thread"]),
        (&helper.id, &ask[0]["thread"])
    );

    let more = request(&lead, &task(&helper, "more", "Thin seedlings"));
    for (key, value) in [
        ("tasks_per_day", 3),
        ("writes_per_minute", 1),
        ("pending_per_receiver", 3),
        ("parts", 1),
    ] {
        told(
            &put(&more, &format!("/settings/bus/{key}"), json!(value)),
            &[],
        )
        .refused();
    }
    let halt = request(&lead, &follow("cancel", &helper, "halt", id, "Halt"));
    told(
        &put(&halt, "/settings/bus/pending_per_receiver", json!(1)),
        &[],
    )
    .is("done");

    // A mark applies to the last part of a delivery and can only move forward.
    let unread = || {
        let note = view(&helper, &notes[1]);
        let frame = kit.request(&helper, delivery, &note["note"], &settings, &json!({}));
        let frame = put(&frame, "/phase", json!("read"));
        let reader = with(&profile, json!({"seat":helper.id}));
        kit.run(&lead, "new", &reader, &frame).refused();
        let read = kit.run(&helper, "new", &reader, &frame).is("done");
        list(&read.refs).to_vec()
    };
    let new = unread();
    assert!(new.len() == 7 && new[..3] == notes[..]);
    let last = &ask[2]["id"];
    send(
        &helper,
        &follow("mark", &helper, "early", &ask[1]["id"], ""),
    )
    .refused();
    send(&lead, &follow("mark", &lead, "theirs", last, "")).refused();
    send(&helper, &follow("mark", &helper, "seen", last, "")).is("done");
    assert_eq!(unread(), new[3..]);
    for (name, note) in [("newest", &new[6]), ("older", &new[3])] {
        let id = delivered(&helper, note)["id"].take();
        send(&helper, &follow("mark", &helper, name, &id, "")).is("done");
        assert!(unread().is_empty());
    }
}
