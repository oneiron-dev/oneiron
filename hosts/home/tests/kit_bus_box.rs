//! The kit's bus box: one box's files to and from the bus. A clean turn's requests are posted as
//! private notes and move only on the broker's own word; a delivery to the lead is filed once as a
//! file nobody runs, and one due summary in the room names what is new.
use proofs_host::kit::{KILL, Kit, Reply, cases, names_in, put};
use proofs_host::program::{Seat, text, with, world};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;

struct Desk {
    kit: Kit,
    lead: Seat,
    receiver: Seat,
    broker: Seat,
    room: Value,
    input: Value,
    delivery: Value,
    root: PathBuf,
}

impl Desk {
    fn new() -> Desk {
        let kit = Kit::new("bus_box", &["notes", "talk"]);
        let [lead, receiver, broker] = ["lead", "receiver", "broker"].map(|label| kit.seat(label));
        kit.member(&lead);
        kit.give(
            receiver.holder(),
            &["notes.brief.view", "talk.read.room", "talk.turn.post"],
        );
        let (input, delivery) = (world(), world());
        for seat in [&lead, &broker] {
            kit.member_at(seat, &input);
            kit.member_at(seat, &delivery);
        }
        kit.member_at(&receiver, &delivery);
        let room = kit.room(&[&lead, &receiver]);
        let root = kit.file("box");
        fs::create_dir_all(root.join("BUS-OUTBOX")).unwrap();
        Desk {
            kit,
            lead,
            receiver,
            broker,
            room,
            input,
            delivery,
            root,
        }
    }

    /// A fresh turn note of the lead's and the `after` frame that names it.
    fn frame(&self, clean: bool) -> Value {
        let (kit, answers) = (
            &self.kit,
            [self.root.join("draft"), self.root.join("answer")],
        );
        let turn = json!({"vault":kit.status["vault"], "room":self.room, "lead":self.lead.id, "root":self.root,
            "session":"s1", "answers":answers, "clean":clean});
        let source = kit.filed(&self.lead, &kit.place, "bus-turn", &turn);
        let settings = json!({"bus":{"outbox_files":3}, "desk":{"bus_gap_minutes":2}});
        let input =
            json!({"clean":clean, "session":"s1", "now":1000, "last_wake":900, "deliveries":[]});
        kit.frame(&self.lead, &self.room, "after", &source, settings, input)
    }

    /// A delivery to the lead by this writer: its pin.
    fn deliver(&self, by: &Seat, order: u32, kind: &str, re: &Value, words: &str) -> Value {
        let body = json!({"id":format!("event-{order}"), "kind":kind, "to":self.lead.id, "actor":by.id,
            "order":order, "thread":"job-4", "re":re, "text":words, "part":1, "parts":1});
        let made = self.kit.filed(by, &self.delivery, "bus-delivery", &body);
        json!({"note":made["note"], "pin":made["pin"]})
    }

    /// The bus-in requests as the broker reads them: whom each goes to.
    fn inputs(&self) -> Vec<Value> {
        let by = |verb, args| self.kit.by_at(&self.broker, &self.input, verb, args);
        let list = by("notes.list", json!({"tag":"bus-in"}));
        let read = |meta: &Value| {
            let view = by("notes.brief.view", json!({"note":meta["note"]}));
            serde_json::from_str(text(&view["text"])).unwrap()
        };
        list.as_array().unwrap().iter().map(read).collect()
    }

    fn told(&self, frame: &Value, answers: &[&str]) -> Reply {
        let seat = if frame["phase"] == "after" {
            &self.lead
        } else {
            &self.receiver
        };
        let answer = [self.root.join("draft"), self.root.join("answer")];
        let profile = json!({"root":self.root, "answers":answer, "journal":self.kit.file("journal"),
            "broker":self.broker.id, "bus_in":self.input, "bus_delivery":self.delivery,
            "roster":{"lead":self.lead.id, "root":self.root, "session":"s1", "seat":self.lead.id}});
        self.kit
            .answered(seat, text(&frame["phase"]), &profile, frame, answers)
    }

    /// The filed deliveries: their names, and their words. None may be written or run.
    fn filed(&self) -> Vec<(String, String)> {
        let inbox = self.root.join("INBOX-FROM-THE-BUS");
        let one = |name: String| {
            let mode = fs::metadata(inbox.join(&name))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o333, 0, "{name}");
            let words = fs::read_to_string(inbox.join(&name)).unwrap();
            (name, words)
        };
        names_in(&inbox).into_iter().map(one).collect()
    }
}

