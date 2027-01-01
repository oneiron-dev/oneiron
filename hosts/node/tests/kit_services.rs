//! One service per approved handoff, one receipt per pinned request, through the real kit receiver.
#![cfg(any(target_os = "linux", target_os = "macos"))]
use host_node::clock::handoff::{Binding, Fault, Reply, Request, source_revision};
use proofs_host::kit::{Kit, list, put};
use proofs_host::native::protected;
use proofs_host::program::{PATIENCE, Seat, note, now_ms, read, said, text, wait_for, with};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command};

struct Desk {
    kit: Kit,
    /// The lead, the carrier, the receiver and the library, the one service.
    seats: [Seat; 4],
    room: Value,
    shelf: Value,
    profile: Value,
    serve: Option<Child>,
}

impl Drop for Desk {
    fn drop(&mut self) {
        if let Some(mut serve) = self.serve.take() {
            let _ = serve.kill();
            let _ = serve.wait();
        }
    }
}

impl Desk {
    fn new() -> Desk {
        let kit = Kit::new("services", &["notes", "talk"]);
        kit.never_ask();
        let seats = ["lead", "carrier", "receiver", "library"].map(|label| kit.seat(label));
        let [lead, carrier, receiver, library] = &seats;
        kit.member(lead);
        kit.grant(&kit.place, carrier, "talk.read.place_asks");
        kit.grant(
            &kit.place,
            receiver,
            "talk.turn.post talk.read.place_asks notes.brief.view memory.read",
        );
        let room = kit.room(&[lead, carrier, receiver]);
        let shelf = kit.scope(&[receiver, library])["place"].take();
        kit.grant(&shelf, library, "web.fetch artifacts.file");
        let handler = |kind: &str| json!({"Map":{"via":{"Text":"person"}, "to":{"Text":receiver.id}, "accepts":{"List":[{"Text":kind}]}}});
        let handlers = json!({"fetch":handler("fetch"), "picture":handler("picture")});
        let entry = json!({"Map":{"room":{"Text":room}, "lead":{"Text":lead.id}, "handlers":{"Map":handlers}}});
        let key = format!("{}:*:*:*", text(&kit.place["world"]));
        kit.set("talk.carry", json!({"Map":{(key):entry}}));
        let approve = |power: &str, share: u8, allows: Value| {
            json!({"terms":{"service":library.id, "exchange":shelf, "power":power, "account":"own", "charge":null},
                "expires":now_ms() + 3_600_000, "share":share, "stopped":false, "allows":allows})
        };
        let docs = approve(
            "web.fetch",
            4,
            json!({"sources":["https://docs.example.org/std/"]}),
        );
        let picture = approve(
            "artifacts.file",
            9,
            json!({"approver":kit.first_person(), "targets":["boards/"]}),
        );
        fs::DirBuilder::new()
            .mode(0o700)
            .create(kit.file("state"))
            .unwrap();
        let profile = json!({"vault":kit.status["vault"], "place":kit.place, "room":room, "person":receiver.id,
            "roster":[{"lead":lead.id, "carrier":carrier.id}], "socket":kit.file("receiver.sock"),
            "state":kit.file("state"), "deny":["private-key"], "services":{"docs":docs, "picture":picture}});
        let mut desk = Desk {
            kit,
            seats,
            room,
            shelf,
            profile,
            serve: None,
        };
        desk.approve(&desk.profile);
        desk.restart();
        desk
    }

    fn approve(&self, profile: &Value) {
        let path = self.kit.file("draft");
        protected(&path, &profile.to_string());
        fs::rename(path, self.kit.file("services")).unwrap();
    }

