//! The kit's reply: a lead's turns out to the Owner's phone, his presses and words back in. The phone's
//! end cannot tell a repeat from a first send: a part it may have is never given to it again.
use proofs_host::kit::{Fault, Kit, Phone, Reply, cases, list, names_in, put, sha256};
use proofs_host::program::{Seat, note, plain, text, with, world};
use serde_json::{Value, json};
use std::fs;

/// When the phone says an event of his happened, by its own clock.
const SAID_AT: u64 = 1_797_900_000_000;

struct Desk {
    kit: Kit,
    /// The lead, another member, and the relay.
    seats: [Seat; 3],
    room: Value,
    grant: String,
    binding: Value,
    transfer: Value,
    settings: Value,
    profile: Value,
    phone: Phone,
}

impl Desk {
    fn new() -> Desk {
        let kit = Kit::new("reply", &["notes", "talk", "artifacts"]);
        let seats = ["lead", "peer", "relay"].map(|label| kit.seat(label));
        let ([lead, peer, relay], reader, transfer) = (&seats, kit.seat("reader"), world());
        for member in [lead, peer] {
            kit.member(member);
            kit.member_at(member, &transfer);
        }
        let room = kit.room(&[lead, relay]);
        let powers = "talk.relay.read talk.relay.say talk.relay.press";
        let (grant, binding) = kit.relay(relay, lead, &room, "phone-1", powers);
        kit.grant(&kit.place, &reader, "notes.brief.view memory.read");
        kit.grant(
            &transfer,
            &reader,
            "memory.read artifacts.versions artifacts.read",
        );
        let defaults = kit.owner("setting.read", json!("talk.lead.defaults"));
        let mut settings = plain(&defaults["value"]);
        settings["phone"]["policy_revision"] = json!(3);
        fs::create_dir(kit.file("outbox")).unwrap();
        let phone = Phone::listen(kit.file("relay.sock"));
        let profile = json!({"source":{"vault":kit.status["vault"], "place":kit.place, "room":room, "lead":lead.id},
            "binding":binding, "route":"phone-1", "reader":reader.folder, "transfer_place":transfer, "rows":1,
            "relay_host":phone.socket, "journal":kit.file("journal"), "outbox_root":kit.file("outbox")});
        Desk {
            kit,
            seats,
            room,
            grant,
            binding,
            transfer,
            settings,
            profile,
            phone,
        }
    }

    /// A complete turn of the lead's in the room for the Owner: its id.
    fn turn(&self, words: &str) -> String {
        let to_him = json!([{"Person":self.kit.first_person()}]);
        let turn = self.kit.post(&self.room, words, to_him);
        text(&self.kit.by(&self.seats[0], "talk.turn.post", turn)["turn"]).into()
    }

    /// One run of the piece; what the phone got since the last look is dropped first.
    fn run(&self, op: &str, about: Value, input: Value) -> Reply {
        self.phone.seen();
        let phase = if ["send", "press", "say"].contains(&op) {
            "request"
        } else {
            op
        };
        let ([lead, _, relay], settings) = (&self.seats, self.settings.clone());
        let frame = self
            .kit
            .frame(lead, &self.room, phase, &about, settings, input);
        self.kit.run(relay, op, &self.profile, &frame)
    }

    fn clock(&self, op: &str, opening: Option<&str>, now: u64) -> Reply {
        self.run(
            op,
            json!({"note":self.binding}),
            json!({"opening":opening, "now":now}),
        )
    }

    fn tick(&self) -> Reply {
        self.clock("tick", None, 0)
    }

    /// Something he says or presses on the phone.
    fn event(&self, op: &str, event: &str, input: Value) -> Reply {
        self.run(op, json!({"note":event, "pin":SAID_AT}), input)
    }

    /// The body of a request that matches its turn.
    fn body(&self, op: &str, turn: &str, words: &str) -> Value {
        json!({"op":op, "turn":turn, "binding":self.binding, "target":"phone-1", "digest":sha256(words.as_bytes())})
    }

    fn asks(&self, by: &Seat, body: &Value) -> Value {
        self.kit.filed(by, &self.kit.place, "send-request", body)
    }

    fn send(&self, request: &Value, delivery: &Value) -> Reply {
        self.run("send", request.clone(), json!({"delivery":delivery}))
    }

    /// A request of the lead's about one turn, sent with no files.
    fn sends(&self, op: &str, turn: &str, words: &str, more: Value) -> Reply {
        let body = with(&self.body(op, turn, words), more);
        self.send(&self.asks(&self.seats[0], &body), &Value::Null)
    }

