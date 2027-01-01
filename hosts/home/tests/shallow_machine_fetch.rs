//! Two real hosts. The default shallow copy learns titles, fetches bodies on demand,
//! and follows only the rooms it opened. All checks use the same two human keys.
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::rows::conversation::{TABLE_CONVERSATION, TABLE_MESSAGE, TABLE_TURN};
use core_pack_api::rows::scope::{Axis, Place};
use host_home as _;
use pack_notes::forms::NoteFound;
use pack_notes::note_kinds::Level;
use pack_talk::kept_forms::conversation_prefix;
use pack_tasks::forms::CreateArgs;
use proofs_host::decode;
use proofs_host::program::{Home, Seat, fed, note, output, read, said, text, wait_within, word};
use serde_json::{Value, json};
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::time::Duration;

const WORLD: Purpose = Purpose::new("test.shallow_machine_fetch");
const SYNC: Duration = Duration::from_secs(60);
const OPENED: &str = "workshop kickoff turn alpha";
const HIDDEN: &str = "archive room body never opened on shallow";
const FOLLOWED: &str = "auto-followed turn delivered via sync";
const UNOPENED: &str = "unopened room second turn must never sync";

struct Link([(PathBuf, PathBuf); 2]);

impl Link {
    fn pair(home: &mut Home, shallow: &mut Home) -> Self {
        let link = Self([
            (home.file("to-shallow"), shallow.door.clone()),
            (shallow.file("to-home"), home.door.clone()),
        ]);
        link.up();
        shallow.with_peer(text(&home.status["machine"]), link.0[1].0.to_str().unwrap());
        let offer = home.ask(
            "call",
            json!({
                "call": "show-link-shallow", "verb": "machine.show_link",
                "args": {"reach": "Vault", "temporary": null,
                         "answer": {"owner": home.first_person(), "class": "Yours"}}
            }),
        );
        assert_eq!(offer["result"]["answer"], "done", "{offer}");
        let answer = fed(
            shallow.program().args(["pair", "answer"]),
            offer["result"].to_string().as_bytes(),
        );
        let pair: Value = serde_json::from_str(&said(answer)).unwrap();
        let redeemed = home.ask(
            "call",
            json!({
                "call": "redeem-shallow", "verb": "machine.redeem", "args_raw": pair["output_raw"]
            }),
        );
        assert_eq!(redeemed["result"]["answer"], "done", "{redeemed}");
        home.with_peer(text(&pair["machine"]), link.0[0].0.to_str().unwrap());
        link
    }

    fn up(&self) {
        for (path, door) in &self.0 {
            symlink(door, path).unwrap();
        }
    }

    fn cut(&self) {
        for (path, _) in &self.0 {
            std::fs::remove_file(path).unwrap();
        }
    }
}

struct Read<'a> {
    place: &'a Value,
    verb: &'static str,
    args: Value,
}

impl Read<'_> {
    fn raw(&self, host: &Home, who: &Seat) -> Value {
        host.call_as(who, self.place, self.verb, self.args.clone())
    }

    fn get(&self, host: &Home, who: &Seat) -> Value {
        output(self.raw(host, who))
    }

    fn search(&self, host: &Home, who: &Seat, partial: bool) -> Value {
        let result = self.raw(host, who)["result"].take();
        assert_eq!(result["answer"], "done", "{result}");
        for source in [&result, &result["receipt"]] {
            assert_eq!(source["partial"] == true, partial, "{result}");
        }
        result
    }
}

struct Room {
    id: Value,
    place: Value,
}

impl Room {
    fn create(home: &Home, world: Id, label: &str, title: &str, members: &[&Seat]) -> Self {
        let place = json!(Place {
            relationship: Axis::One(Id::of(WORLD, &[label.as_bytes()])),
            ..Place::whole_world(world)
        });
        let id = home.owner_at(
            &place,
            "scope.make_room",
            json!({"kind":"group", "title": title}),
        );
        for who in members {
            home.owner_at(
                &place,
                "scope.add_to_room",
                json!({
                    "room": id, "who": who.id, "history": "Full", "role": null
                }),
            );
        }
        Self { id, place }
    }