    fn command(&self, op: &str) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_kit_services"));
        command
            .arg(op)
            .env_clear()
            .env("ONEIRON_PROGRAM", self.kit.file("program.sh"))
            .env("ONEIRON_DOOR", &self.kit.seats)
            .env("ONEIRON_AS", &self.seats[2].folder)
            .env("ONEIRON_KIT_PROFILE", self.kit.file("services"));
        command
    }

    fn restart(&mut self) {
        if let Some(mut serve) = self.serve.take() {
            serve.kill().unwrap();
            serve.wait().unwrap();
        }
        let socket = self.kit.file("receiver.sock");
        let mut child = self.command("serve");
        let serve = self.serve.insert(child.spawn().unwrap());
        wait_for("the receiver", || {
            assert_eq!(serve.try_wait().unwrap(), None);
            UnixStream::connect(&socket).ok()
        });
    }

    fn tell(&self, request: &Request) -> Reply {
        let mut stream = UnixStream::connect(self.kit.file("receiver.sock")).unwrap();
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        writeln!(stream, "{}", json!(request)).unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn asked(&self, kind: &str, words: impl ToString) -> (Binding, String) {
        let words = words.to_string();
        let ([lead, carrier, receiver, _], place) = (&self.seats, &self.kit.place);
        let (title, tag) = (
            format!("request {kind}: clipped"),
            format!("request-{kind}"),
        );
        let item = self.kit.written(
            lead,
            place,
            "observation",
            &title,
            &words,
            &["request", &tag],
        )["note"]
            .take();
        let asks = self
            .kit
            .by(carrier, "talk.read.place_asks", json!({"room":self.room}));
        let own = |field: &str| {
            list(&asks[field])
                .iter()
                .find(|each| each["id"] == item)
                .unwrap()
        };
        let (open, ruled) = (own("items"), own("decisions"));
        let messages = read::<Vec<_>>(&open["messages"]);
        let source = source_revision(
            read(&item),
            kind,
            read(&open["at"]),
            read(&lead.id),
            &words,
            &messages,
        );
        let key = json!({"vault":self.kit.status["vault"], "place":place, "room":self.room, "kind":kind, "item":item});
        let binding = json!({"key":key, "asker":lead.id, "source":source, "messages":messages, "lead":lead.id,
            "carrier":carrier.id, "handler":receiver.id, "rule":ruled["revision"]});
        (read(&binding), words)
    }

    #[track_caller]
    fn accepted(&self, kind: &str, words: Value) -> Value {
        let (binding, text) = self.asked(kind, words);
        match self.tell(&Request::Accept { binding, text }) {
            Reply::Accepted(accepted) => json!(accepted.receipt),
            other => panic!("{other:?}"),
        }
    }

    #[track_caller]
    fn refuses(&self, kind: &str, words: impl ToString, fault: Fault, why: &str) {
        let (binding, text) = self.asked(kind, words);
        let lookup = Request::Lookup(binding.key.clone());
        let recorded = || {
            fs::read_dir(self.kit.file("state"))
                .unwrap()
                .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
                .filter(|line| line.contains(&format!(r#""why":"{why}""#)))
                .count()
        };
        let before = recorded();
        let refused = Reply::Refused(fault);
        assert_eq!(
            self.tell(&Request::Accept { binding, text }),
            refused,
            "{why}"
        );
        assert_eq!(self.tell(&lookup), refused, "{why}");
        assert_eq!(recorded(), before + 1, "{why}");
    }

    #[track_caller]
    fn says(&self, receipt: &Value, state: &str, reason: &str) -> Value {
        let said = said(self.command("step").output().unwrap());
        let mut lines = said
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap());
        let said = lines
            .find(|line| line["refs"][0] == *receipt)
            .expect("a line for the receipt");
        assert_eq!(said["state"], state);
        assert_eq!(
            said.get("reason"),
            Some(&json!((!reason.is_empty()).then_some(reason)))
        );
        said
    }

    fn handoffs(&self, receipt: &Value) -> Vec<(Value, Value)> {
        let by = |verb, args| self.kit.by_at(&self.seats[3], &self.shelf, verb, args);
        let notes = by("notes.list", json!({"tag":"service-handoff"}));
        let view = |each: &Value| {
            let view = by("notes.brief.view", json!({"note":each["note"]}));
            (
                view["note"].clone(),
                serde_json::from_str::<Value>(text(&view["text"])).unwrap(),
            )
        };
        let all = list(&notes).iter().map(view);
        all.filter(|(_, said)| said["receipt"] == *receipt)
            .collect()
    }

    fn sign(&self, by: &Seat, word: &Value) -> Value {
        let signed = note("observation", "completion", &word.to_string(), &[]);
        let about = json!({"about":[word["handoff"]["note"]], "source":"Generated"});
        self.kit
            .by_at(by, &self.shelf, "notes.create", with(&signed, about))["note"]
            .take()
    }
}

fn page(name: &str) -> Value {
    json!({"docs":{"url":format!("https://docs.example.org/std/{name}")}})
}

#[test]
fn kit_piece() {
    let mut desk = Desk::new();
    let approved = desk
        .kit
        .note("observation", "brief", "A maple leaf on blue", &[]);
    let own = desk.kit.filed(
        &desk.seats[0],
        &desk.kit.place,
        "brief",
        &json!("My own idea for it"),
    );
    let drawing = |brief: &Value, target: &str| json!({"brief":brief["note"], "pin":brief["pin"], "target":target});
    for (kind, words, why) in [
        ("fetch", page("../keys"), "source-not-approved"),
        ("fetch", page("private-key"), "screened"),
        (
            "fetch",
            with(&page("vec"), json!({"runtime":60})),
            "request-unreadable",
        ),
        ("picture", drawing(&own, "boards/own"), "brief-not-approved"),
        (
            "picture",
            drawing(&approved, "walls/one"),
            "target-not-approved",
        ),
    ] {
        desk.refuses(kind, words, Fault::Denied, why);
    }

    let (binding, words) = desk.asked("fetch", &page("vec"));
    let request = |binding: &Binding, text: &str| Request::Accept {
        binding: binding.clone(),
        text: text.into(),
    };
    let first = desk.tell(&request(&binding, &words));
    let Reply::Accepted(accepted) = &first else {
        panic!("{first:?}")
    };
    assert_eq!(accepted.binding, binding);
    let receipt = json!(accepted.receipt);
    desk.restart();
    assert_eq!(desk.tell(&request(&binding, &words)), first);
    assert_eq!(desk.tell(&Request::Lookup(binding.key.clone())), first);
    for field in ["asker", "lead", "carrier", "handler", "rule"] {
        let other = put(&json!(binding), &format!("/{field}"), desk.room.clone());
        assert_eq!(
            desk.tell(&request(&read(&other), &words)),
            Reply::Refused(Fault::Mismatch),
            "{field}"
        );
    }
    assert_eq!(
        desk.tell(&request(&binding, "other")),
        Reply::Refused(Fault::Mismatch)
    );

    desk.says(&receipt, "waiting", "service-not-finished");
    let handed = desk.handoffs(&receipt);
    let [(handoff, terms)] = handed.as_slice() else {
        panic!("one handoff: {handed:?}")
    };
    let good = json!({"receipt":receipt, "handoff":{"note":handoff["note"], "pin":handoff["pin"]}, "grant":terms["grant"],
        "account":"own", "line":null, "spent":0, "status":"Done", "text":"A page on vectors."});
    desk.sign(&desk.seats[2], &good);
    for wrong in [
        json!({"grant":receipt}),
        json!({"account":"another"}),
        json!({"spent":4}),
        json!({"text":"the private-key"}),
    ] {
        desk.sign(&desk.seats[3], &with(&good, wrong));
    }
    desk.says(&receipt, "waiting", "service-not-finished");
    desk.sign(&desk.seats[3], &put(&good, "/status", Value::Null));
    desk.says(&receipt, "unknown", "service-unsure");
    let signed = desk.sign(&desk.seats[3], &good);
    desk.sign(&desk.seats[3], &put(&good, "/text", json!("Another word.")));
    assert_eq!(desk.says(&receipt, "done", "")["refs"][2], signed);
    let Reply::Finished(outcome) = desk.tell(&Request::Lookup(binding.key)) else {
        panic!("no outcome")
    };
    assert_eq!(&outcome.accepted, accepted);
    assert_eq!(
        (json!(outcome.answer), &*outcome.text),
        (signed, "A page on vectors.")
    );

    let lost = desk.accepted("picture", drawing(&approved, "boards/cover"));
    desk.kit.lose("* call notes.create *");
    desk.says(&lost, "unknown", "handoff-unknown");
    desk.kit.plainly();
    desk.restart();
    for _ in 0..2 {
        desk.says(&lost, "waiting", "service-not-finished");
    }
    let handed = desk.handoffs(&lost);
    assert_eq!(
        (handed.len(), &handed[0].1["asks"]["brief"]["text"]),
        (1, &json!("A maple leaf on blue"))
    );
    let moved = desk.accepted("fetch", page("set"));
    desk.approve(&put(
        &desk.profile,
        "/services/docs/terms/account",
        json!("another"),
    ));
    desk.says(&moved, "refused", "account-changed");
    assert!(desk.handoffs(&moved).is_empty());
    for (field, value, fault, why) in [
        ("stopped", json!(true), Fault::Paused, "provider-stopped"),
        ("expires", json!(1), Fault::Denied, "approval-expired"),
        ("share", json!(2), Fault::Denied, "share-spent"),
    ] {
        desk.approve(&put(
            &desk.profile,
            &format!("/services/docs/{field}"),
            value,
        ));
        desk.refuses("fetch", page("tree"), fault, why);
    }
    desk.approve(&desk.profile);
    desk.kit.member_at(&desk.seats[0], &desk.shelf);
    desk.refuses(
        "fetch",
        &page("tree"),
        Fault::Denied,
        "exchange-not-private",
    );
}

#[test]
fn no_escape_hides_a_denied_word() {
    let desk = Desk::new();
    let denied = [
        "private-key",
        "cl\u{e9} priv\u{e9}e",
        "\"sealed\"",
        "C:\\sealed",
        "KEY\nBODY",
    ];
    let profile = put(&desk.profile, "/deny", json!(denied));
    desk.approve(&profile);
    let drawn = |words: &str| {
        let brief = desk.kit.note("observation", "brief", words, &[]);
        (
            text(&brief["note"]).to_owned(),
            text(&brief["pin"]).to_owned(),
        )
    };
    let ((leaf, pin), (told, told_pin)) =
        (drawn("A maple leaf"), drawn("The private-key of a maple"));
    let docs = |url: &str| {
        (
            "fetch",
            format!(r#"{{"docs":{{"url":"https://docs.example.org/std/{url}"}}}}"#),
        )
    };
    let picture = |brief: &str, pin: &str, target: &str| {
        (
            "picture",
            format!(r#"{{"brief":"{brief}","pin":"{pin}","target":"boards/{target}"}}"#),
        )
    };
    for (kind, words) in [
        docs(r"private\u002dkey"),
        docs(r"cl\u00e9 priv\u00e9e"),
        docs(r#"\"sealed\""#),
        docs(r"C:\\sealed"),
        docs(r"KEY\nBODY"),
        picture(&leaf, &pin, r"private\u002dkey"),
        picture(&told, &told_pin, "told"),
    ] {
        desk.refuses(kind, words, Fault::Denied, "screened");
    }

    let receipt = desk.accepted("fetch", page("maples"));
    desk.approve(&put(&profile, "/deny", json!(["maples"])));
    desk.says(&receipt, "refused", "screened");
    assert!(desk.handoffs(&receipt).is_empty());
    desk.approve(&profile);
    desk.says(&receipt, "waiting", "service-not-finished");
    assert_eq!(desk.handoffs(&receipt).len(), 1);
}
