//! The kit's bus: a broker's seat carries typed messages between the leads and assistants of one
//! roster. A message is one journal note, then its parts in the reader's own delivery scope, each
//! released first; whatever stops it, the same request finishes it once.
use proofs_host::kit::{Kit, Reply, cases, put};
use proofs_host::program::{Seat, text, with};
use serde_json::{Value, json};

const ASK: &str = "Count seedlings in tray 2";

struct Bus {
    kit: Kit,
    broker: Seat,
    lead: Seat,
    helper: Seat,
    stranger: Seat,
    profile: Value,
}

impl Bus {
    fn new() -> Bus {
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
        Bus {
            kit,
            broker,
            lead,
            helper,
            stranger,
            profile,
        }
    }

    fn scope(&self, seat: &Seat, key: &str) -> &Value {
        &self.profile["roster"][text(&seat.id)][key]
    }

    fn frame(&self, seat: &Seat, key: &str, note: &Value, input: &Value) -> Value {
        let settings = json!({"bus":{"title_chars":20, "task_chars":10, "message_chars":8, "cancel_chars":6,
            "parts":3, "writes_per_minute":1000, "tasks_per_day":1000, "messages_per_day":1000,
            "pending_per_receiver":1000}});
        self.kit
            .request(seat, self.scope(seat, key), note, &settings, input)
    }

    /// A request as its sender hands it in: a note in their own inbox, and its frame.
    fn request(&self, seat: &Seat, input: &Value) -> Value {
        let place = &self.scope(seat, "inbox")["place"];
        self.frame(
            seat,
            "inbox",
            &self.kit.filed(seat, place, "bus-in", input),
            input,
        )
    }

    fn told(&self, frame: &Value, answers: &[&str]) -> Reply {
        let op = text(&frame["input"]["kind"]);
        self.kit
            .answered(&self.broker, op, &self.profile, frame, answers)
    }

    fn send(&self, seat: &Seat, input: &Value) -> Reply {
        self.told(&self.request(seat, input), &[])
    }

    /// What the helper's `new` answers: their unread deliveries, asked about one of them.
    fn unread(&self, note: &Value) -> Vec<Value> {
        let place = &self.scope(&self.helper, "delivery")["place"];
        let view = self
            .kit
            .owner_at(place, "notes.brief.view", json!({"note":note}));
        let frame = self.frame(&self.helper, "delivery", &view["note"], &json!({}));
        let (frame, profile) = (
            put(&frame, "/phase", json!("read")),
            with(&self.profile, json!({"seat":self.helper.id})),
        );
        self.kit.run(&self.lead, "new", &profile, &frame).refused();
        let reply = self
            .kit
            .run(&self.helper, "new", &profile, &frame)
            .is("done");
        reply.refs.as_array().unwrap().clone()
    }

    /// How many notes stand in the journal and in the helper's delivery scope.
    fn counts(&self) -> (usize, usize) {
        let count = |scope| self.kit.standing(scope).0.len();
        (
            count(&self.profile["journal"]),
            count(self.scope(&self.helper, "delivery")),
        )
    }

    /// One delivered part as it stands in the reader's scope.
    fn delivered(&self, seat: &Seat, note: &Value) -> Value {
        let place = &self.scope(seat, "delivery")["place"];
        let view = self
            .kit
            .owner_at(place, "notes.brief.view", json!({"note":note}));
        assert_eq!(view["note"]["writer"], self.broker.id);
        serde_json::from_str(text(&view["text"])).unwrap()
    }
}

fn task(to: &Seat, id: &str, words: &str) -> Value {
    json!({"id":id, "kind":"delegate", "to":to.id, "title":"Seeds", "text":words, "part":1, "parts":1})
}

fn follow(kind: &str, to: &Seat, id: &str, re: &Value, words: &str) -> Value {
    json!({"id":id, "kind":kind, "to":to.id, "re":re, "text":words, "part":1, "parts":1})
}

