//! Only the broker can move a request out of a lead's bus outbox.
use proofs_host::kit::{KILL, Kit, cases, list, names_in, put};
use proofs_host::program::{Seat, text, with, world};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

fn filed(root: &Path) -> Vec<(String, String)> {
    let inbox = root.join("INBOX-FROM-THE-BUS");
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

#[test]
fn kit_piece() {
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
    let out = root.join("BUS-OUTBOX");
    fs::create_dir_all(&out).unwrap();
    let answers = [root.join("draft"), root.join("answer")];
    let profile = json!({
        "root":root, "answers":answers, "journal":kit.file("journal"),
        "broker":broker.id, "bus_in":input, "bus_delivery":delivery,
        "roster":{"lead":lead.id, "root":root, "session":"s1", "seat":lead.id},
    });
    let turn = |clean: bool| {
        let turn = json!({"vault":kit.status["vault"], "room":room, "lead":lead.id, "root":root,
            "session":"s1", "answers":answers, "clean":clean});
        let source = kit.filed(&lead, &kit.place, "bus-turn", &turn);
        let settings = json!({"bus":{"outbox_files":3}, "desk":{"bus_gap_minutes":2}});
        let input =
            json!({"clean":clean, "session":"s1", "now":1000, "last_wake":900, "deliveries":[]});
        kit.frame(&lead, &room, "after", &source, settings, input)
    };
    let run = |frame: &Value, replies: &[&str]| {
        let phase = text(&frame["phase"]);
        let seat = if phase == "after" { &lead } else { &receiver };
        kit.answered(seat, phase, &profile, frame, replies)
    };
    let input_count = || {
        let by = |verb, args| kit.by_at(&broker, &input, verb, args);
        let notes = by("notes.list", json!({"tag":"bus-in"}));
        let inputs = list(&notes);
        for meta in inputs {
            let view = by("notes.brief.view", json!({"note":meta["note"]}));
            serde_json::from_str::<Value>(text(&view["text"])).unwrap();
        }
        inputs.len()
    };

    let secret = kit.file("secret.json");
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
    let frame = turn(true);
    let pin = frame["revision"].to_string();

    run(&frame, &[]).because("waiting", "an answer file is not present");
    for file in &answers {
        fs::write(file, "a").unwrap();
    }
    run(&turn(false), &[]).is("waiting");
    run(&put(&frame, "/source", turn(true)["source"].clone()), &[]).is("refused");
    for answer in ["stop", "{bad", "\"another\""] {
        run(&frame, &[answer]).is("waiting");
    }
    assert_eq!(input_count(), 0);
    // Killing the piece after the first write leaves that request journalled.
    run(&frame, &[&pin, KILL]).is(KILL);
    assert_eq!(input_count(), 1);
    for _ in 0..2 {
        run(&frame, &[]).is("waiting");
        assert_eq!(input_count(), 2);
    }

    for name in ["02-link.json", "04-forged.json"] {
        let rule = fs::read_to_string(out.join("refused").join(name)).unwrap();
        assert!(!rule.contains("secret") && !rule.contains("by hand"));
    }

    let deliver = |by: &Seat, order: u32, kind: &str, re: &Value, words: &str| {
        let body = json!({"id":format!("event-{order}"), "kind":kind, "to":lead.id, "actor":by.id,
            "order":order, "thread":"job-4", "re":re, "text":words, "part":1, "parts":1});
        let made = kit.filed(by, &delivery, "bus-delivery", &body);
        json!({"note":made["note"], "pin":made["pin"]})
    };

    let sent = |by| deliver(by, 1, "sent", &json!("req-1"), "taken");
    let told = |bad: &[Value]| run(&put(&frame, "/input/deliveries", json!(bad)), &[]);
    told(&[sent(&lead)]).because("refused", "the bus-delivery note has another writer");
    assert!(!out.join("sent").exists());
    let refusal = deliver(
        &broker,
        2,
        "refused",
        &json!("req-3"),
        "unknown bus name\nprivate",
    );
    told(&[sent(&broker), refusal]).is("done");
    let receipt = fs::read_to_string(out.join("sent/01-task.json")).unwrap();
    assert!(
        receipt.contains("thread: job-4") && receipt.contains("count the beans"),
        "{receipt}"
    );
    let rule = fs::read_to_string(out.join("refused/03-message.json")).unwrap();
    assert_eq!(rule, "unknown bus name\n");
    assert_eq!(names_in(&out), ["05-later.json", "refused", "sent"]);

    // Claims are internal to the broker. The lead sees results and declines.
    let mut tick = with(&turn(true), json!({"phase":"tick"}));
    let pin = tick["revision"].to_string();
    let send = |order, kind: &str| {
        let words = format!("{kind} \u{2116}{order}\nsecond line");
        deliver(&broker, order, kind, &Value::Null, &words)
    };
    tick["input"]["deliveries"] = json!([send(3, "claim"), send(4, "result"), send(5, "decline")]);
    run(&tick, &[&pin, "stop"]).is("waiting");
    assert_eq!(filed(&root).len(), 1);
    run(&tick, &[]).is("done");
    let first = filed(&root);
    assert!(first.len() == 2 && !format!("{first:?}").contains("claim"));
    run(&tick, &[]).is("done");
    assert_eq!(filed(&root), first);

    let turns = || kit.said_in(&room);
    assert!(turns().is_empty());
    let deliveries = json!([send(7, "message")]);
    for (now, deliveries, count) in [
        (1020, json!([]), 1),
        (1100, deliveries, 1),
        (1140, json!([]), 2),
        (1300, json!([]), 2),
    ] {
        tick["input"] = with(&tick["input"], json!({"now":now, "deliveries":deliveries}));
        run(&tick, &[]).is("done");
        assert_eq!(turns().len(), count, "{now}");
    }
    let summary = turns()[0]["messages"][0]["text"].to_string();
    assert!(first.iter().all(|file| summary.contains(&file.0)) && !summary.contains("second line"));
    assert_eq!(turns()[0]["row"]["addressed_to"], json!([]));

    let refs = run(&put(&tick, "/phase", json!("before")), &[])
        .is("done")
        .refs
        .to_string();
    let page = fs::read_to_string(root.join("TURN.md")).unwrap();
    for name in [&*first[0].0, "sent/01-task.json", "refused/03-message.json"] {
        assert!(refs.contains(name) && page.contains(name), "{name}");
    }
    assert!(!page.contains("private") && !page.contains("second line") && !page.contains("beans"));
}