    fn upload(&self, by: &Seat, name: &str, bytes: &[u8]) -> Value {
        let file = json!({"file":null, "name":name, "media_type":"text/plain", "bytes":bytes, "fork_from":null, "made_from":null});
        let made = self.kit.by_at(by, &self.transfer, "artifacts.upload", file);
        json!({"artifact":made["file"], "version":made["version"], "hash":made["hash"], "bytes":bytes.len()})
    }

    /// Documents as preflight's manifest lists them; they stand in the outbox too.
    fn documents(&self, names: [&str; 2]) -> Value {
        let files = names.map(|name| {
            fs::write(self.kit.file("outbox").join(name), name).unwrap();
            let more = json!({"kind":"document", "caption":"", "panel":null, "policy_revision":3});
            with(&self.upload(&self.seats[0], name, name.as_bytes()), more)
        });
        json!(files)
    }

    fn manifest(&self, by: &Seat, request: &Value, body: &Value, files: &Value) -> Value {
        let manifest = json!({"binding":body["binding"], "room":self.room, "lead":self.seats[0].id, "turn":body["turn"],
            "request":request["note"], "digest":body["digest"], "files":files});
        self.upload(by, "outbox-delivery.json", manifest.to_string().as_bytes())
    }

    /// A reply with these files: its request and its manifest.
    fn delivery(&self, words: &str, files: &Value) -> (Value, Value) {
        let body = self.body("answer", &self.turn(words), words);
        let request = self.asks(&self.seats[0], &body);
        let manifest = self.manifest(&self.seats[0], &request, &body, files);
        (request, manifest)
    }

    /// One field of each line the last run gave the phone; a lookup shows as such.
    fn shown(&self, field: &str) -> Vec<String> {
        let word = |line: &Value| match line.get("lookup") {
            Some(_) => "lookup".into(),
            None => line[field].as_str().unwrap_or("-").into(),
        };
        self.phone.seen().iter().map(word).collect()
    }

    /// What the vault keeps of one turn the relay carried in: its words, and the source they came by.
    fn carried(&self, turn: &Value) -> (String, Value) {
        let read = json!({"room":self.room, "turn":turn});
        let seen = self.kit.owner("talk.read.turn", read)["turn"].take();
        assert_eq!(
            seen["row"]["author"], self.seats[2].id,
            "never as the Owner"
        );
        let words = list(&seen["messages"])
            .iter()
            .map(|each| text(&each["text"]))
            .collect();
        (words, seen["relay"].clone())
    }
}

#[test]
fn kit_piece() {
    let mut desk = Desk::new();
    replies_and_requests(&desk);
    presses_and_words(&mut desk);
    lost_outcomes(&mut desk);
    // The one law over all of it: a part goes again only when the phone's end has said it never took it,
    // and is asked after once.
    for (key, fates) in desk.phone.fates() {
        let (mut may_go, mut may_ask) = (true, false);
        for fate in &fates {
            let asks = ["unsent", "settled"].contains(fate);
            assert!(if asks { may_ask } else { may_go }, "{key}: {fates:?}");
            may_go = ["busy", "unsent"].contains(fate);
            may_ask = *fate == "lost";
        }
    }
}