#[test]
fn kit_piece() {
    let bus = Bus::new();
    // Every refusal comes before the first write, and no reply quotes what it screened: the denied word
    // may straddle the cut between two parts.
    let good = task(&bus.helper, "ask", ASK);
    for [change] in cases(
        json!([[{"text":"abcdefprivate-keyxyz"}], [{"text":"first\nCUSTODY: hold"}], [{"title":"t".repeat(21)}],
        [{"text":"x".repeat(31)}], [{"to":bus.stranger.id}], [{"part":2}], [{"actor":bus.lead.id}]]),
    ) {
        let reply = bus.send(&bus.lead, &with(&good, change)).refused();
        assert!(!reply.reason.contains("private-key") && !reply.reason.contains("CUSTODY"));
    }
    let frame = bus.request(&bus.lead, &good);
    for [pointer, value] in cases(json!([
        ["/phase", "read"],
        ["/revision", "stale"],
        ["/lead", bus.helper.id],
        ["/room", bus.scope(&bus.helper, "inbox")["room"]],
        ["/input/text", "Count seedlings in tray 3"],
        ["/settings/bus", []]
    ])) {
        bus.told(&put(&frame, text(&pointer), value), &[]).refused();
    }
    bus.kit
        .run(&bus.lead, "delegate", &bus.profile, &frame)
        .refused();
    assert_eq!(bus.told(&frame, &["\"stale\""]).refused().gos, 1);
    assert_eq!(bus.counts(), (0, 0));

    // A delegation lands as its journal note, then its parts in order; the same frame writes no more.
    let first = bus.told(&frame, &[]).is("done");
    assert_eq!((first.writes().len(), first.gos), (4, 4));
    assert!(first.writes()[0].contains(text(&bus.profile["journal"]["place"]["world"])));
    assert_eq!(bus.told(&frame, &[]).is("done").refs, first.refs);
    assert_eq!(bus.counts(), (1, 3));
    let notes = first.refs.as_array().unwrap();
    let ask: Vec<_> = notes
        .iter()
        .map(|note| bus.delivered(&bus.helper, note))
        .collect();
    let words: Vec<_> = ask.iter().map(|part| text(&part["text"])).collect();
    assert!(words.concat() == ASK && words.iter().all(|part| part.len() <= 10));
    assert_eq!(
        (&ask[2]["actor"], &ask[2]["thread"], &ask[2]["part"]),
        (&bus.lead.id, &ask[0]["thread"], &json!(3))
    );

    // Stopped after the journal, or an answer lost after its write: the same frame finishes it once.
    let later = bus.request(&bus.lead, &task(&bus.helper, "later", "Water beds"));
    let pin = later["revision"].to_string();
    bus.told(&later, &[&pin, "stop"]).is("waiting");
    assert_eq!(bus.counts(), (2, 3));
    bus.told(&later, &[]).is("done");
    let lost = bus.request(&bus.lead, &task(&bus.helper, "lost", "Label every pot"));
    let world = text(&bus.scope(&bus.helper, "delivery")["place"]["world"]);
    bus.kit.lose(&format!("*notes.create --place *{world}*"));
    bus.told(&lost, &[]).is("unknown");
    bus.kit.plainly();
    bus.told(&lost, &[]).is("done");
    assert_eq!(bus.counts(), (3, 6));

    // A reply goes between the two people of a delivery on its thread; only its lead cancels.
    let id = &ask[0]["id"];
    bus.send(
        &bus.stranger,
        &follow("reply", &bus.lead, "outside", id, "Hi"),
    )
    .refused();
    bus.send(&bus.helper, &follow("cancel", &bus.lead, "no", id, "Stop"))
        .refused();
    let reply = bus
        .send(
            &bus.helper,
            &follow("reply", &bus.lead, "answer", id, "Six days"),
        )
        .is("done");
    let reply = bus.delivered(&bus.lead, &reply.refs[0]);
    assert_eq!(
        (&reply["actor"], &reply["thread"]),
        (&bus.helper.id, &ask[0]["thread"])
    );
    // Each budget refuses before a write, but a full queue never keeps the lead from a cancel.
    let more = bus.request(&bus.lead, &task(&bus.helper, "more", "Thin seedlings"));
    for (key, value) in [
        ("tasks_per_day", 3),
        ("writes_per_minute", 1),
        ("pending_per_receiver", 3),
        ("parts", 1),
    ] {
        bus.told(
            &put(&more, &format!("/settings/bus/{key}"), json!(value)),
            &[],
        )
        .refused();
    }
    let halt = bus.request(
        &bus.lead,
        &follow("cancel", &bus.helper, "halt", id, "Halt"),
    );
    bus.told(
        &put(&halt, "/settings/bus/pending_per_receiver", json!(1)),
        &[],
    )
    .is("done");

    // The reader reads what is new in the broker's order. A mark names the last part of a delivery to its
    // own sender, the furthest one holds, and `new` answers what came after it.
    let new = bus.unread(&notes[1]);
    assert!(new.len() == 7 && new[..3] == notes[..]);
    let last = &ask[2]["id"];
    bus.send(
        &bus.helper,
        &follow("mark", &bus.helper, "early", &ask[1]["id"], ""),
    )
    .refused();
    bus.send(&bus.lead, &follow("mark", &bus.lead, "theirs", last, ""))
        .refused();
    bus.send(&bus.helper, &follow("mark", &bus.helper, "seen", last, ""))
        .is("done");
    assert_eq!(bus.unread(&notes[1]), new[3..]);
    for (name, note) in [("newest", &new[6]), ("older", &new[3])] {
        let id = bus.delivered(&bus.helper, note)["id"].take();
        bus.send(&bus.helper, &follow("mark", &bus.helper, name, &id, ""))
            .is("done");
        assert!(bus.unread(&notes[1]).is_empty());
    }
}
