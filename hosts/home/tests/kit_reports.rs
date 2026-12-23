//! The kit's reports: one carrier's seat takes a lead's pinned request to the route its profile names.
//! A day has one report, an incident one urgent ask, a question, a reply and a letter go once each;
//! nothing goes to the Owner, off the routes, or without the release, and only asks are due work.
use proofs_host::kit::{Kit, Reply, cases, put};
use proofs_host::program::{Seat, text, with};
use serde_json::{Value, json};

struct Desk {
    kit: Kit,
    lead: Seat,
    peer: Seat,
    designer: Seat,
    carrier: Seat,
    lane: Value,
    /// One scope for each route, by the route's name.
    routes: Value,
    profile: Value,
}

impl Desk {
    fn new() -> Desk {
        let kit = Kit::new("reports", &["notes", "talk"]);
        let seats = ["lead", "peer", "designer", "carrier"];
        let [lead, peer, designer, carrier] = seats.map(|label| kit.member_seat(label));
        let lane = kit.scope(&[&lead, &carrier, &peer]);
        let mut profile = json!({"source":{"vault":kit.status["vault"], "place":lane["place"],
            "room":lane["room"], "lead":lead.id}});
        let mut routes = json!({});
        for (name, to) in [
            ("desk", &peer),
            ("duty", &peer),
            ("design", &designer),
            ("pair", &peer),
        ] {
            routes[name] = kit.scope(&[&carrier, to]);
            profile[name] = with(&routes[name], json!({"to":to.id}));
        }
        Desk {
            kit,
            lead,
            peer,
            designer,
            carrier,
            lane,
            routes,
            profile,
        }
    }

    /// A request as its writer hands it in: a note in their own scope, and its frame.
    fn request(&self, by: &Seat, lead: &Seat, scope: &Value, input: &Value) -> Value {
        let note = self.kit.filed(by, &scope["place"], "request", input);
        let settings = json!({"desk":{"report_lines_per_day":40}});
        self.kit.request(lead, scope, &note, &settings, input)
    }

    fn asks(&self, input: &Value) -> Value {
        self.request(&self.lead, &self.lead, &self.lane, input)
    }

    fn told(&self, op: &str, profile: &Value, frame: &Value, answers: &[&str]) -> Reply {
        self.kit
            .answered(&self.carrier, op, profile, frame, answers)
    }

    fn run(&self, op: &str, frame: &Value) -> Reply {
        self.told(op, &self.profile, frame, &[])
    }

    fn send(&self, op: &str, input: &Value) -> Reply {
        self.run(op, &self.asks(input))
    }

    fn says(&self, kind: &str, to: &Value, words: &str) -> Value {
        json!({"from":self.lead.id, "to":to, "kind":kind, "text":words})
    }

    fn words(&self, scope: &Value, note: &Value) -> String {
        let view = self
            .kit
            .owner_at(&scope["place"], "notes.brief.view", json!({"note":note}));
        assert_eq!(view["note"]["writer"], self.carrier.id);
        text(&view["text"]).into()
    }
}