    fn turns(&self) -> Read<'_> {
        Read {
            place: &self.place,
            verb: "talk.read.room",
            args: json!({"room": self.id, "after": null, "rows": 64, "order":"NewestFirst"}),
        }
    }

    fn post(&self, home: &Home, who: &Seat, text: &str) {
        let head = self.turns().get(home, who)["head"].take();
        let post = json!({
            "placing": {"room": self.id, "head": head, "thread": null, "answers": null,
                        "addressed": [], "once_for": null, "continues": null,
                        "regenerates": null, "started_session": null},
            "parts": [{"text": text, "quote": null}], "end": "Complete"
        });
        output(home.call_as(who, &self.place, "talk.turn.post", post));
    }
}

#[test]
fn shallow_machine_thin_index_fetch_auth_offline_follow_and_partial_search() {
    let mut home = Home::of_its_own(&["talk", "tasks", "notes"]);
    let world = Id::of(WORLD, &[b"world"]);
    let place = &json!(Place::whole_world(world));
    let [alice, bob] = ["alice", "bob"].map(|name| {
        let who = home.person(name);
        home.member_at(&who, place);
        who
    });
    let workshop = Room::create(&home, world, "room1", "Workshop", &[&alice, &bob]);
    let archive = Room::create(&home, world, "room2", "Secret Archive", &[&alice]);
    workshop.post(&home, &alice, OPENED);
    archive.post(&home, &alice, HIDDEN);
    for line in ["Build shallow fetch", "Verify thin index"] {
        let mut task = CreateArgs::line(line);
        task.open_to_take = Some(true);
        task.brief.objective = format!("Objective for {line}");
        task.brief.intent = "Verify shallow fetch".into();
        task.brief.done_means.push("passes".into());
        output(home.call_as(&alice, place, "tasks.create", json!(task)));
    }
    let create = |title, words, level: Option<Level>| {
        let mut args = note("observation", title, words, &[]);
        args["overrides"]["level"] = json!(level);
        output(home.call_as(&alice, place, "notes.create", args))["note"].take()
    };
    let guide = create(
        "Field Guide",
        "Contains sapphire compass bearing for local offline cache",
        None,
    );
    let almanac = create(
        "Home Almanac",
        "Contains rare quicksilver almanac formula stored only at home",
        None,
    );
    let diary = create(
        "Alice Secret Diary",
        "Contains obsidian passphrase restricted to Alice alone",
        Some(Level::WriterOnly),
    );

    let mut shallow = Home::joining();
    let link = Link::pair(&mut home, &mut shallow);
    let request = |verb, args| Read { place, verb, args };
    let thin = request("replica.thin_index", json!({}));
    let titles = [
        ("scope.room", "Workshop", true),
        ("scope.room", "Secret Archive", false),
        ("tasks.task", "Build shallow fetch", true),
        ("tasks.task", "Verify thin index", true),
        ("notes.note", "Field Guide", true),
        ("notes.note", "Home Almanac", true),
        ("notes.private_note", "Alice Secret Diary", false),
    ];
    wait_within(SYNC, "joining and receiving the thin index", || {
        let status = shallow.ask("status", json!({}))["result"].take();
        if status["joined"] != true || status["vault"] != home.status["vault"] {
            return None;
        }
        let reply = thin.raw(&shallow, &alice);
        let items = reply["result"]["output"]["items"].as_array()?;
        titles
            .iter()
            .all(|(_, title, _)| items.iter().any(|i| i["title"] == *title))
            .then_some(())
    });
    link.cut();
    for who in [&alice, &bob] {
        let index = thin.get(&shallow, who);
        let items = index["items"].as_array().unwrap();
        for (kind, title, shared) in titles {
            if who.id == bob.id && !shared {
                assert!(!items.iter().any(|i| i["title"] == title), "{index}");
            } else {
                assert!(
                    items.iter().any(|i| i["title"] == title
                        && i["kind"] == kind
                        && i["time"].as_u64().is_some_and(|t| t > 0)),
                    "{title}: {index}"
                );
            }
        }
        assert!(
            items
                .iter()
                .all(|i| i["kind"] == "scope.room" || i["local"] == false),
            "{index}"
        );
    }
    let rooms = request("scope.read_rooms", Value::Null).get(&shallow, &alice);
    for title in ["Workshop", "Secret Archive"] {
        assert!(
            rooms
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["title"] == title)
        );
    }
    let turns = workshop.turns();
    let tasks = request(
        "tasks.list",
        json!({
            "asked": null, "origin": null, "role": null, "live_only": false, "count": 0
        }),
    );
    let brief = |id: &Value| request("notes.brief.view", json!({"note": id}));
    let public = brief(&guide);
    let private = brief(&diary);
    assert_eq!(turns.get(&shallow, &alice)["turns"], json!([]));
    assert!(public.raw(&shallow, &alice).get("error").is_some());

    link.up();
    let fetch = |read: &Read| {
        let expected = read.get(&home, &alice);
        assert_eq!(read.get(&shallow, &alice), expected, "{}", read.verb);
        expected
    };
    let opened = fetch(&turns);
    assert!(opened.to_string().contains(OPENED));
    let listed = fetch(&tasks);
    assert!(listed.to_string().contains("Build shallow fetch"));
    let cached = fetch(&public);
    assert!(text(&cached["text"]).contains("sapphire compass bearing"));

    let diary_read = request("notes.diary.read", json!({"note": diary, "reason": ""}));
    for denied in [&private, &diary_read, &archive.turns()] {
        let local = denied.raw(&home, &bob);
        let remote = denied.raw(&shallow, &bob);
        for field in ["/result/output", "/error/data/word"] {
            assert_eq!(remote.pointer(field), local.pointer(field), "{remote}");
        }
        assert!(!remote.to_string().contains(HIDDEN), "{remote}");
        if denied.verb == "notes.brief.view" {
            assert_eq!(word(&remote), "notes.no_such_note");
        }
    }
    let secret = fetch(&private);
    assert_eq!(word(&private.raw(&shallow, &bob)), "notes.no_such_note");
    link.cut();
    for (read, expected) in [
        (&turns, opened),
        (&tasks, listed),
        (&public, cached),
        (&private, secret),
    ] {
        assert_eq!(
            read.get(&shallow, &alice),
            expected,
            "offline {}",
            read.verb
        );
    }
    assert_eq!(word(&private.raw(&shallow, &bob)), "notes.no_such_note");

    link.up();
    workshop.post(&home, &alice, FOLLOWED);
    archive.post(&home, &alice, UNOPENED);
    // Only an offline read distinguishes automatic following from a fresh fetch.
    wait_within(SYNC, "the opened room to follow", || {
        link.cut();
        if turns.get(&shallow, &alice).to_string().contains(FOLLOWED) {
            return Some(());
        }
        link.up();
        None
    });
    shallow.stop();
    let machine = &shallow.machine;
    for (words, stored) in [
        (FOLLOWED, true),
        (HIDDEN, false),
        (UNOPENED, false),
        ("quicksilver almanac formula", false),
        ("Home Almanac", true),
    ] {
        assert_eq!(
            machine.a_stored_row_holds(words.as_bytes()),
            stored,
            "{words}"
        );
    }
    let prefix = conversation_prefix(read(&archive.id));
    for (key, _) in machine.stored_rows() {
        if [TABLE_CONVERSATION, TABLE_TURN, TABLE_MESSAGE].contains(&key.table) {
            assert!(!key.key.starts_with(&prefix), "{key:?}");
        }
    }

    link.up();
    shallow.open();
    let find = |words: &str| {
        request(
            "notes.find",
            json!({"words": words, "kind": null, "count": null}),
        )
    };
    let remote = find("quicksilver");
    let memory = request(
        "memory.search",
        json!({
            "words": "quicksilver", "vector": null, "tables": ["memory.entity"], "limit": 10
        }),
    );
    let one_hit = |result: &Value, note: &Value| {
        let rows = result["output"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(&rows[0]["note"]["note"], note);
    };
    one_hit(&remote.search(&shallow, &alice, false), &almanac);
    assert!(
        !memory.search(&shallow, &alice, false)["output"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(find("obsidian").get(&shallow, &bob), json!([]));
    link.cut();
    assert_eq!(remote.search(&shallow, &alice, true)["output"], json!([]));
    let local = find("sapphire").search(&shallow, &alice, true);
    one_hit(&local, &guide);
    let raw = hex::decode_vec_any_case(text(&local["output_raw"])).unwrap();
    assert_eq!(
        decode::<Vec<NoteFound>>(&raw),
        read::<Vec<NoteFound>>(&local["output"])
    );
    assert_eq!(memory.search(&shallow, &alice, true)["output"], json!([]));
    shallow.stop();
    home.stop();
}
