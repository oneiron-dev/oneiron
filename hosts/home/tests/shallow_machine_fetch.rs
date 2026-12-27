//! Integration proof for `shallow-machine-fetches-what-it-opens`:
//! Two real `oneiron` processes — a home machine and a second machine joined at the DEFAULT
//! (shallow) residence level (never set to FullCopy) — proving:
//! 1. Thin index offline: before opening anything, cut the link -> the shallow machine lists
//!    rooms, tasks, and notes by title and time from its thin index (respecting room rosters
//!    and held-row visibility) while holding NO bodies/turns of unopened rooms.
//! 2. On-demand fetch + auth: reconnect -> reading a room's turns, `tasks.list`, and one note
//!    at the shallow machine's door fetches from home and matches home's answer for that caller,
//!    while an unauthorized caller cannot read held/private notes or rooms they are not in.
//! 3. Offline persistence: cut the link -> the exact same reads still answer from the shallow
//!    machine's local store.
//! 4. Auto-follow on reconnect & unopened room stays index-only: restore the link and post new
//!    turns to the opened room and an unopened second room at home -> the opened room's new turn
//!    appears on the shallow machine automatically via sync (verified offline without re-fetch),
//!    while the unopened second room stores NO turns/bodies on disk.
//! 5. Search online & offline partial: search matching home-only content forwards to home when
//!    online (`partial` absent/false, auth-enforced) and answers locally explicitly marked
//!    `partial: true` when the link is cut.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::rows::conversation::{TABLE_CONVERSATION, TABLE_MESSAGE, TABLE_TURN};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Axis, Place};
use host_home as _;
use host_node::door::{self, OwnKey};
use pack_notes::forms::{CreateArgs as NoteCreateArgs, NoteFound, Overrides};
use pack_notes::note_kinds::Level as NoteLevel;
use pack_talk::kept_forms::conversation_prefix;
use pack_tasks::forms::{Brief, CreateArgs as TaskCreateArgs};
use pack_tasks::tree::Role as TaskRole;
use proofs_host::program::program;
use proofs_host::{Machine, decode, output_of};
use serde_json::{Value, json};
use std::io::Write;
use std::os::unix::fs::symlink;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Node {
    m: Machine,
    program: PathBuf,
    seats: PathBuf,
    host: Option<Child>,
    id_hex: String,
}

impl Drop for Node {
    fn drop(&mut self) {
        if let Some(mut host) = self.host.take() {
            let _ = host.kill();
            let _ = host.wait();
        }
    }
}