#[test]
fn kit_piece() {
    let desk = Desk::new();
    let out = desk.root.join("BUS-OUTBOX");
    let secret = desk.kit.file("secret.json");
    fs::write(
        &secret,
        r#"{"kind":"task","to":"leak","text":"secret words"}"#,
    )
    .unwrap();
    for [name, words] in cases(json!([
        ["01-task.json", {"id":"req-1", "kind":"task", "to":"north", "text":"count the beans"}],
        ["03-message.json", {"id":"req-3", "kind":"message", "to":"desk", "text":"two"}],
        ["04-forged.json", {"kind":"task", "to":"west", "actor":"forged", "text":"by hand"}],
        ["05-later.json", {"kind":"task", "to":"south", "text":"weigh the beans"}]]))
    {
        fs::write(out.join(text(&name)), words.to_string()).unwrap();
    }
    symlink(&secret, out.join("02-link.json")).unwrap();
    let frame = desk.frame(true);
    let pin = frame["revision"].to_string();

    // Nothing leaves a turn that is not clean or lacks an answer, by a stale source, or without the release.
    desk.told(&frame, &[])
        .because("waiting", "an answer file is not present");
    for name in ["draft", "answer"] {
        fs::write(desk.root.join(name), "a").unwrap();
    }
    desk.told(&desk.frame(false), &[]).is("waiting");
    desk.told(
        &put(&frame, "/source", desk.frame(true)["source"].clone()),
        &[],
    )
    .is("refused");
    for answer in ["stop", "{bad", "\"another\""] {
        desk.told(&frame, &[answer]).is("waiting");
    }
    assert!(desk.inputs().is_empty());
    // Killed after its first request, the same turn goes on: three of the five in their order, each once.
    desk.told(&frame, &[&pin, KILL]).is(KILL);
    assert_eq!(desk.inputs().len(), 1);
    for _ in 0..2 {
        desk.told(&frame, &[]).is("waiting");
        assert_eq!(desk.inputs().len(), 2);
    }
    // A link and a stamp set by hand are refused by a rule that quotes nothing of them.
    for name in ["02-link.json", "04-forged.json"] {
        let rule = fs::read_to_string(out.join("refused").join(name)).unwrap();
        assert!(!rule.contains("secret") && !rule.contains("by hand"));
    }

    // Only the broker's own word moves a request.
    let sent = |by| desk.deliver(by, 1, "sent", &json!("req-1"), "taken");
    let told = |bad: &[Value]| desk.told(&put(&frame, "/input/deliveries", json!(bad)), &[]);
    told(&[sent(&desk.lead)]).because("refused", "the bus-delivery note has another writer");
    assert!(!out.join("sent").exists());
    let refusal = desk.deliver(
        &desk.broker,
        2,
        "refused",
        &json!("req-3"),
        "unknown bus name\nprivate",
    );
    told(&[sent(&desk.broker), refusal]).is("done");
    let receipt = fs::read_to_string(out.join("sent/01-task.json")).unwrap();
    assert!(
        receipt.contains("thread: job-4") && receipt.contains("count the beans"),
        "{receipt}"
    );
    let rule = fs::read_to_string(out.join("refused/03-message.json")).unwrap();
    assert_eq!(rule, "unknown bus name\n");
    assert_eq!(names_in(&out), ["05-later.json", "refused", "sent"]);

    // Each answer to the lead is filed once, a claim never; a stop holds the rest back.
    let mut tick = with(&desk.frame(true), json!({"phase":"tick"}));
    let pin = tick["revision"].to_string();
    let send = |order, kind: &str| {
        let words = format!("{kind} \u{2116}{order}\nsecond line");
        desk.deliver(&desk.broker, order, kind, &Value::Null, &words)
    };
    tick["input"]["deliveries"] = json!([send(3, "claim"), send(4, "result"), send(5, "decline")]);
    desk.told(&tick, &[&pin, "stop"]).is("waiting");
    assert_eq!(desk.filed().len(), 1);
    desk.told(&tick, &[]).is("done");
    let first = desk.filed();
    assert!(first.len() == 2 && !format!("{first:?}").contains("claim"));
    desk.told(&tick, &[]).is("done");
    assert_eq!(desk.filed(), first);
    // One summary once it is due, addressed to nobody, names each new file and quotes nothing.
    let turns = || desk.kit.said_in(&desk.room);
    assert!(turns().is_empty());
    let deliveries = json!([send(7, "message")]);
    for (now, deliveries, count) in [
        (1020, json!([]), 1),
        (1100, deliveries, 1),
        (1140, json!([]), 2),
        (1300, json!([]), 2),
    ] {
        tick["input"] = with(&tick["input"], json!({"now":now, "deliveries":deliveries}));
        desk.told(&tick, &[]).is("done");
        assert_eq!(turns().len(), count, "{now}");
    }
    let summary = turns()[0]["messages"][0]["text"].to_string();
    assert!(first.iter().all(|file| summary.contains(&file.0)) && !summary.contains("second line"));
    assert_eq!(turns()[0]["row"]["addressed_to"], json!([]));

    // The next turn is handed its new paths and what became of its requests, without their words.
    let refs = desk
        .told(&put(&tick, "/phase", json!("before")), &[])
        .is("done")
        .refs
        .to_string();
    let page = fs::read_to_string(desk.root.join("TURN.md")).unwrap();
    for name in [&*first[0].0, "sent/01-task.json", "refused/03-message.json"] {
        assert!(refs.contains(name) && page.contains(name), "{name}");
    }
    assert!(!page.contains("private") && !page.contains("second line") && !page.contains("beans"));
}
