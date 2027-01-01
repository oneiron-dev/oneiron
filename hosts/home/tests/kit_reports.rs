//! A carrier routes the lead's pinned requests. Only addressed asks should wake a receiver.
use proofs_host::kit::{Kit, cases, put};
use proofs_host::program::{Seat, text, with};
use serde_json::{Value, json};

#[test]
fn kit_piece() {
    let kit = Kit::new("reports", &["notes", "talk"]);
    let [lead, peer, designer, carrier] =
        ["lead", "peer", "designer", "carrier"].map(|label| kit.member_seat(label));
    let lane = kit.scope(&[&lead, &carrier, &peer]);
    let route = |to: &Seat| with(&kit.scope(&[&carrier, to]), json!({"to":to.id}));
    let profile = json!({
        "source":{
            "vault":kit.status["vault"], "place":lane["place"],
            "room":lane["room"], "lead":lead.id
        },
        "desk":route(&peer),
        "duty":route(&peer),
        "design":route(&designer),
        "pair":route(&peer),
    });
    let request = |by: &Seat, sender: &Seat, scope: &Value, input: &Value| {
        let note = kit.filed(by, &scope["place"], "request", input);
        let settings = json!({"desk":{"report_lines_per_day":40}});
        kit.request(sender, scope, &note, &settings, input)
    };
    let asks = |input: &Value| request(&lead, &lead, &lane, input);
    let run = |op: &str, frame: &Value| kit.run(&carrier, op, &profile, frame);
    let send = |op: &str, input: &Value| run(op, &asks(input));
    let says = |kind: &str, to: &Value, words: &str| {
        json!({
            "from":lead.id, "to":to, "kind":kind, "text":words
        })
    };
    let note_text = |scope: &Value, note: &Value| {
        let view = kit.owner_at(&scope["place"], "notes.brief.view", json!({"note":note}));
        assert_eq!(view["note"]["writer"], carrier.id);
        text(&view["text"]).to_owned()
    };

    let (owner, peer_id) = (kit.first_person(), &peer.id);
    let report = json!({"kind":"report", "from":lead.id, "to":peer_id, "day":"2026-12-19", "action":"Water tray 2",
        "moved":["Sowed tray 2"], "quote":"Fine", "time":"3h", "waits":null, "next":"Thin", "needs":"the long list"});
    let frame = asks(&report);

    // All refused requests must leave all four routes empty.
    for [pointer, value, reason] in cases(json!([
        ["/phase", "read", "invalid-request"],
        ["/lead", peer_id, "not-authorized"],
        ["/place", profile["desk"]["place"], "not-authorized"],
        ["/revision", "stale", "not-authorized"],
        ["/input/action", "Water tray 9", "not-authorized"],
        ["/settings/desk", [], "invalid-request"],
        ["/settings/desk/report_lines_per_day", 4, "over-limit"]
    ])) {
        let reply = run("report", &put(&frame, text(&pointer), value));
        reply.refused().because("refused", text(&reason));
    }
    for [change, reason] in cases(
        json!([[{"from":peer_id}, "not-authorized"], [{"to":owner}, "unapproved-route"],
        [{"route":profile["pair"]}, "invalid-request"], [{"day":"2026-02-30"}, "invalid-request"]]),
    ) {
        let reply = send("report", &with(&report, change));
        reply.refused().because("refused", text(&reason));
    }
    let urgent = json!({"incident":"INC-7", "revision":3, "from":lead.id, "to":peer_id, "kind":"urgent", "need":"Stop it",
        "until":"2026-12-19T18:00+09:00", "default":"It stays on", "source_ref":"mail-17"});
    let to_owner = asks(&put(&urgent, "/to", owner.clone()));
    let home = with(&lane, json!({"to":peer_id}));
    for (op, frame, pointer, value) in [
        ("report", &frame, "/desk", Value::Null),
        ("report", &frame, "/desk", home),
        ("desk", &to_owner, "/duty/to", owner.clone()),
    ] {
        let reply = kit.answered(&carrier, op, &put(&profile, pointer, value), frame, &[]);
        reply.refused().because("refused", "unapproved-route");
    }

    let theirs = kit.run(&lead, "report", &profile, &frame);
    theirs.refused().because("refused", "not-authorized");
    let forged = request(&peer, &lead, &lane, &report);
    run("report", &forged)
        .refused()
        .because("refused", "not-authorized");
    for answer in ["stop", "\"stale\"", ""] {
        let reply = kit.answered(&carrier, "report", &profile, &frame, &[answer]);
        assert_eq!(reply.refused().because("refused", "not-released").gos, 1);
    }
    for route in ["desk", "duty", "design", "pair"] {
        assert_eq!(kit.standing(&profile[route]), (vec![], vec![]));
    }

    let first = run("report", &frame).is("done");
    let words = note_text(&profile["desk"], &first.refs[0]);
    assert!(
        words.starts_with("Water tray 2\n") && !words.contains("the long list"),
        "{words}"
    );
    assert!(words.contains(&format!(
        "oneiron://private/page/{}",
        text(&frame["source"])
    )));
    assert!(run("report", &frame).is("done").writes().is_empty());
    let revised = send("report", &put(&report, "/action", json!("Water tray 3"))).is("done");
    assert_eq!(revised.refs, first.refs);
    assert!(note_text(&profile["desk"], &first.refs[0]).starts_with("Water tray 3\n"));
    send("report", &put(&report, "/day", json!("2026-12-20"))).is("done");
    assert_eq!(kit.standing(&profile["desk"]).0.len(), 2);

    // A changed description still refers to the same incident.
    let lost = asks(&urgent);
    kit.lose("*talk.turn.post *");
    run("desk", &lost).is("unknown");
    kit.plainly();
    let found = run("desk", &lost).is("done");
    let again = send("desk", &put(&urgent, "/need", json!("Stop it today"))).is("done");
    assert!(found.writes().is_empty() && again.refs == found.refs);
    let turns = kit.standing(&profile["duty"]).1;
    assert_eq!(
        (turns.len(), &turns[0]["row"]["addressed_to"]),
        (1, &json!([peer_id]))
    );
    assert!(text(&turns[0]["messages"][0]["text"]).starts_with("URGENT INC-7: Stop it\n"));

    let question = asks(&says("design", &designer.id, "Which layout?"));
    run("question", &question).is("done");
    let wrong = send("question", &says("design", peer_id, "Anything else?"));
    wrong.refused().because("refused", "unapproved-route");
    let studio = kit.scope(&[&designer, &carrier]);
    let source = with(
        &studio,
        json!({"vault":kit.status["vault"], "lead":designer.id}),
    );
    let replies = json!({"source":source, "reply":with(&lane, json!({"to":lead.id}))});
    let reply = json!({"from":designer.id, "to":lead.id, "kind":"reply", "text":"Layout B", "source_ref":question["source"]});
    let forged = request(&carrier, &designer, &studio, &reply);
    kit.answered(&carrier, "reply", &replies, &forged, &[])
        .refused()
        .because("refused", "not-authorized");
    let answered = request(&designer, &designer, &studio, &reply);
    let answered = kit
        .answered(&carrier, "reply", &replies, &answered, &[])
        .is("done");
    let about = json!({"kind":"observation", "about":question["source"]});
    let found = kit.by_at(&lead, &lane["place"], "notes.list", about);
    assert_eq!(found[0]["note"], answered.refs[0]);

    // A letter has two writes. Resume after the outgoing copy was written.
    let order = asks(&says("order", peer_id, "Take the night shift"));
    let pin = order["revision"].to_string();
    kit.answered(&carrier, "letter", &profile, &order, &[&pin, "stop"])
        .is("waiting");
    assert!(kit.standing(&profile["pair"]).0.is_empty());
    let sent = run("letter", &order).is("done");
    assert_eq!(sent.writes().len(), 1);
    let words = format!(
        "Take the night shift\norder from {} to {}",
        text(&lead.id),
        text(peer_id)
    );
    assert_eq!(note_text(&lane, &sent.refs[0]), words);
    assert_eq!(note_text(&profile["pair"], &sent.refs[1]), words);

    for (scope, seat, due) in [
        (&profile["duty"], &peer, true),
        (&profile["design"], &designer, true),
        (&profile["desk"], &peer, false),
        (&profile["pair"], &peer, false),
        (&lane, &lead, false),
    ] {
        let wake = json!({"room":scope["room"], "lead":seat.id});
        let wake = kit.owner_at(&scope["place"], "talk.wake.read", wake);
        assert_eq!(text(&wake["line"]).starts_with("due now"), due, "{wake}");
    }
}