impl Node {
    fn make_home() -> Self {
        let program = program();
        let m = Machine::new();
        let out = output_of(
            Command::new(&program)
                .arg("make")
                .arg(m.data())
                .arg(m.keys())
                .args(["--first-person", "Ann"]),
        );
        assert!(
            out.status.success(),
            "make home: {} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let seats = m.folder().join("seats");
        Node {
            m,
            program,
            seats,
            host: None,
            id_hex: String::new(),
        }
    }

    fn make_joining() -> Self {
        let program = program();
        let m = Machine::new();
        let out = output_of(
            Command::new(&program)
                .arg("make")
                .arg(m.data())
                .arg(m.keys())
                .arg("--joining"),
        );
        assert!(
            out.status.success(),
            "make joining: {} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let seats = m.folder().join("seats");
        Node {
            m,
            program,
            seats,
            host: None,
            id_hex: String::new(),
        }
    }

    fn door(&self) -> PathBuf {
        door::door_in(&self.m.keys())
    }

    fn run(&mut self, peer: Option<(&str, &Path)>) {
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.m.folder().join("run.log"))
            .expect("log file");
        let mut cmd = Command::new(&self.program);
        cmd.arg("run")
            .arg(self.m.data())
            .arg(self.m.keys())
            .arg("--seats")
            .arg(&self.seats)
            .stdout(Stdio::null())
            .stderr(log);
        if let Some((peer_id, peer_door)) = peer {
            cmd.arg("--peer")
                .arg(format!("{peer_id}={}", peer_door.display()));
        }
        let child = cmd.spawn().expect("host spawns");
        self.host = Some(child);
        let owner = self.door();
        let start = Instant::now();
        while UnixStream::connect(&self.seats).is_err() || UnixStream::connect(&owner).is_err() {
            if let Some(child) = self.host.as_mut() {
                assert!(
                    child.try_wait().expect("try_wait").is_none(),
                    "host exited early; log: {}",
                    std::fs::read_to_string(self.m.folder().join("run.log")).unwrap_or_default()
                );
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "doors answer within 30s"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        let st = self.status();
        self.id_hex = st["machine"].as_str().expect("machine id").to_owned();
    }

    fn stop(&mut self) {
        if let Some(mut host) = self.host.take() {
            let stopped = door::ask(&self.door(), "stop", &json!({})).expect("stop answers");
            assert_eq!(stopped["result"]["stopping"], true, "{stopped}");
            let start = Instant::now();
            while host.try_wait().expect("try_wait").is_none() {
                assert!(start.elapsed() < Duration::from_secs(30), "host stops");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    fn status(&self) -> Value {
        door::ask(&self.door(), "status", &json!({})).expect("status")["result"].clone()
    }

    fn install(&self, pack: &str) {
        let out = output_of(
            Command::new(&self.program)
                .args(["install", pack])
                .env(door::DOOR_VAR, self.door()),
        );
        assert!(
            out.status.success(),
            "install {pack}: {} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn owner(&self, verb: &str, args: Value, place: Option<&Value>) -> Value {
        let mut params = json!({
            "verb": verb,
            "args": args,
            "call": format!("{verb}-{:?}", Instant::now()),
        });
        if let Some(place) = place {
            params["place"] = place.clone();
        }
        let call = || door::ask(&self.door(), "call", &params).expect("owner call");
        let mut reply = call();
        if reply["result"]["answer"] == "held" {
            let asks = self.owner("checkin.open_asks", Value::Null, None);
            let list = asks.as_array().expect("open asks array");
            let ask = list.last().expect("at least one ask");
            self.owner(
                "checkin.answer",
                json!({
                    "ask": ask["ask"],
                    "effect": ask["effect"],
                    "reply": "ApproveOnce",
                    "proof": "ConfirmByHand",
                }),
                None,
            );
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(start.elapsed() < Duration::from_secs(30), "held resolves");
                std::thread::sleep(Duration::from_millis(100));
                reply = call();
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].take()
    }

    fn owner_raw(&self, verb: &str, args_raw: &str) -> Value {
        let params = json!({
            "verb": verb,
            "args_raw": args_raw,
            "call": format!("{verb}-{:?}", Instant::now()),
        });
        let reply = door::ask(&self.door(), "call", &params).expect("owner_raw");
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"].clone()
    }

    fn enrol_member(&self, label: &str, place: &Value) -> Member {
        let status = self.status();
        let invite = self.owner(
            "people.invite",
            json!({
                "kind": "Human",
                "label": label,
                "lasts": 86_400_000,
                "by_link": false,
                "asks_account": false,
            }),
            None,
        );
        let id = invite["person"].clone();
        self.owner(
            "people.accept",
            json!({ "invitation": invite["invitation"] }),
            None,
        );
        self.owner(
            "grant.give_role",
            json!({
                "holder": { "kind": "Person", "id": id },
                "role": "member",
                "reach": { "At": place },
            }),
            None,
        );
        let folder = self.m.folder().join(format!("key-{label}"));
        let args = OwnKey::make(&folder).expect("key").enrol_args(
            serde_json::from_value(status["vault"].clone()).expect("vault id"),
            serde_json::from_value(id.clone()).expect("person id"),
        );
        self.owner("people.enrol_key", json!(args), None);
        Member { id, folder }
    }

    fn call_as_raw(&self, who: &Member, verb: &str, args: Value, place: &Value) -> Value {
        let key = OwnKey::open(&who.folder).expect("open key");
        let params = json!({ "verb": verb, "place": place, "args": args });
        let (reply, _) = door::call_as(&self.seats, &key, &params.to_string()).expect("call_as");
        reply
    }

    fn call_as_done(&self, who: &Member, verb: &str, args: Value, place: &Value) -> Value {
        let reply = self.call_as_raw(who, verb, args, place);
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"].clone()
    }
}

struct Member {
    id: Value,
    folder: PathBuf,
}

struct Link {
    h_to_s: PathBuf,
    s_to_h: PathBuf,
    h_door: PathBuf,
    s_door: PathBuf,
}

impl Link {
    fn new(dir: &Path, h_door: PathBuf, s_door: PathBuf) -> Self {
        let link = Link {
            h_to_s: dir.join("link-h-to-s"),
            s_to_h: dir.join("link-s-to-h"),
            h_door,
            s_door,
        };
        link.up();
        link
    }

    fn up(&self) {
        self.cut();
        symlink(&self.s_door, &self.h_to_s).expect("symlink h->s");
        symlink(&self.h_door, &self.s_to_h).expect("symlink s->h");
    }

    fn cut(&self) {
        for path in [&self.h_to_s, &self.s_to_h] {
            match std::fs::remove_file(path) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => panic!("cannot cut {}: {e}", path.display()),
            }
        }
    }
}

fn place_in_world(world: Id, name: &str) -> Place {
    Place {
        relationship: Axis::One(Id::of(
            Purpose::new("test.shallow_machine_fetch"),
            &[name.as_bytes()],
        )),
        ..Place::whole_world(world)
    }
}

fn post_turn(node: &Node, who: &Member, room: &Value, room_place: &Value, text: &str) -> Value {
    let page = node.call_as_done(
        who,
        "talk.read.room",
        json!({ "room": room, "after": null, "rows": 64, "order": "NewestFirst" }),
        room_place,
    );
    let head = page["output"]["head"].clone();
    node.call_as_done(
        who,
        "talk.turn.post",
        json!({
            "placing": {
                "room": room,
                "head": head,
                "thread": null,
                "answers": null,
                "addressed": [],
                "once_for": null,
                "continues": null,
                "regenerates": null,
                "started_session": null
            },
            "parts": [{ "text": text, "quote": null }],
            "end": "Complete"
        }),
        room_place,
    )
}

fn make_task(node: &Node, who: &Member, place: &Value, line: &str) -> Value {
    let args = TaskCreateArgs {
        line: line.into(),
        role: TaskRole::Task,
        brief: Brief {
            objective: format!("Objective for {line}"),
            intent: "Verify shallow fetch".into(),
            limits: Vec::new(),
            read_first: Vec::new(),
            done_means: vec!["passes".into()],
            ask_when: Vec::new(),
        },
        parent: None,
        waits_on: Vec::new(),
        due: None,
        type_ref: None,
        assignee: None,
        open_to_take: Some(true),
        watch: false,
        origin: None,
        written_from: Vec::new(),
        caller_key: None,
    };
    node.call_as_done(who, "tasks.create", json!(args), place)
}

fn make_note(
    node: &Node,
    who: &Member,
    place: &Value,
    title: &str,
    text: &str,
    private: bool,
) -> Value {
    let args = NoteCreateArgs {
        kind: "observation".into(),
        title: title.into(),
        text: text.into(),
        tags: Vec::new(),
        about: Vec::new(),
        overrides: Overrides {
            extraction: None,
            level: private.then_some(NoteLevel::WriterOnly),
            retention: None,
            archive_after_days: None,
        },
        source: Source::UserStated,
        written_from: Vec::new(),
        origin: None,
    };
    node.call_as_done(who, "notes.create", json!(args), place)
}

#[test]
fn shallow_machine_thin_index_fetch_auth_offline_follow_and_partial_search() {
    let mut home = Node::make_home();
    let mut shallow = Node::make_joining();
    let link_dir = tempfile::tempdir().expect("link dir");
    let link = Link::new(link_dir.path(), home.door(), shallow.door());

    home.run(None);
    for pack in ["talk", "tasks", "notes"] {
        home.install(pack);
    }

    let world_id = Id::of(Purpose::new("test.shallow_machine_fetch"), &[b"world"]);
    let world_place = serde_json::to_value(Place::whole_world(world_id)).expect("world json");
    let room1_place = serde_json::to_value(place_in_world(world_id, "room1")).expect("room1");
    let room2_place = serde_json::to_value(place_in_world(world_id, "room2")).expect("room2");

    // Enrol Alice and Bob as members at world_place.
    let alice = home.enrol_member("alice", &world_place);
    let bob = home.enrol_member("bob", &world_place);

    // Room 1 ("Workshop"): Alice + Bob. Room 2 ("Secret Archive"): Alice ONLY (never opened on S).
    let room1 = home.owner(
        "scope.make_room",
        json!({ "kind": "group", "title": "Workshop" }),
        Some(&room1_place),
    );
    for who in [&alice, &bob] {
        home.owner(
            "scope.add_to_room",
            json!({ "room": room1, "who": who.id, "history": "Full", "role": null }),
            Some(&room1_place),
        );
    }
    let room2 = home.owner(
        "scope.make_room",
        json!({ "kind": "group", "title": "Secret Archive" }),
        Some(&room2_place),
    );
    home.owner(
        "scope.add_to_room",
        json!({ "room": room2, "who": alice.id, "history": "Full", "role": null }),
        Some(&room2_place),
    );

    // Seed content on home: turns in both rooms, two tasks, two open notes, one private note.
    post_turn(
        &home,
        &alice,
        &room1,
        &room1_place,
        "workshop kickoff turn alpha",
    );
    post_turn(
        &home,
        &alice,
        &room2,
        &room2_place,
        "archive room body never opened on shallow",
    );
    make_task(&home, &alice, &world_place, "Build shallow fetch");
    make_task(&home, &alice, &world_place, "Verify thin index");
    let note1 = make_note(
        &home,
        &alice,
        &world_place,
        "Field Guide",
        "Contains sapphire compass bearing for local offline cache",
        false,
    )["output"]["note"]
        .clone();
    let note2 = make_note(
        &home,
        &alice,
        &world_place,
        "Home Almanac",
        "Contains rare quicksilver almanac formula stored only at home",
        false,
    )["output"]["note"]
        .clone();
    let priv_note = make_note(
        &home,
        &alice,
        &world_place,
        "Alice Secret Diary",
        "Contains obsidian passphrase restricted to Alice alone",
        true,
    )["output"]["note"]
        .clone();

    // Pair shallow machine at the DEFAULT residence level (Shallow — NEVER set FullCopy!).
    let home_id = home.id_hex.clone();
    shallow.run(Some((&home_id, &link.s_to_h)));

    let owner_person = home.status()["first_person"].clone();
    let offer_reply = door::ask(
        &home.door(),
        "call",
        &json!({
            "call": "show-link-shallow",
            "verb": "machine.show_link",
            "args": {
                "reach": "Vault",
                "answer": { "owner": owner_person, "class": "Yours" },
                "temporary": null
            }
        }),
    )
    .expect("show_link");
    assert_eq!(offer_reply["result"]["answer"], "done", "{offer_reply}");

    let mut pair = Command::new(program())
        .args(["pair", "answer"])
        .env(door::DOOR_VAR, shallow.door())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("pair answer spawns");
    pair.stdin
        .take()
        .expect("stdin")
        .write_all(offer_reply["result"].to_string().as_bytes())
        .expect("write offer");
    let answered = pair.wait_with_output().expect("pair answer waits");
    assert!(
        answered.status.success(),
        "pair answer: {} {}",
        String::from_utf8_lossy(&answered.stdout),
        String::from_utf8_lossy(&answered.stderr)
    );
    let pair_json: Value =
        serde_json::from_str(String::from_utf8_lossy(&answered.stdout).trim()).expect("pair json");
    let shallow_id = pair_json["machine"]
        .as_str()
        .expect("shallow id")
        .to_owned();
    let _ = home.owner_raw(
        "machine.redeem",
        pair_json["output_raw"].as_str().expect("answer raw"),
    );

    // Restart home knowing shallow's peer door (via symlinked socket path).
    home.stop();
    home.run(Some((&shallow_id, &link.h_to_s)));

    // Wait for shallow to join AND receive the thin index of rooms, tasks, and notes.
    let start = Instant::now();
    loop {
        let st = shallow.status();
        if st["joined"] == true && st["vault"] == home.status()["vault"] {
            let reply = shallow.call_as_raw(&alice, "replica.thin_index", json!({}), &world_place);
            if reply["result"]["answer"] == "done" {
                let items = reply["result"]["output"]["items"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                let has = |title: &str| items.iter().any(|i| i["title"] == title);
                if has("Workshop")
                    && has("Secret Archive")
                    && has("Build shallow fetch")
                    && has("Verify thin index")
                    && has("Field Guide")
                    && has("Home Almanac")
                    && has("Alice Secret Diary")
                {
                    break;
                }
            }
        }
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "shallow joined and received thin index within 60s; status={}",
            shallow.status()
        );
        std::thread::sleep(Duration::from_millis(150));
    }

    // -------------------------------------------------------------------------
    // 1. Thin index offline: cut link BEFORE opening anything.
    // -------------------------------------------------------------------------
    link.cut();

    let alice_thin = shallow.call_as_done(&alice, "replica.thin_index", json!({}), &world_place);
    let alice_items = alice_thin["output"]["items"]
        .as_array()
        .expect("alice thin index items");
    let has_entry = |items: &[Value], kind: &str, title: &str| {
        items.iter().any(|i| {
            i["kind"] == kind && i["title"] == title && i["time"].as_u64().is_some_and(|t| t > 0)
        })
    };
    assert!(has_entry(alice_items, "scope.room", "Workshop"));
    assert!(has_entry(alice_items, "scope.room", "Secret Archive"));
    assert!(has_entry(alice_items, "tasks.task", "Build shallow fetch"));
    assert!(has_entry(alice_items, "tasks.task", "Verify thin index"));
    assert!(has_entry(alice_items, "notes.note", "Field Guide"));
    assert!(has_entry(alice_items, "notes.note", "Home Almanac"));
    assert!(has_entry(
        alice_items,
        "notes.private_note",
        "Alice Secret Diary"
    ));
    // Tasks & notes are thin-index only (not yet opened locally).
    assert!(
        alice_items
            .iter()
            .filter(|i| i["kind"] != "scope.room")
            .all(|i| i["local"] == false),
        "nothing opened yet: every task/note is thin-index only: {alice_items:?}"
    );

    // Offline `scope.read_rooms` also lists rooms by title.
    let offline_rooms = shallow.call_as_done(&alice, "scope.read_rooms", Value::Null, &world_place);
    let room_titles: Vec<&str> = offline_rooms["output"]
        .as_array()
        .expect("rooms array")
        .iter()
        .filter_map(|r| r["title"].as_str())
        .collect();
    assert!(room_titles.contains(&"Workshop"));
    assert!(room_titles.contains(&"Secret Archive"));

    // Bob's offline thin index MUST hide Secret Archive (not a member) AND Alice's Private Diary!
    let bob_thin = shallow.call_as_done(&bob, "replica.thin_index", json!({}), &world_place);
    let bob_items = bob_thin["output"]["items"]
        .as_array()
        .expect("bob thin index items");
    assert!(has_entry(bob_items, "scope.room", "Workshop"));
    assert!(has_entry(bob_items, "tasks.task", "Build shallow fetch"));
    assert!(has_entry(bob_items, "notes.note", "Field Guide"));
    assert!(
        !bob_items.iter().any(|i| i["title"] == "Secret Archive"),
        "Bob must NOT see Room 2 in thin index: {bob_items:?}"
    );
    assert!(
        !bob_items.iter().any(|i| i["title"] == "Alice Secret Diary"),
        "Bob must NOT see Alice's held private note in thin index: {bob_items:?}"
    );

    // Offline before opening: NO turns of Room 1 or Room 2 and NO note bodies are present locally.
    let r1_offline_before = shallow.call_as_done(
        &alice,
        "talk.read.room",
        json!({ "room": room1, "after": null, "rows": 64, "order": "NewestFirst" }),
        &room1_place,
    );
    assert_eq!(
        r1_offline_before["output"]["turns"]
            .as_array()
            .expect("turns")
            .len(),
        0,
        "unopened room has NO turns offline before opening"
    );
    let n1_offline_before = shallow.call_as_raw(
        &alice,
        "notes.brief.view",
        json!({ "note": note1 }),
        &world_place,
    );
    assert!(
        n1_offline_before.get("error").is_some(),
        "unopened note body is not held offline before opening: {n1_offline_before}"
    );

    // -------------------------------------------------------------------------
    // 2. Reconnect: on-demand fetch + strict caller authorization.
    // -------------------------------------------------------------------------
    link.up();

    let room1_args = json!({ "room": room1, "after": null, "rows": 64, "order": "NewestFirst" });
    let home_r1 = home.call_as_done(&alice, "talk.read.room", room1_args.clone(), &room1_place);
    let shallow_r1 =
        shallow.call_as_done(&alice, "talk.read.room", room1_args.clone(), &room1_place);
    assert_eq!(
        shallow_r1["output"], home_r1["output"],
        "fetched room turns match home door answer"
    );
    assert!(
        shallow_r1["output"]
            .to_string()
            .contains("workshop kickoff turn alpha")
    );

    let tasks_args = json!({
        "asked": null,
        "origin": null,
        "role": null,
        "live_only": false,
        "count": 0
    });
    let home_tasks = home.call_as_done(&alice, "tasks.list", tasks_args.clone(), &world_place);
    let shallow_tasks =
        shallow.call_as_done(&alice, "tasks.list", tasks_args.clone(), &world_place);
    assert_eq!(
        shallow_tasks["output"], home_tasks["output"],
        "fetched tasks.list matches home door answer"
    );
    assert!(
        shallow_tasks["output"]
            .to_string()
            .contains("Build shallow fetch")
    );

    let note1_args = json!({ "note": note1 });
    let home_n1 = home.call_as_done(&alice, "notes.brief.view", note1_args.clone(), &world_place);
    let shallow_n1 =
        shallow.call_as_done(&alice, "notes.brief.view", note1_args.clone(), &world_place);
    assert_eq!(
        shallow_n1["output"], home_n1["output"],
        "fetched note matches home door answer"
    );
    assert!(
        shallow_n1["output"]["text"]
            .as_str()
            .expect("note text")
            .contains("sapphire compass bearing")
    );

    // Unauthorized caller checks through remote fetch:
    // Bob cannot read Alice's private note (either via brief.view or diary.read).
    let home_bob_priv = home.call_as_raw(
        &bob,
        "notes.brief.view",
        json!({ "note": priv_note }),
        &world_place,
    );
    let shallow_bob_priv = shallow.call_as_raw(
        &bob,
        "notes.brief.view",
        json!({ "note": priv_note }),
        &world_place,
    );
    assert_eq!(
        shallow_bob_priv["error"]["data"]["word"], home_bob_priv["error"]["data"]["word"],
        "unauthorized remote fetch matches home refusal: {shallow_bob_priv}"
    );
    assert_eq!(
        shallow_bob_priv["error"]["data"]["word"], "notes.no_such_note",
        "{shallow_bob_priv}"
    );
    let home_bob_diary = home.call_as_raw(
        &bob,
        "notes.diary.read",
        json!({ "note": priv_note, "reason": "" }),
        &world_place,
    );
    let shallow_bob_diary = shallow.call_as_raw(
        &bob,
        "notes.diary.read",
        json!({ "note": priv_note, "reason": "" }),
        &world_place,
    );
    assert_eq!(
        shallow_bob_diary["error"]["data"]["word"], home_bob_diary["error"]["data"]["word"],
        "Bob cannot read Alice's diary via remote fetch: {shallow_bob_diary}"
    );

    // Bob cannot read Room 2 (not a member).
    let room2_args = json!({ "room": room2, "after": null, "rows": 64, "order": "NewestFirst" });
    let home_bob_r2 = home.call_as_raw(&bob, "talk.read.room", room2_args.clone(), &room2_place);
    let shallow_bob_r2 =
        shallow.call_as_raw(&bob, "talk.read.room", room2_args.clone(), &room2_place);
    assert_eq!(
        shallow_bob_r2.get("result").map(|r| &r["output"]),
        home_bob_r2.get("result").map(|r| &r["output"]),
        "Bob's remote room2 read matches home: {shallow_bob_r2} vs {home_bob_r2}"
    );
    assert_eq!(
        shallow_bob_r2.get("error").map(|e| &e["data"]["word"]),
        home_bob_r2.get("error").map(|e| &e["data"]["word"]),
        "Bob's remote room2 error matches home: {shallow_bob_r2} vs {home_bob_r2}"
    );
    assert!(
        !shallow_bob_r2
            .to_string()
            .contains("archive room body never opened on shallow"),
        "Room 2 body must never leak to Bob: {shallow_bob_r2}"
    );

    // Alice CAN read her own private note via shallow fetch, and Bob STILL cannot read it afterward!
    let home_alice_priv = home.call_as_done(
        &alice,
        "notes.brief.view",
        json!({ "note": priv_note }),
        &world_place,
    );
    let shallow_alice_priv = shallow.call_as_done(
        &alice,
        "notes.brief.view",
        json!({ "note": priv_note }),
        &world_place,
    );
    assert_eq!(shallow_alice_priv["output"], home_alice_priv["output"]);
    let shallow_bob_priv_after = shallow.call_as_raw(
        &bob,
        "notes.brief.view",
        json!({ "note": priv_note }),
        &world_place,
    );
    assert_eq!(
        shallow_bob_priv_after["error"]["data"]["word"], "notes.no_such_note",
        "Even after Alice cached her private note on shallow, Bob still cannot read it"
    );

    // -------------------------------------------------------------------------
    // 3. Offline persistence: cut the link -> exact same reads still answer locally!
    // -------------------------------------------------------------------------
    link.cut();

    let offline_r1 =
        shallow.call_as_done(&alice, "talk.read.room", room1_args.clone(), &room1_place);
    assert_eq!(
        offline_r1["output"], home_r1["output"],
        "opened room answers offline"
    );
    let offline_tasks =
        shallow.call_as_done(&alice, "tasks.list", tasks_args.clone(), &world_place);
    assert_eq!(
        offline_tasks["output"], home_tasks["output"],
        "tasks.list answers offline"
    );
    let offline_n1 =
        shallow.call_as_done(&alice, "notes.brief.view", note1_args.clone(), &world_place);
    assert_eq!(
        offline_n1["output"], home_n1["output"],
        "opened note answers offline"
    );
    let offline_alice_priv = shallow.call_as_done(
        &alice,
        "notes.brief.view",
        json!({ "note": priv_note }),
        &world_place,
    );
    assert_eq!(
        offline_alice_priv["output"], home_alice_priv["output"],
        "Alice's cached private note answers offline for Alice"
    );
    let offline_bob_priv = shallow.call_as_raw(
        &bob,
        "notes.brief.view",
        json!({ "note": priv_note }),
        &world_place,
    );
    assert_eq!(
        offline_bob_priv["error"]["data"]["word"], "notes.no_such_note",
        "Alice's cached private note stays hidden from Bob offline"
    );

    // -------------------------------------------------------------------------
    // 4. Auto-follow on reconnect & unopened room stays index-only.
    // -------------------------------------------------------------------------
    link.up();
    post_turn(
        &home,
        &alice,
        &room1,
        &room1_place,
        "auto-followed turn delivered via sync",
    );
    post_turn(
        &home,
        &alice,
        &room2,
        &room2_place,
        "unopened room second turn must never sync",
    );

    // Wait for background sync alone to deliver Room 1's new turn to shallow.
    // We cut the link BEFORE calling `talk.read.room` so we prove 100% that the new turn
    // arrived automatically via sync and NOT via an on-demand re-fetch!
    let start = Instant::now();
    loop {
        link.cut();
        let synced =
            shallow.call_as_done(&alice, "talk.read.room", room1_args.clone(), &room1_place);
        if synced["output"]
            .to_string()
            .contains("auto-followed turn delivered via sync")
        {
            break;
        }
        link.up();
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "new turn in opened room synced automatically within 60s; got {synced}"
        );
        std::thread::sleep(Duration::from_millis(300));
    }

    // Stop shallow and inspect its actual on-disk Store to verify ZERO content of unopened Room 2
    // and ZERO body of unopened Note 2!
    shallow.stop();
    let room2_id: Id = serde_json::from_value(room2.clone()).expect("room2 id");
    let room2_conv_prefix = conversation_prefix(room2_id);
    let stored_rows = shallow.m.stored_rows();
    assert!(
        shallow
            .m
            .a_stored_row_holds(b"auto-followed turn delivered via sync"),
        "opened room 1's synced turn is persisted in shallow's Store"
    );
    assert!(
        !shallow
            .m
            .a_stored_row_holds(b"archive room body never opened on shallow")
            && !shallow
                .m
                .a_stored_row_holds(b"unopened room second turn must never sync"),
        "unopened room 2 has NO turn bodies stored on shallow machine"
    );
    assert!(
        stored_rows.iter().all(|(k, _)| {
            !(matches!(
                &k.table,
                t if *t == TABLE_CONVERSATION || *t == TABLE_TURN || *t == TABLE_MESSAGE
            ) && k.key.starts_with(&room2_conv_prefix))
        }),
        "unopened room 2 has NO conversation/turn/message rows on shallow machine"
    );
    assert!(
        !shallow.m.a_stored_row_holds(b"quicksilver almanac formula"),
        "unopened note 2 body is NOT stored on shallow machine"
    );
    assert!(
        shallow.m.a_stored_row_holds(b"Home Almanac"),
        "unopened note 2 keeps its thin index title on shallow machine"
    );

    // Restart shallow for search checks!
    link.up();
    shallow.run(Some((&home_id, &link.s_to_h)));

    // -------------------------------------------------------------------------
    // 5. Search online (forwarded to home, complete) & offline (local + partial: true).
    // -------------------------------------------------------------------------
    let find_remote = json!({ "words": "quicksilver", "kind": null, "count": null });
    let online_find = shallow.call_as_done(&alice, "notes.find", find_remote.clone(), &world_place);
    let online_notes = online_find["output"].as_array().expect("found array");
    assert_eq!(
        online_notes.len(),
        1,
        "online find matched home-only note2: {online_find}"
    );
    assert_eq!(online_notes[0]["note"]["note"], note2);
    assert_ne!(
        online_find.get("partial"),
        Some(&json!(true)),
        "online forwarded search is complete, not partial: {online_find}"
    );
    assert_ne!(
        online_find["receipt"].get("partial"),
        Some(&json!(true)),
        "online forwarded receipt is not partial: {online_find}"
    );

    // Core `memory.search` online also forwards to home and finds note2!
    let mem_search_args = json!({
        "words": "quicksilver",
        "vector": null,
        "tables": ["memory.entity"],
        "limit": 10
    });
    let online_mem = shallow.call_as_done(
        &alice,
        "memory.search",
        mem_search_args.clone(),
        &world_place,
    );
    assert!(
        !online_mem["output"].as_array().expect("hits").is_empty(),
        "online memory.search finds home-only note2: {online_mem}"
    );
    assert_ne!(online_mem.get("partial"), Some(&json!(true)));

    // Online forwarded search preserves authorization: Bob searching Alice's private word gets 0 hits!
    let bob_find_priv = shallow.call_as_done(
        &bob,
        "notes.find",
        json!({ "words": "obsidian", "kind": null, "count": null }),
        &world_place,
    );
    assert!(
        bob_find_priv["output"]
            .as_array()
            .expect("bob found")
            .is_empty(),
        "Bob must NOT find Alice's private note via forwarded search: {bob_find_priv}"
    );

    // Cut the link: offline search answers from local store AND explicitly marks `partial: true`!
    link.cut();
    let offline_find_remote = shallow.call_as_done(&alice, "notes.find", find_remote, &world_place);
    assert!(
        offline_find_remote["output"]
            .as_array()
            .expect("offline found")
            .is_empty(),
        "home-only note2 is not local when offline: {offline_find_remote}"
    );
    assert_eq!(
        offline_find_remote.get("partial"),
        Some(&json!(true)),
        "offline notes.find MUST be explicitly marked partial: {offline_find_remote}"
    );
    assert_eq!(
        offline_find_remote["receipt"].get("partial"),
        Some(&json!(true)),
        "offline notes.find receipt MUST be marked partial: {offline_find_remote}"
    );

    // Offline search matching locally opened Note 1 returns Note 1 AND STILL marks `partial: true`!
    let offline_find_local = shallow.call_as_done(
        &alice,
        "notes.find",
        json!({ "words": "sapphire", "kind": null, "count": null }),
        &world_place,
    );
    let local_hits = offline_find_local["output"].as_array().expect("local hits");
    assert_eq!(
        local_hits.len(),
        1,
        "local opened note1 found offline: {offline_find_local}"
    );
    assert_eq!(local_hits[0]["note"]["note"], note1);
    let raw = hex::decode_vec_any_case(offline_find_local["output_raw"].as_str().unwrap()).unwrap();
    let found: Vec<NoteFound> =
        serde_json::from_value(offline_find_local["output"].clone()).unwrap();
    assert_eq!(decode::<Vec<NoteFound>>(&raw), found);
    assert_eq!(
        offline_find_local.get("partial"),
        Some(&json!(true)),
        "offline search on shallow copy MUST still be marked partial: {offline_find_local}"
    );

    let offline_mem = shallow.call_as_done(&alice, "memory.search", mem_search_args, &world_place);
    assert!(
        offline_mem["output"]
            .as_array()
            .expect("offline mem hits")
            .is_empty()
    );
    assert_eq!(
        offline_mem.get("partial"),
        Some(&json!(true)),
        "offline memory.search MUST be explicitly marked partial: {offline_mem}"
    );
    assert_eq!(offline_mem["receipt"].get("partial"), Some(&json!(true)));

    shallow.stop();
    home.stop();
}