#[test]
fn kit_piece() {
    let desk = Desk::new();
    let (kit, routes) = (&desk.kit, &desk.routes);
    let (owner, peer) = (kit.first_person(), &desk.peer.id);
    let report = json!({"kind":"report", "from":desk.lead.id, "to":peer, "day":"2026-12-19", "action":"Water tray 2",
        "moved":["Sowed tray 2"], "quote":"Fine", "time":"3h", "waits":null, "next":"Thin", "needs":"the long list"});
    let frame = desk.asks(&report);

    // Every refusal comes before the first write: another frame than the lead pinned, words of the request
    // that would pick a sender or a recipient, a profile that opens no route or leads home or to the Owner.
    for [pointer, value, reason] in cases(json!([
        ["/phase", "read", "invalid-request"],
        ["/lead", peer, "not-authorized"],
        ["/place", routes["desk"]["place"], "not-authorized"],
        ["/revision", "stale", "not-authorized"],
        ["/input/action", "Water tray 9", "not-authorized"],
        ["/settings/desk", [], "invalid-request"],
        ["/settings/desk/report_lines_per_day", 4, "over-limit"]
    ])) {
        let reply = desk.run("report", &put(&frame, text(&pointer), value));
        reply.refused().because("refused", text(&reason));
    }
    for [change, reason] in cases(
        json!([[{"from":peer}, "not-authorized"], [{"to":owner}, "unapproved-route"],
        [{"route":desk.profile["pair"]}, "invalid-request"], [{"day":"2026-02-30"}, "invalid-request"]]),
    ) {
        let reply = desk.send("report", &with(&report, change));
        reply.refused().because("refused", text(&reason));
    }
    let urgent = json!({"incident":"INC-7", "revision":3, "from":desk.lead.id, "to":peer, "kind":"urgent", "need":"Stop it",
        "until":"2026-12-19T18:00+09:00", "default":"It stays on", "source_ref":"mail-17"});
    let to_owner = desk.asks(&put(&urgent, "/to", owner.clone()));
    let home = with(&desk.lane, json!({"to":peer}));
    for (op, frame, pointer, value) in [
        ("report", &frame, "/desk", Value::Null),
        ("report", &frame, "/desk", home),
        ("desk", &to_owner, "/duty/to", owner.clone()),
    ] {
        let reply = desk.told(op, &put(&desk.profile, pointer, value), frame, &[]);
        reply.refused().because("refused", "unapproved-route");
    }
    // Only the carrier's seat carries, only the lead's own note is a request, only its pin releases it.
    let theirs = kit.run(&desk.lead, "report", &desk.profile, &frame);
    theirs.refused().because("refused", "not-authorized");
    let forged = desk.request(&desk.peer, &desk.lead, &desk.lane, &report);
    desk.run("report", &forged)
        .refused()
        .because("refused", "not-authorized");
    for answer in ["stop", "\"stale\"", ""] {
        let reply = desk.told("report", &desk.profile, &frame, &[answer]);
        assert_eq!(reply.refused().because("refused", "not-released").gos, 1);
    }
    for route in ["desk", "duty", "design", "pair"] {
        assert_eq!(kit.standing(&routes[route]), (vec![], vec![]));
    }

    // One active note a lead and day, its first line the action; the long list stays behind a link.
    let first = desk.run("report", &frame).is("done");
    let words = desk.words(&routes["desk"], &first.refs[0]);
    assert!(
        words.starts_with("Water tray 2\n") && !words.contains("the long list"),
        "{words}"
    );
    assert!(words.contains(&format!(
        "oneiron://private/page/{}",
        text(&frame["source"])
    )));
    assert!(desk.run("report", &frame).is("done").writes().is_empty());
    let revised = desk
        .send("report", &put(&report, "/action", json!("Water tray 3")))
        .is("done");
    assert_eq!(revised.refs, first.refs);
    assert!(
        desk.words(&routes["desk"], &first.refs[0])
            .starts_with("Water tray 3\n")
    );
    desk.send("report", &put(&report, "/day", json!("2026-12-20")))
        .is("done");
    assert_eq!(kit.standing(&routes["desk"]).0.len(), 2);

    // An incident is one addressed ask whatever asks again, found when the answer to its post was lost.
    let lost = desk.asks(&urgent);
    kit.lose("*talk.turn.post *");
    desk.run("desk", &lost).is("unknown");
    kit.plainly();
    let found = desk.run("desk", &lost).is("done");
    let again = desk
        .send("desk", &put(&urgent, "/need", json!("Stop it today")))
        .is("done");
    assert!(found.writes().is_empty() && again.refs == found.refs);
    let turns = kit.standing(&routes["duty"]).1;
    assert_eq!(
        (turns.len(), &turns[0]["row"]["addressed_to"]),
        (1, &json!([peer]))
    );
    assert!(text(&turns[0]["messages"][0]["text"]).starts_with("URGENT INC-7: Stop it\n"));

    // A design question goes to the designer alone; the reply comes back about it, under the designer's name.
    let question = desk.asks(&desk.says("design", &desk.designer.id, "Which layout?"));
    desk.run("question", &question).is("done");
    let wrong = desk.send("question", &desk.says("design", peer, "Anything else?"));
    wrong.refused().because("refused", "unapproved-route");
    let studio = kit.scope(&[&desk.designer, &desk.carrier]);
    let source = with(
        &studio,
        json!({"vault":kit.status["vault"], "lead":desk.designer.id}),
    );
    let replies = json!({"source":source, "reply":with(&desk.lane, json!({"to":desk.lead.id}))});
    let reply = json!({"from":desk.designer.id, "to":desk.lead.id, "kind":"reply", "text":"Layout B", "source_ref":question["source"]});
    let forged = desk.request(&desk.carrier, &desk.designer, &studio, &reply);
    desk.told("reply", &replies, &forged, &[])
        .refused()
        .because("refused", "not-authorized");
    let answered = desk.request(&desk.designer, &desk.designer, &studio, &reply);
    let answered = desk.told("reply", &replies, &answered, &[]).is("done");
    let about = json!({"kind":"observation", "about":question["source"]});
    let found = kit.by_at(&desk.lead, &desk.lane["place"], "notes.list", about);
    assert_eq!(found[0]["note"], answered.refs[0]);

    // A letter is written out, then in; stopped between the two, it goes on with the second alone.
    let order = desk.asks(&desk.says("order", peer, "Take the night shift"));
    let pin = order["revision"].to_string();
    desk.told("letter", &desk.profile, &order, &[&pin, "stop"])
        .is("waiting");
    assert!(kit.standing(&routes["pair"]).0.is_empty());
    let sent = desk.run("letter", &order).is("done");
    assert_eq!(sent.writes().len(), 1);
    let words = format!(
        "Take the night shift\norder from {} to {}",
        text(&desk.lead.id),
        text(peer)
    );
    assert_eq!(desk.words(&desk.lane, &sent.refs[0]), words);
    assert_eq!(desk.words(&routes["pair"], &sent.refs[1]), words);

    // Only the asks are due: a report, a reply and a letter wake no one.
    for (scope, seat, due) in [
        (&routes["duty"], &desk.peer, true),
        (&routes["design"], &desk.designer, true),
        (&routes["desk"], &desk.peer, false),
        (&routes["pair"], &desk.peer, false),
        (&desk.lane, &desk.lead, false),
    ] {
        let wake = json!({"room":scope["room"], "lead":seat.id});
        let wake = kit.owner_at(&scope["place"], "talk.wake.read", wake);
        assert_eq!(text(&wake["line"]).starts_with("due now"), due, "{wake}");
    }
}
