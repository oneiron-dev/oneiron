//! A real room, two keys, and the Owner's answer template from the M2 attachment.
use core_gate::core_body::part_b::people;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::scope::Place;
use host_home as _;
use host_node::{
    door::{self, OwnKey},
    hook,
};
use proofs_host::{Build, Machine, Vault};
use serde_json::{Value, json};
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

fn build() -> Build {
    Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_talk::declaration(), pack_talk::body())
}

struct Seat {
    machine: Machine,
    place: Place,
    folder: PathBuf,
    socket: PathBuf,
    room: Value,
    lead: Id,
    owner: Id,
}

struct Stop<'a>(&'a Path);
impl Drop for Stop<'_> {
    fn drop(&mut self) {
        let _ = door::ask(self.0, "stop", &json!({}));
    }
}

fn attached(indexed: bool, test: impl FnOnce(&Seat)) {
    let place = Place::whole_world(Id::of(Purpose::new("answers.test"), &[b"place"]));
    let mut v = Vault::open(build());
    v.install(&pack_notes::declaration());
    v.install(&pack_talk::declaration());
    v.never_ask_for_reversible_work();
    // Invite without a device key: the CLI seat enrolls its own first key below.
    let invite = people::InviteArgs {
        kind: PersonKind::Human,
        label: "Lead".into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: people::Invited = v.owner(people::INVITE, &invite, place);
    let person = invited.person;
    let accept = people::InvitationArgs {
        invitation: invited.invitation,
    };
    proofs_host::done(
        v.owner_answer(people::ACCEPT, &accept, place),
        &people::ACCEPT,
    );
    v.give(
        Holder::person(person),
        Some(roles::MEMBER),
        &[],
        Reach::At(place),
    );
    let folder = v.machine.folder().join("seat");
    let vault = v.host().gate().open_report().unwrap().vault;
    let args = OwnKey::make(&folder).unwrap().enrol_args(vault, person);
    let answer = v.owner_answer(people::ENROL_KEY, &args, place);
    v.done_or_confirmed(answer, &people::ENROL_KEY);
    let owner = v.owner_person().0;
    v.close();
    let socket = v.machine.folder().join("door");
    let mut f = Seat {
        machine: v.machine,
        place,
        folder,
        socket,
        room: Value::Null,
        lead: person.0,
        owner,
    };
    thread::scope(|s| {
        let server = s.spawn(|| {
            pack_talk::writes_room_index(indexed);
            let mut opening = f.machine.opening();
            let b = build();
            opening.compiled = b.compiled;
            opening.bodies = b.bodies;
            opening.forms = vec![pack_notes::forms, pack_talk::forms];
            proofs_host::open(opening).serve(&f.socket).unwrap();
        });
        let at = Instant::now();
        while UnixStream::connect(&f.socket).is_err() {
            assert!(!server.is_finished() && at.elapsed() < Duration::from_secs(20));
            thread::yield_now();
        }
        let _stop = Stop(&f.socket);
        f.room = f.owner("scope.make_room", Value::Null);
        test(&f);
    });
}

impl Seat {
    fn join(&self, history: &str) {
        self.owner(
            "scope.add_to_room",
            json!({"room":self.room,"who":self.lead,"history":history,"role":null}),
        );
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        let params = json!({"verb":verb,"args":args,"place":self.place});
        let reply = door::ask(&self.socket, "call", &params).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn call(&self, verb: &str, args: Value) -> Value {
        let key = OwnKey::open(&self.folder).unwrap();
        let params = json!({"verb":verb,"args":args,"place":self.place});
        let (reply, _) = door::call_as(&self.socket, &key, &params.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn program(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_oneiron"));
        cmd.env(door::DOOR_VAR, &self.socket)
            .env(hook::AS_VAR, &self.folder)
            .env(hook::PLACE_VAR, json!(self.place).to_string())
            .env(hook::ROOM_VAR, self.room.as_str().unwrap())
            .env_remove(hook::TABLE_VAR)
            .env_remove(hook::SESSION_VAR);
        cmd
    }

    fn hook(&self, args: &[&str], input: Value) -> String {
        let mut child = self
            .program()
            .arg("hook")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        if !input.is_null() {
            writeln!(child.stdin.take().unwrap(), "{input}").unwrap();
        }
        let result = child.wait_with_output().unwrap();
        assert!(
            result.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).unwrap()
    }
}

fn check_declaration() {
    use core_pack_api::forms::Walked;
    use pack_talk::forms::{RelayTurnRead, RoomPageWithSources, names};
    use pack_talk::verbs;
    use std::any::type_name;

    let declaration = pack_talk::declaration();
    let mut forms = core_pack_api::FormNames::default();
    pack_talk::forms(&mut forms);
    forms.against(&declaration).unwrap();
    // Both reads keep the forms they declared; the shapes behind them now carry the link.
    for (verb, output, shape) in [
        (
            verbs::READ_ROOM,
            names::ROOM_PAGE,
            type_name::<RoomPageWithSources>(),
        ),
        (
            verbs::READ_TURN,
            names::TURN_READ,
            type_name::<RelayTurnRead>(),
        ),
    ] {
        let read = declaration.verbs.iter().find(|v| v.name == verb).unwrap();
        assert_eq!(read.output, output);
        assert!(forms.0.contains(&(output, Walked::Form(shape))), "{verb}");
    }
}

fn owner_answer(f: &Seat, ask: &Value) -> Value {
    let template = include_str!("../../../tools/m2/attach.sh")
        .lines()
        .find_map(|line| line.strip_prefix("M2_ANSWER='"))
        .unwrap()
        .strip_suffix('\'')
        .unwrap();
    let args = template
        .replace("@ROOM@", f.room.as_str().unwrap())
        .replace("@PERSON@", &f.lead.to_hex())
        .replace("TURN", ask["turn"].as_str().unwrap())
        .replace("MESSAGE", ask["messages"][0].as_str().unwrap())
        .replace("ANSWER", r"Use blue.\n\nKeep the white border.");
    f.owner("talk.turn.post", serde_json::from_str(&args).unwrap())
}

fn check_reads(f: &Seat, ask: &Value, reply: &Value) {
    use pack_talk::forms::{AnsweredLink, BodyLimit, RoomPageWithSources, TurnHeader, TurnRead};

    // Only the reply is on this page. Its header must identify the off-page ask.
    let page = f.call(
        "talk.read.room",
        json!({"room": f.room, "order":"NewestFirst", "after":null, "rows":1, "limit":0}),
    );
    let header = &page["turn_headers"][0];
    assert_eq!(header["turn"], reply["turn"]);
    assert_eq!(header["answered"]["message"], ask["messages"][0]);
    assert_eq!(header["messages"][0]["text"], "Use blue.");
    let link = json!({"message":ask["messages"][0], "turn":ask["turn"], "author":f.lead});
    assert_eq!(header["answered"], link);
    let read = f.call(
        "talk.read.turn",
        json!({"room":f.room, "turn":reply["turn"]}),
    );
    assert_eq!(read["turn"]["answered"], link);
    let full = f.call(
        "talk.read.room",
        json!({"room": f.room, "order":"NewestFirst", "after":null, "rows":1}),
    );
    assert_eq!(full["turns"][0], read["turn"]);
    assert_eq!(read["turn"]["row"]["author"], json!(f.owner));
    let page: RoomPageWithSources = serde_json::from_value(page).unwrap();
    let whole: TurnRead = serde_json::from_value(read).unwrap();
    let expected = AnsweredLink {
        message: serde_json::from_value(ask["messages"][0].clone()).unwrap(),
        turn: serde_json::from_value(ask["turn"].clone()).unwrap(),
        author: f.lead,
    };
    assert_eq!(page.page.turn_headers[0].answered, Some(expected));
    let seen = whole.turn.unwrap();
    assert_eq!(seen.answered, Some(expected));
    assert_eq!(
        TurnHeader::of(&seen, BodyLimit(0)),
        page.page.turn_headers[0]
    );
    let bytes = postcard::to_allocvec(&expected).unwrap();
    assert_eq!(
        postcard::from_bytes::<AnsweredLink>(&bytes).unwrap(),
        expected
    );
}

fn post(room: &Value, head: &Value, to: Option<Id>, text: &str) -> Value {
    let addressed: Vec<_> = to.map(|id| json!({"Person":id})).into_iter().collect();
    json!({
        "placing":{"room":room, "head":head, "addressed":addressed},
        "parts":[{"text":text}], "end":"Complete"
    })
}

fn check_withheld(f: &Seat) {
    let room = &f.room;
    let ask = f.owner(
        "talk.turn.post",
        post(room, &Value::Null, Some(f.owner), "Before joining"),
    );
    f.machine.later(1_000);
    f.join("FromNow");
    f.machine.later(1_000);
    let reply = f.owner(
        "talk.turn.carry_answer",
        json!({"room":room,"ask":ask["turn"],"text":"After joining"}),
    );
    let read = json!({"room":room,"turn":reply["turn"]});
    let owner = f.owner("talk.read.turn", read.clone());
    assert_eq!(owner["turn"]["answered"]["turn"], ask["turn"]);
    let whole = f.call("talk.read.turn", read);
    assert_eq!(whole["turn"]["turn"], reply["turn"]);
    assert!(whole["turn"]["row"]["answers"].is_null());
    assert!(whole["turn"]["messages"][0]["row"]["answers"].is_null());
    assert_eq!(whole["turn"].get("answered"), Some(&Value::Null));
    let page = f.call("talk.read.room", json!({"room":room,"limit":0}));
    let header = &page["turn_headers"][0];
    assert_eq!(header["turn"], reply["turn"]);
    assert_eq!(header.get("answered"), Some(&Value::Null));
}

fn across_threads(f: &Seat, ask: &Value, head: &Value) -> Value {
    // A plain turn of mine isn't an ask, even if its answer sits under the ask.
    let note = f.call("talk.turn.post", post(&f.room, head, None, "A plain turn"));
    let reply = |root: &Value, target: &Value, text: &str| {
        f.machine.later(1);
        let mut args = post(&f.room, &root["turn"], Some(f.lead), text);
        args["placing"]["thread"] = root["turn"].clone();
        args["placing"]["answers"] = target["messages"][0].clone();
        f.owner("talk.turn.post", args)
    };
    let other = reply(ask, &note, "Not an answer to an ask");
    let read = f.call(
        "talk.read.turn",
        json!({"room":f.room,"turn":other["turn"]}),
    );
    assert_eq!(read["turn"]["row"]["answers"], note["messages"][0]);
    assert_eq!(read["turn"].get("answered"), Some(&Value::Null));
    // Conversely, a second reply to the very same message counts even here.
    let long = format!(
        "Or use navy.\n{}\nRight through the end.",
        "stripe ".repeat(1600)
    );
    reply(&note, ask, &long)
}

#[test]
fn linked_room_answers() {
    check_declaration();
    for indexed in [true, false] {
        attached(indexed, check_withheld);
        attached(indexed, check_recall);
    }
}

fn check_recall(f: &Seat) {
    f.join("Full");
    let ask = f.call(
        "talk.turn.post",
        json!({
            "placing":{"room": f.room, "thread":null, "head":null, "answers":null,
                "addressed":[{"Person":f.owner}], "once_for":null, "continues":null,
                "regenerates":null, "started_session":null},
            "parts":[{"text":"Which colour? Blue?", "quote":null},
                     {"text":"And the border?", "quote":null}], "end":"Complete"
        }),
    );
    f.machine.later(1);
    let reply = owner_answer(f, &ask);
    check_reads(f, &ask, &reply);

    let by = |answer: &Value, mark: &str| {
        format!(
            "- the answer to your ask {}: turn {} in room {}, by {}{mark} at ",
            ask["turn"].as_str().unwrap(),
            answer["turn"].as_str().unwrap(),
            f.room.as_str().unwrap(),
            f.owner.to_hex()
        )
    };
    let byline = by(&reply, "");
    let start = || {
        f.machine.later(1);
        f.hook(&["start"], json!({"session_id":"paint", "prompt":"blue"}))
    };
    for shown in [start(), start()] {
        assert!(
            shown.contains("the answers to your asks and requests (1)"),
            "{shown}"
        );
        assert!(shown.contains(&byline), "{shown}");
        assert!(
            shown.contains("  | Use blue.\n  | \n  | Keep the white border."),
            "{shown}"
        );
        assert_eq!(shown.matches("Use blue.").count(), 1, "{shown}");
        let (before, ranked) = shown.split_once("\nrecalled:\n").unwrap();
        assert!(before.contains(&byline));
        let ranked_turn = |t: &Value| format!("- turn {} in room ", t["turn"].as_str().unwrap());
        assert!(ranked.contains(&ranked_turn(&ask)), "{shown}");
        assert!(!ranked.contains(&ranked_turn(&reply)), "{shown}");
    }
    // A new answer to the last message of the same ask, on the trunk. Its
    // prefix and its link must yield one entry, still explicitly carried.
    f.machine.later(1);
    let carried = f.owner(
        "talk.turn.carry_answer",
        json!({"room":f.room, "ask":ask["turn"], "text":"Make that border wider."}),
    );
    let whole = f.call(
        "talk.read.turn",
        json!({"room":f.room, "turn":carried["turn"]}),
    );
    assert_eq!(whole["turn"]["answered"]["message"], ask["messages"][1]);
    assert_eq!(whole["turn"]["answered"]["turn"], ask["turn"]);
    let both = start();
    let second = by(&carried, " (carried, not signed by the Owner)");
    assert!(
        both.contains("the answers to your asks and requests (2)"),
        "{both}"
    );
    assert!(
        both.find(&byline).unwrap() < both.find(&second).unwrap(),
        "{both}"
    );
    // Put both replies behind the hook's newest page of 64 turns. Its first
    // walk must find them; the next start reuses that walk for the older turns.
    let mut head =
        f.call("talk.read.room", json!({"room":f.room,"rows":1,"limit":0}))["head"].clone();
    for _ in 0..64 {
        let next = f.owner("talk.turn.post", post(&f.room, &head, None, "Other work"));
        head = next["turn"].clone();
    }
    let walked = start();
    assert!(walked.find(&byline).unwrap() < walked.find(&second).unwrap());
    let third = across_threads(f, &ask, &head);
    let all = start();
    assert!(
        all.contains("the answers to your asks and requests (3)"),
        "{all}"
    );
    assert!(all.contains(&by(&third, "")), "{all}");
    assert!(all.contains("  | Or use navy."), "{all}");
    assert!(all.starts_with("the start in parts: "), "{all}");
    let tail = all.find("  | Right through the end.").unwrap();
    assert!(tail < all.find("the end of the start: ").unwrap(), "{all}");
    assert!(!all.contains("  | Not an answer to an ask"), "{all}");
    f.machine.later(1);
    let end = f.hook(
        &["end"],
        json!({"session_id":"paint", "asked":"blue", "said":"done"}),
    );
    assert!(end.starts_with("kept turn "), "{end}");
    let later = start();
    assert!(
        !later.contains("the answers to your asks and requests"),
        "{later}"
    );
}