/// Ordinary turns, and what the lead asks for by a request, each once.
fn replies_and_requests(desk: &Desk) {
    let [lead, peer, _] = &desk.seats;
    desk.turn("# Done\nThe **gate** is `shut` & <b>locked</b>.\n- /pin all");
    desk.tick().because("done", "ok");
    let form = "<b>Done</b>\nThe <b>gate</b> is <code>shut</code> &amp; &lt;b&gt;locked&lt;/b&gt;.\n\u{2022} /pin all";
    assert_eq!(desk.shown("text"), [form]);
    assert_eq!(desk.tick().refs, json!([]));

    // Each forged manifest or request is refused before anything goes out.
    let words = "The **beds** are done.\nThat is all.";
    let turn = desk.turn(words);
    let body = with(
        &desk.body("answer", &turn, words),
        json!({"closing":"That is all."}),
    );
    let request = desk.asks(lead, &body);
    let files = desk.documents(["a.txt", "b.txt"]);
    let listing = |pointer: &str, value: Value| {
        desk.manifest(lead, &request, &body, &put(&files, pointer, value))
    };
    for (reason, delivery) in [
        ("pin-forged", listing("/1/hash", files[0]["hash"].clone())),
        ("pin-forged", desk.manifest(peer, &request, &body, &files)),
        (
            "manifest-unmatched",
            desk.manifest(lead, &json!({"note":turn}), &body, &files),
        ),
        ("policy-moved", listing("/1/policy_revision", json!(2))),
    ] {
        desk.send(&request, &delivery).because("refused", reason);
    }
    let good = desk.manifest(lead, &request, &body, &files);
    desk.kit.when(
        "* call memory.read_row *",
        "sed 's/\"level\":1/\"level\":3/'",
    );
    desk.send(&request, &good).because("refused", "band-over");
    desk.kit.plainly();
    desk.send(&desk.asks(peer, &body), &Value::Null)
        .because("refused", "request-unproved");
    for [change, reason] in cases(
        json!([[{"digest":sha256(b"other")}, "request-unmatched"], [{"target":"phone-2"}, "request-unmatched"],
        [{"closing":"Not its last line."}, "closing-unmatched"], [{"op":"run"}, "request-invalid"]]),
    ) {
        let reply = desk.send(&desk.asks(lead, &with(&body, change)), &Value::Null);
        reply.because("refused", text(&reason));
        assert!(desk.phone.seen().is_empty());
    }
    // The true one is one reply: the words, the files, the turn's own last line; its files leave the outbox.
    let whole = desk.send(&request, &good).because("done", "ok");
    assert_eq!(desk.shown("part"), ["text", "document", "document", "text"]);
    assert_eq!(names_in(&desk.kit.file("outbox")), [".sent"]);
    assert_eq!(
        desk.send(&request, &good).because("done", "ok").refs,
        whole.refs
    );
    desk.sends("paste", &turn, words, json!({}))
        .because("refused", "already-answered");
    assert!(desk.phone.seen().is_empty());

    // A paste is the exact words over as many messages as they need; kept by a name it is edited in place.
    let long = "one line \u{1F331} <b>\n".repeat(600);
    desk.sends("paste", &desk.turn(&long), &long, json!({}))
        .is("done");
    let sent = desk.shown("text");
    assert!(sent.len() > 1 && sent.concat() == long);
    let name = || json!({"name":"command"});
    let (first, second) = (desk.turn("echo one"), desk.turn("echo two"));
    let pasted = desk.sends("paste", &first, "echo one", name()).is("done");
    let edited = desk.sends("edit", &second, "echo two", name()).is("done");
    assert_eq!(edited.refs[0]["sent"], pasted.refs[0]["sent"]);
    desk.sends("pin", &first, "echo one", name())
        .because("refused", "name-unmatched");
    desk.sends("pin", &second, "echo two", name()).is("done");
    assert_eq!(desk.shown("part"), ["pin"]);
}

/// A press settles its card once and what he says is kept as his words, over a vault that is gone. While
/// the lead is on a turn his words wait in their order.
fn presses_and_words(desk: &mut Desk) {
    let card = json!({"room":desk.room, "owner":desk.kit.first_person(), "what":"Which pump first?",
        "options":[{"id":"blue", "then":"Fix the blue pump"}, {"id":"red", "then":"Fix the red one"}],
        "rec":{"option":"blue", "why":"It leaks <most>"}});
    let card = desk.kit.by(&desk.seats[0], "talk.turn.choice", card)["turn"].take();
    let shown = desk.tick().is("done").refs[0]["sent"][0].take();
    assert_eq!(desk.shown("part"), ["card"]);
    let press = |option: &str, comment: Value| json!({"reply_to":shown, "option":option, "comment":comment});
    let refused = desk.event("press", "c-0", press("green", Value::Null));
    refused.because("refused", "relay.bad_option");
    desk.kit.lose("* call talk.relay.press *");
    let lost = desk.event("press", "c-1", press("red", json!("but keep it **shut**")));
    lost.because("waiting", "door-unanswered");
    assert_eq!(desk.shown("notice"), ["recovery"]);
    desk.kit.plainly();
    desk.kit.home.stop();
    desk.event("press", "c-2", press("blue", Value::Null))
        .is("waiting");
    desk.kit.home.open();
    let filed = desk.tick();
    assert_eq!(
        (&filed.refs[0]["state"], &filed.refs[1]["state"]),
        (&json!("done"), &json!("refused"))
    );
    assert_eq!(desk.shown("notice"), ["closed"]);
    let (_, pressed) = desk.carried(&filed.refs[0]["turns"][0]);
    assert_eq!(
        (&pressed["ask"], &pressed["option"]),
        (&card, &json!("red"))
    );
    let (words, source) = desk.carried(&filed.refs[0]["turns"][1]);
    assert!(
        words.ends_with("(not signed by the Owner):\nbut keep it **shut**"),
        "{words}"
    );
    let id = format!("c-1+comment>{}", text(&card));
    assert_eq!(
        source["source"],
        json!({"route":"phone-1", "id":id, "at":SAID_AT})
    );

    let say = |words: &str| json!({"text":words, "reply_to":null});
    let asked = desk
        .event("say", "w-1", say("Is the shed locked?"))
        .is("done");
    assert_eq!(
        desk.event("say", "w-1", say("Is the shed locked?")).refs,
        asked.refs
    );
    desk.event("say", "w-1", say("other"))
        .because("refused", "event-conflict");
    let opening = Some(text(&asked.refs[0]["turns"][0]));
    desk.clock("before", opening, 1_000);
    desk.event("say", "w-2", say("and the gate?"))
        .because("waiting", "queued");
    assert_eq!(desk.shown("notice"), ["wait"]);
    desk.turn("Yes, since noon.");
    for (now, notices) in [
        (120_999, vec![]),
        (121_000, vec!["working"]),
        (200_000, vec![]),
    ] {
        desk.clock("tick", opening, now);
        assert_eq!(desk.shown("notice"), notices, "{now}");
    }
    let ended = desk.clock("after", opening, 210_000).because("done", "ok");
    assert_eq!(desk.shown("text"), ["Yes, since noon."]);
    assert!(
        desk.carried(&ended.refs[1]["turns"][0])
            .0
            .ends_with("and the gate?")
    );
}

/// A part the phone may have is not sent again, over a restart of everything; its own answer decides. A
/// pause and a Grant taken back stop the very next part.
fn lost_outcomes(desk: &mut Desk) {
    for (at, answer, state, rest) in [
        (0, json!({"unknown":true}), "unknown", vec!["lookup"]),
        (
            1,
            json!({"sent":"m-900"}),
            "done",
            vec!["lookup", "document"],
        ),
        (
            2,
            json!({"unsent":true}),
            "done",
            vec!["lookup", "document", "document"],
        ),
    ] {
        let names = [format!("c{at}.txt"), format!("d{at}.txt")];
        let files = desk.documents([&names[0], &names[1]]);
        let (request, delivery) = desk.delivery("Both files.", &files);
        desk.phone.next(&[None, Some(Fault::Lose)]);
        desk.send(&request, &delivery)
            .because("unknown", "outcome-lost");
        desk.kit.home.restart();
        desk.phone.lookup(answer);
        desk.tick().is(state);
        assert_eq!(desk.shown("part"), rest);
        // A file nobody can vouch for stays, and no later batch sweeps it up.
        assert_eq!(
            desk.kit.file("outbox").join(&names[0]).exists(),
            state == "unknown"
        );
        if state == "unknown" {
            let (request, delivery) = desk.delivery("The files again.", &files);
            desk.send(&request, &delivery)
                .because("refused", "file-unresolved");
            desk.tick();
        }
    }
    // Away or busy, the phone's end took nothing; what it will not take ends, and he hears of it.
    desk.turn("Once is enough.");
    let away = desk.kit.file("away.sock");
    fs::rename(&desk.phone.socket, &away).unwrap();
    desk.tick().because("waiting", "relay-away");
    fs::rename(&away, &desk.phone.socket).unwrap();
    desk.phone.next(&[Some(Fault::Busy)]);
    desk.tick().because("waiting", "relay-busy");
    desk.tick().because("done", "ok");
    assert_eq!(desk.shown("text"), ["Once is enough."]);
    desk.turn("Not for this phone.");
    desk.phone.next(&[Some(Fault::Refuse)]);
    desk.tick().because("refused", "relay-refused");
    assert_eq!(desk.shown("notice"), ["-", "unshown"]);

    let (request, delivery) = desk.delivery("Two more.", &desk.documents(["h.txt", "i.txt"]));
    let pause = note("observation", "paused", "", &["wake-pause"]);
    desk.phone
        .during_next(desk.kit.owner_call("notes.create", pause));
    desk.send(&request, &delivery).because("waiting", "paused");
    assert_eq!(desk.shown("part"), ["text", "notice"]);
    let paused = desk.kit.owner("notes.list", json!({"tag":"wake-pause"}));
    desk.kit
        .owner("notes.archive", json!({"note":paused[0]["note"]}));
    desk.phone.during_next(
        desk.kit
            .owner_call("grant.take_back", json!({"grant":desk.grant})),
    );
    desk.tick().because("refused", "revoked");
    assert_eq!(desk.shown("name"), ["h.txt"]);
}
