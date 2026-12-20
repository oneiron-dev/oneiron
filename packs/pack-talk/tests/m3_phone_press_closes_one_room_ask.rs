//! Room choice creation (`talk.turn.choice`), `Choice` read projection (`talk.relay.read`),
//! and single-winner settlement via `talk.relay.press` or direct Owner reply through a real
//! linked `oneiron` vault.

use core_pack_api::base::hex;
use pack_talk::forms::{
    RelayEvidence, RelayItem, RelayKind, RelayRead, RelayTurn, RelayTurnRead, TurnRead,
};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const OWNER: &str = "owner";
const LEAD: &str = "lead";
const CARRIER: &str = "carrier";
const RELAY: &str = "relay";
const MEMBER: &str = "member";
const OWNER2: &str = "owner2";

const READ: &str = "talk.relay.read";
const SAY: &str = "talk.relay.say";
const PRESS: &str = "talk.relay.press";
const STOP: &str = "notes.relay_stop";
const CHOICE: &str = "talk.turn.choice";

struct Vault {
    root: PathBuf,
    program: PathBuf,
    node: Option<Child>,
    machine: String,
    owner: String,
    place: Value,
    room: String,
    foreign_place: Value,
    foreign_room: String,
    lead: String,
    carrier: String,
    relay: String,
    member: String,
    call_seq: std::sync::atomic::AtomicU64,
}

impl Drop for Vault {
    fn drop(&mut self) {
        self.stop();
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Vault {
    fn new() -> Self {
        let tmp = Command::new("mktemp")
            .arg("-d")
            .output()
            .expect("mktemp -d");
        assert!(tmp.status.success());
        let root = PathBuf::from(String::from_utf8(tmp.stdout).unwrap().trim());
        let program = std::env::var_os("M1_PROGRAM")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                let exe = std::env::current_exe().unwrap();
                exe.parent().unwrap().parent().unwrap().join("oneiron")
            });
        assert!(
            program.is_file(),
            "missing linked oneiron binary at {}",
            program.display()
        );
        for who in [OWNER, LEAD, CARRIER, RELAY, MEMBER, OWNER2, "relay-key2"] {
            fs::create_dir_all(root.join(format!("home-{who}"))).unwrap();
        }
        let make = Command::new(&program)
            .current_dir(&root)
            .env_clear()
            .env("HOME", root.join("home-owner"))
            .env("M1_CONFIG", "/dev/null")
            .args([
                "make",
                root.join("data").to_str().unwrap(),
                root.join("keys").to_str().unwrap(),
                "--first-person",
                "Owner",
            ])
            .output()
            .expect("oneiron make");
        assert!(
            make.status.success(),
            "oneiron make failed: {} {}",
            String::from_utf8_lossy(&make.stdout),
            String::from_utf8_lossy(&make.stderr)
        );

        let mut v = Self {
            root,
            program,
            node: None,
            machine: String::new(),
            owner: String::new(),
            place: Value::Null,
            room: String::new(),
            foreign_place: Value::Null,
            foreign_room: String::new(),
            lead: String::new(),
            carrier: String::new(),
            relay: String::new(),
            member: String::new(),
            call_seq: std::sync::atomic::AtomicU64::new(1),
        };
        v.start();
        let status = v.status();
        v.machine = status["machine"].as_str().unwrap().to_owned();
        v.owner = status["first_person"].as_str().unwrap().to_owned();
        v.install("notes");
        v.install("talk");
        v.install("tasks");
        v.wait_for_verbs(&[CHOICE, PRESS, READ, SAY, STOP, "tasks.ask", "tasks.answer"]);

        v.place = v.fresh_place();
        v.foreign_place = v.fresh_place();
        v.room = v.make_room(&v.place);
        v.foreign_room = v.make_room(&v.foreign_place);

        // Lead agent with ordinary member role in room P and foreign room Q.
        v.lead = v.make_agent(LEAD, "lead");
        v.give_role(&v.lead, "member", &v.place);
        v.give_role(&v.lead, "member", &v.foreign_place);
        v.never_ask(&v.lead);
        v.add_to_room(&v.place, &v.room, &v.lead);
        v.add_to_room(&v.foreign_place, &v.foreign_room, &v.lead);

        // Carrier agent with carrier powers only (no role).
        v.carrier = v.make_agent(CARRIER, "carrier");
        v.give_ordinary(
            &v.carrier,
            &v.place,
            &[
                "talk.wake.read",
                "talk.wake.take",
                "talk.read.place_asks",
                "talk.turn.job_end",
                "talk.turn.carry_answer",
            ],
        );
        v.never_ask(&v.carrier);
        v.add_to_room(&v.place, &v.room, &v.carrier);

        // Relay agent: dedicated key, NO role, NO ambient powers.
        v.relay = v.make_agent(RELAY, "relay");
        v.never_ask(&v.relay);
        v.add_to_room(&v.place, &v.room, &v.relay);
        v.add_to_room(&v.foreign_place, &v.foreign_room, &v.relay);

        // Extra ordinary member agent (not asked, not Owner).
        v.member = v.make_agent(MEMBER, "member");
        v.give_role(&v.member, "member", &v.place);
        v.never_ask(&v.member);
        v.add_to_room(&v.place, &v.room, &v.member);
        v
    }

    fn next_call(&self, tag: &str) -> String {
        let n = self
            .call_seq
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        format!("{tag}-{n}")
    }

    fn start(&mut self) {
        let log = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.root.join("run.log"))
            .unwrap();
        let err = log.try_clone().unwrap();
        let child = Command::new(&self.program)
            .current_dir(&self.root)
            .env_clear()
            .env("HOME", self.root.join("home-owner"))
            .env("M1_CONFIG", "/dev/null")
            .args([
                "run",
                self.root.join("data").to_str().unwrap(),
                self.root.join("keys").to_str().unwrap(),
                "--seats",
                self.root.join("seats").to_str().unwrap(),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(err))
            .spawn()
            .expect("spawn oneiron run");
        self.node = Some(child);
        let deadline = Instant::now() + Duration::from_secs(30);
        let door = self.root.join("keys/door");
        let seats = self.root.join("seats");
        while Instant::now() < deadline {
            if door.exists() && seats.exists() {
                let out = Command::new(&self.program)
                    .current_dir(&self.root)
                    .env_clear()
                    .env("HOME", self.root.join("home-owner"))
                    .env("M1_CONFIG", "/dev/null")
                    .env("ONEIRON_DOOR", &door)
                    .arg("status")
                    .output()
                    .unwrap();
                if out.status.success() {
                    return;
                }
            }
            thread::sleep(Duration::from_millis(100));
        }
        let log_text = fs::read_to_string(self.root.join("run.log")).unwrap_or_default();
        panic!("oneiron node did not become ready in time:\n{log_text}");
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.node.take() {
            let _ = Command::new(&self.program)
                .current_dir(&self.root)
                .env_clear()
                .env("HOME", self.root.join("home-owner"))
                .env("M1_CONFIG", "/dev/null")
                .env("ONEIRON_DOOR", self.root.join("keys/door"))
                .arg("stop")
                .output();
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline {
                if child.try_wait().ok().flatten().is_some() {
                    return;
                }
                thread::sleep(Duration::from_millis(50));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn restart(&mut self) {
        self.stop();
        let _ = fs::remove_file(self.root.join("keys/door"));
        let _ = fs::remove_file(self.root.join("seats"));
        self.start();
    }

    fn status(&self) -> Value {
        let out = Command::new(&self.program)
            .current_dir(&self.root)
            .env_clear()
            .env("HOME", self.root.join("home-owner"))
            .env("M1_CONFIG", "/dev/null")
            .env("ONEIRON_DOOR", self.root.join("keys/door"))
            .arg("status")
            .output()
            .unwrap();
        assert!(out.status.success(), "status failed");
        serde_json::from_slice(&out.stdout).expect("status json")
    }

    fn install(&self, pack: &str) {
        let out = Command::new(&self.program)
            .current_dir(&self.root)
            .env_clear()
            .env("HOME", self.root.join("home-owner"))
            .env("M1_CONFIG", "/dev/null")
            .env("ONEIRON_DOOR", self.root.join("keys/door"))
            .args(["install", pack])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "install {pack} failed: {} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn wait_for_verbs(&self, expected: &[&str]) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            let reply = self.call_raw(OWNER, None, "pack.list_verbs", None, "null");
            if reply["answer"] == "done" {
                let names: Vec<&str> = reply["output"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v["name"].as_str())
                    .collect();
                if expected.iter().all(|want| names.contains(want)) {
                    return;
                }
            }
            thread::sleep(Duration::from_millis(150));
        }
        panic!("verbs {expected:?} did not become available");
    }

    fn fresh_place(&self) -> Value {
        let out = Command::new(&self.program)
            .current_dir(&self.root)
            .env_clear()
            .env("HOME", self.root.join("home-owner"))
            .env("M1_CONFIG", "/dev/null")
            .env("ONEIRON_DOOR", self.root.join("keys/door"))
            .arg("id")
            .output()
            .unwrap();
        assert!(out.status.success(), "oneiron id failed");
        serde_json::from_slice(&out.stdout).expect("place json")
    }

    fn call_raw(
        &self,
        who: &str,
        at: Option<&Value>,
        verb: &str,
        call_name: Option<&str>,
        json_arg: &str,
    ) -> Value {
        run_oneiron_call(
            &self.program,
            &self.root,
            who,
            at,
            verb,
            call_name,
            CallBody::Json(json_arg),
        )
    }

    fn call(&self, who: &str, at: &Value, verb: &str, args: Value) -> Value {
        self.call_raw(who, Some(at), verb, None, &args.to_string())
    }

    fn call_named(&self, who: &str, at: &Value, verb: &str, call_name: &str, args: Value) -> Value {
        self.call_raw(who, Some(at), verb, Some(call_name), &args.to_string())
    }

    fn call_vault(&self, who: &str, verb: &str, args: Value) -> Value {
        self.call_raw(who, None, verb, None, &args.to_string())
    }

    fn done(&self, who: &str, at: &Value, verb: &str, args: Value) -> Value {
        let reply = self.call(who, at, verb, args);
        assert_eq!(reply["answer"], "done", "{who} {verb}: {reply}");
        reply["output"].clone()
    }

    fn refused_word(&self, who: &str, at: &Value, verb: &str, args: Value) -> String {
        let reply = self.call(who, at, verb, args);
        assert!(
            reply["data"]["word"].is_string(),
            "expected refusal from {who} {verb}, got: {reply}"
        );
        reply["data"]["word"].as_str().unwrap().to_owned()
    }

    fn owner_confirm_call(&self, at: Option<&Value>, verb: &str, body: CallBody<'_>) -> Value {
        let call_name = self.next_call(&verb.replace('.', "-"));
        let first = run_oneiron_call(
            &self.program,
            &self.root,
            OWNER,
            at,
            verb,
            Some(&call_name),
            body,
        );
        if first["answer"] == "done" {
            return first;
        }
        assert_eq!(first["answer"], "held", "{verb} unexpected reply: {first}");
        let ask_id = held_ask_id(&first);
        let asks = self.call_vault(OWNER, "checkin.open_asks", Value::Null);
        assert_eq!(asks["answer"], "done", "checkin.open_asks: {asks}");
        let entry = asks["output"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["ask"].as_str() == Some(ask_id.as_str()))
            .unwrap_or_else(|| panic!("held ask {ask_id} not in checkin.open_asks: {asks}"));
        let confirm = self.call_vault(
            OWNER,
            "checkin.answer",
            json!({
                "ask": ask_id,
                "effect": entry["effect"],
                "reply": "ApproveOnce",
                "proof": "ConfirmByHand",
            }),
        );
        assert_eq!(confirm["answer"], "done", "checkin.answer: {confirm}");
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut last = Value::Null;
        while Instant::now() < deadline {
            let resumed = run_oneiron_call(
                &self.program,
                &self.root,
                OWNER,
                at,
                verb,
                Some(&call_name),
                body,
            );
            if resumed["answer"] == "done" {
                return resumed;
            }
            last = resumed;
            thread::sleep(Duration::from_millis(100));
        }
        panic!("held call {verb} ({call_name}) did not finish after Owner confirmation: {last}");
    }

    fn key_new(&self, key_name: &str, person_id: &str) -> String {
        let out = Command::new(&self.program)
            .current_dir(&self.root)
            .env_clear()
            .env("HOME", self.root.join("home-owner"))
            .env("M1_CONFIG", "/dev/null")
            .env("ONEIRON_DOOR", self.root.join("keys/door"))
            .args([
                "key",
                "new",
                self.root.join(key_name).to_str().unwrap(),
                "--person",
                person_id,
            ])
            .output()
            .expect("oneiron key new");
        assert!(
            out.status.success(),
            "key new failed: {} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let parsed: Value = serde_json::from_slice(&out.stdout).expect("key new json");
        parsed["args_raw"].as_str().unwrap().to_owned()
    }

    fn enrol_key_confirmed(&self, key_name: &str, person_id: &str) {
        let args_raw = self.key_new(key_name, person_id);
        let res = self.owner_confirm_call(None, "people.enrol_key", CallBody::RawHex(&args_raw));
        assert_eq!(res["answer"], "done", "people.enrol_key: {res}");
    }

    fn make_person(&self, kind: &str, key_name: &str, label: &str) -> String {
        let inv = self.call_vault(
            OWNER,
            "people.invite",
            json!({
                "kind": kind,
                "label": label,
                "lasts": 3_600_000u64,
                "by_link": false,
                "asks_account": false,
            }),
        );
        assert_eq!(inv["answer"], "done", "people.invite: {inv}");
        let person = inv["output"]["person"].as_str().unwrap().to_owned();
        let invitation = inv["output"]["invitation"].clone();
        let acc = self.call_vault(OWNER, "people.accept", json!({"invitation": invitation}));
        assert_eq!(acc["answer"], "done", "people.accept: {acc}");
        if kind == "Agent" {
            let named = self.call_vault(
                OWNER,
                "machine.name_agent",
                json!({
                    "agent": person,
                    "machine": self.machine,
                    "moved_from": null,
                }),
            );
            assert_eq!(named["answer"], "done", "machine.name_agent: {named}");
        }
        self.enrol_key_confirmed(key_name, &person);
        person
    }

    fn make_agent(&self, key_name: &str, label: &str) -> String {
        self.make_person("Agent", key_name, label)
    }

    fn make_human_owner(&self, key_name: &str, label: &str) -> String {
        let person = self.make_person("Human", key_name, label);
        let body = json!({"kind": "Person", "id": person}).to_string();
        let res = self.owner_confirm_call(None, "grant.make_owner", CallBody::Json(&body));
        assert_eq!(res["answer"], "done", "grant.make_owner: {res}");
        person
    }

    fn make_room(&self, place: &Value) -> String {
        let out = self.done(OWNER, place, "scope.make_room", Value::Null);
        out.as_str().unwrap().to_owned()
    }

    fn add_to_room(&self, place: &Value, room: &str, who: &str) {
        let _ = self.done(
            OWNER,
            place,
            "scope.add_to_room",
            json!({"room": room, "who": who, "history": "Full", "role": null}),
        );
    }

    fn give_role(&self, person: &str, role: &str, place: &Value) {
        let body = json!({
            "holder": {"kind": "Person", "id": person},
            "role": role,
            "reach": {"At": place},
        })
        .to_string();
        let res = self.owner_confirm_call(None, "grant.give_role", CallBody::Json(&body));
        assert_eq!(res["answer"], "done", "grant.give_role: {res}");
    }

    fn give_ordinary(&self, person: &str, place: &Value, powers: &[&str]) -> String {
        let body = json!({
            "holder": {"kind": "Person", "id": person},
            "role": null,
            "powers": powers,
            "reach": {"At": place},
            "kind": "Ordinary",
            "line_maxima": {},
            "widens": null,
        })
        .to_string();
        let res = self.owner_confirm_call(None, "grant.give", CallBody::Json(&body));
        assert_eq!(res["answer"], "done", "grant.give: {res}");
        grant_id_from_receipt(&res)
    }

    fn never_ask(&self, person: &str) {
        let res = self.call_vault(
            OWNER,
            "checkin.write_mode_row",
            json!({
                "Put": {
                    "id": person,
                    "about": {"Class": "checkin.class.reversible_work"},
                    "at": "Vault",
                    "whom": {"Person": person},
                    "mode": "NeverAsk",
                    "author": {"PolicyHolder": self.owner},
                }
            }),
        );
        assert_eq!(res["answer"], "done", "checkin.write_mode_row: {res}");
    }

    fn bind_relay(&self, route: &str, powers: &[&str], ends: u64) -> (String, String) {
        let args = json!({
            "holder": {"kind": "Person", "id": self.relay},
            "role": null,
            "powers": powers,
            "reach": {"At": self.place},
            "kind": {"Delegate": {"ends": ends}},
            "line_maxima": {},
            "widens": null,
        });
        let gave = self.call(OWNER, &self.place, "grant.give", args);
        assert_eq!(gave["answer"], "done", "grant.give delegate: {gave}");
        let grant = grant_id_from_receipt(&gave);
        let bound = self.done(
            OWNER,
            &self.place,
            "talk.relay.bind",
            json!({
                "grant": grant,
                "room": self.room,
                "lead": self.lead,
                "route": route,
            }),
        );
        (grant, bound["binding"].as_str().unwrap().to_owned())
    }

    fn take_back(&self, grant: &str) {
        let body = json!({"grant": grant}).to_string();
        let res = self.owner_confirm_call(None, "grant.take_back", CallBody::Json(&body));
        assert_eq!(res["answer"], "done", "grant.take_back: {res}");
    }

    fn create_choice(
        &self,
        who: &str,
        at: &Value,
        room: &str,
        owner: &str,
        what: &str,
        options: Value,
        rec: Value,
    ) -> Value {
        self.done(
            who,
            at,
            CHOICE,
            json!({
                "room": room,
                "owner": owner,
                "what": what,
                "options": options,
                "rec": rec,
            }),
        )
    }

    fn relay_read_page(
        &self,
        binding: &str,
        after: Option<&str>,
        page: Option<&str>,
        rows: u32,
    ) -> (Value, RelayRead) {
        let reply = self.call(
            RELAY,
            &self.place,
            READ,
            json!({
                "binding": binding,
                "room": self.room,
                "after": after,
                "page": page,
                "rows": rows,
            }),
        );
        assert_eq!(reply["answer"], "done", "talk.relay.read: {reply}");
        let raw = hex::decode_vec_any_case(reply["output_raw"].as_str().unwrap()).unwrap();
        let decoded: RelayRead = postcard::from_bytes(&raw).expect("decode RelayRead raw");
        assert_eq!(postcard::to_allocvec(&decoded).unwrap(), raw);
        assert_eq!(
            serde_json::from_value::<RelayRead>(reply["output"].clone())
                .expect("decode RelayRead json"),
            decoded
        );
        (reply["output"].clone(), decoded)
    }

    fn read_turn_verified(&self, who: &str, turn: &str) -> Value {
        let reply = self.call(
            who,
            &self.place,
            "talk.read.turn",
            json!({"room": self.room, "turn": turn}),
        );
        assert_eq!(reply["answer"], "done", "talk.read.turn: {reply}");
        let raw = hex::decode_vec_any_case(reply["output_raw"].as_str().unwrap()).unwrap();
        let (prefix, tail) = postcard::take_from_bytes::<TurnRead>(&raw).unwrap();
        let read: RelayTurnRead = postcard::from_bytes(&raw).unwrap();
        assert_eq!(read.turn, prefix.turn);
        if read.relay.is_some() {
            let (proof, rest) = postcard::take_from_bytes::<Option<RelayEvidence>>(tail).unwrap();
            assert!(rest.is_empty());
            assert_eq!(proof, read.relay);
        } else {
            assert!(tail.is_empty());
        }
        assert_eq!(postcard::to_allocvec(&read).unwrap(), raw);
        assert_eq!(
            serde_json::from_value::<RelayTurnRead>(reply["output"].clone()).unwrap(),
            read
        );
        reply["output"].clone()
    }

    fn open_ask_turns(&self, who: &str) -> Vec<String> {
        let out = self.done(who, &self.place, "talk.read.asks", Value::Null);
        out["asks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["turn"].as_str().unwrap().to_owned())
            .collect()
    }

    fn place_ask_ids(&self, who: &str) -> Vec<String> {
        let out = self.done(
            who,
            &self.place,
            "talk.read.place_asks",
            json!({"room": self.room}),
        );
        out["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["id"].as_str().unwrap().to_owned())
            .collect()
    }

    fn wake(&self, take: bool) -> Value {
        let verb = if take {
            "talk.wake.take"
        } else {
            "talk.wake.read"
        };
        self.done(
            CARRIER,
            &self.place,
            verb,
            json!({"room": self.room, "lead": self.lead, "page": 64}),
        )
    }

    fn room_turns(&self) -> Vec<Value> {
        let out = self.done(
            OWNER,
            &self.place,
            "talk.read.room",
            json!({"room": self.room, "after": null, "rows": 64}),
        );
        out["turns"].as_array().unwrap().clone()
    }
}

#[derive(Clone, Copy)]
enum CallBody<'a> {
    Json(&'a str),
    RawHex(&'a str),
}

fn run_oneiron_call(
    program: &Path,
    root: &Path,
    who: &str,
    at: Option<&Value>,
    verb: &str,
    call_name: Option<&str>,
    body: CallBody<'_>,
) -> Value {
    let mut cmd = Command::new(program);
    let door = if who == OWNER {
        "keys/door"
    } else {
        cmd.arg("--as").arg(root.join(who));
        "seats"
    };
    cmd.current_dir(root)
        .env_clear()
        .env("HOME", root.join(format!("home-{who}")))
        .env("M1_CONFIG", "/dev/null")
        .env("ONEIRON_DOOR", root.join(door))
        .arg("call")
        .arg(verb);
    if let Some(place) = at {
        cmd.arg("--place").arg(place.to_string());
    }
    if let Some(name) = call_name {
        cmd.arg("--call").arg(name);
    }
    match body {
        CallBody::Json(s) => {
            cmd.arg(s);
        }
        CallBody::RawHex(hex_str) => {
            cmd.arg("--args-raw").arg(hex_str);
        }
    }
    let out = cmd.output().expect("run oneiron call");
    let reply: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "oneiron call {verb} invalid json ({e}): stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    assert_eq!(
        out.status.success(),
        reply["data"]["word"].is_null(),
        "exit status mismatch for {who} {verb}: {reply}"
    );
    reply
}

fn held_ask_id(reply: &Value) -> String {
    let row = reply["receipt"]["changed"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["table"] == "checkin.ask")
        .unwrap_or_else(|| panic!("no checkin.ask row in held receipt: {reply}"));
    let key: Vec<u8> = serde_json::from_value(row["key"].clone()).unwrap();
    hex::encode(&key)
}

fn grant_id_from_receipt(reply: &Value) -> String {
    let row = reply["receipt"]["changed"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["table"] == "grant.grant")
        .unwrap_or_else(|| panic!("no grant.grant row in receipt: {reply}"));
    let key: Vec<u8> = serde_json::from_value(row["key"].clone()).unwrap();
    hex::encode(&key)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn standard_options() -> Value {
    json!([
        {"id": "blue", "then": "Hold current rollout"},
        {"id": "r-2", "then": "Ship release r-2 tonight"}
    ])
}

fn standard_rec() -> Value {
    json!({"option": "blue", "why": "Lower overnight risk"})
}

fn press_args(
    binding: &str,
    room: &str,
    route: &str,
    id: &str,
    at: u64,
    ask: &str,
    opt: &str,
) -> Value {
    json!({
        "binding": binding,
        "room": room,
        "source": {"route": route, "id": id, "at": at},
        "ask": ask,
        "option": opt,
    })
}

#[test]
fn choice_rejects_bad_options_and_bad_recommendation() {
    let v = Vault::new();
    let ends = now_ms() + 600_000;
    let (_grant, binding) = v.bind_relay("route-spec", &[READ, PRESS], ends);

    let bad_specs: Vec<(&str, Value)> = vec![
        (
            "blank what",
            json!({"room": v.room, "owner": v.owner, "what": "   \t ", "options": standard_options(), "rec": null}),
        ),
        (
            "overlong what",
            json!({"room": v.room, "owner": v.owner, "what": "w".repeat(4097), "options": standard_options(), "rec": null}),
        ),
        (
            "empty options",
            json!({"room": v.room, "owner": v.owner, "what": "Choose?", "options": [], "rec": null}),
        ),
        (
            "17 options",
            json!({
                "room": v.room,
                "owner": v.owner,
                "what": "Too many?",
                "options": (0..17).map(|i| json!({"id": format!("opt-{i}"), "then": "go"})).collect::<Vec<_>>(),
                "rec": null,
            }),
        ),
        (
            "duplicate option ids",
            json!({
                "room": v.room,
                "owner": v.owner,
                "what": "Dup?",
                "options": [
                    {"id": "blue", "then": "first"},
                    {"id": "blue", "then": "second"}
                ],
                "rec": null,
            }),
        ),
        (
            "invalid option id space",
            json!({
                "room": v.room,
                "owner": v.owner,
                "what": "Bad id?",
                "options": [{"id": "bad id", "then": "no"}],
                "rec": null,
            }),
        ),
        (
            "invalid option id too long",
            json!({
                "room": v.room,
                "owner": v.owner,
                "what": "Long id?",
                "options": [{"id": "a".repeat(65), "then": "no"}],
                "rec": null,
            }),
        ),
        (
            "overlong then",
            json!({
                "room": v.room,
                "owner": v.owner,
                "what": "Long then?",
                "options": [{"id": "ok", "then": "t".repeat(4097)}],
                "rec": null,
            }),
        ),
        (
            "rec unknown option",
            json!({
                "room": v.room,
                "owner": v.owner,
                "what": "Bad rec?",
                "options": standard_options(),
                "rec": {"option": "green", "why": "not declared"},
            }),
        ),
        (
            "rec numeric index is not an id",
            json!({
                "room": v.room,
                "owner": v.owner,
                "what": "Index rec?",
                "options": standard_options(),
                "rec": {"option": "0", "why": "indices are not ids"},
            }),
        ),
        (
            "rec wrong case",
            json!({
                "room": v.room,
                "owner": v.owner,
                "what": "Case rec?",
                "options": standard_options(),
                "rec": {"option": "BLUE", "why": "ids are case sensitive"},
            }),
        ),
        (
            "rec blank why",
            json!({
                "room": v.room,
                "owner": v.owner,
                "what": "Blank why?",
                "options": standard_options(),
                "rec": {"option": "blue", "why": "   "},
            }),
        ),
        (
            "rec multiline why with LF",
            json!({
                "room": v.room,
                "owner": v.owner,
                "what": "Two lines?",
                "options": standard_options(),
                "rec": {"option": "blue", "why": "first line\nsecond line"},
            }),
        ),
        (
            "rec overlong why",
            json!({
                "room": v.room,
                "owner": v.owner,
                "what": "Long why?",
                "options": standard_options(),
                "rec": {"option": "blue", "why": "y".repeat(4097)},
            }),
        ),
    ];

    for (label, args) in bad_specs {
        let word = v.refused_word(LEAD, &v.place, CHOICE, args);
        assert_eq!(
            word, "relay.bad_option",
            "case '{label}' must refuse relay.bad_option"
        );
    }

    // Valid card with no rec (rec: null in JSON), empty `then`, and case-distinct ids.
    let card1 = v.create_choice(
        LEAD,
        &v.place,
        &v.room,
        &v.owner,
        "  Preserve spaces?  ",
        json!([
            {"id": "a.1_B-2", "then": ""},
            {"id": "A.1_b-2", "then": "other"}
        ]),
        Value::Null,
    );
    let card1_turn = card1["turn"].as_str().unwrap().to_owned();

    // Equal text creates a second fresh turn id (no automatic replacement).
    let card2 = v.create_choice(
        LEAD,
        &v.place,
        &v.room,
        &v.owner,
        "  Preserve spaces?  ",
        json!([
            {"id": "a.1_B-2", "then": ""},
            {"id": "A.1_b-2", "then": "other"}
        ]),
        Value::Null,
    );
    let card2_turn = card2["turn"].as_str().unwrap().to_owned();
    assert_ne!(card1_turn, card2_turn);

    // Plain ask whose body looks like JSON buttons MUST remain Ask, never Choice.
    let fake_buttons = v.done(
        LEAD,
        &v.place,
        "talk.turn.post",
        json!({
            "placing": {
                "room": v.room, "thread": null, "head": card2_turn, "answers": null,
                "addressed": [{"Person": v.owner}], "once_for": null,
                "continues": null, "regenerates": null, "started_session": null
            },
            "parts": [{"text": "{\"what\":\"fake\",\"options\":[{\"id\":\"a\",\"then\":\"b\"}]}", "quote": null}],
            "end": "Complete",
            "level": null
        }),
    );
    let fake_turn = fake_buttons["turn"].as_str().unwrap().to_owned();

    let (page_json, page) = v.relay_read_page(&binding, None, None, 32);
    assert!(
        page_json.get("line").is_none(),
        "absent line must be omitted in JSON"
    );
    assert_eq!(page.items.len(), 3);
    assert!(
        matches!(&page.items[0], RelayItem::Choice { turn, what, rec: None, .. } if turn.to_hex() == card1_turn && what == "  Preserve spaces?  ")
    );
    assert!(
        matches!(&page.items[1], RelayItem::Choice { turn, .. } if turn.to_hex() == card2_turn)
    );
    assert!(matches!(&page.items[2], RelayItem::Ask { turn, .. } if turn.to_hex() == fake_turn));
    // Verify JSON shape of Choice without rec: kind=Choice, rec=null, no text.
    let item0 = &page_json["items"][0];
    assert_eq!(item0["kind"], "Choice");
    assert!(item0.get("text").is_none());
    assert!(item0.as_object().unwrap().contains_key("rec") && item0["rec"].is_null());

    // Pressing the plain fake-button ask is denied without disclosure.
    assert_eq!(
        v.refused_word(
            RELAY,
            &v.place,
            PRESS,
            press_args(
                &binding,
                &v.room,
                "route-spec",
                "fake-press",
                10,
                &fake_turn,
                "a"
            )
        ),
        "relay.denied"
    );
}

#[test]
fn relay_press_posts_one_carried_answer_to_lead() {
    let v = Vault::new();
    let ends = now_ms() + 600_000;

    // 1. Create a choice card with recommendation `blue`.
    let card = v.create_choice(
        LEAD,
        &v.place,
        &v.room,
        &v.owner,
        "Deploy build r-2 tonight?",
        standard_options(),
        standard_rec(),
    );
    let ask_turn = card["turn"].as_str().unwrap().to_owned();
    let ask_last_msg = card["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();

    // Also create a plain legacy ask (to verify legacy repeated carry_answer is preserved)
    // and a card in foreign room Q.
    let legacy_ask = v.done(
        LEAD,
        &v.place,
        "talk.turn.post",
        json!({
            "placing": {
                "room": v.room, "thread": null, "head": ask_turn, "answers": null,
                "addressed": [{"Person": v.owner}], "once_for": null,
                "continues": null, "regenerates": null, "started_session": null
            },
            "parts": [{"text": "Plain legacy question?", "quote": null}],
            "end": "Complete",
            "level": null
        }),
    );
    let legacy_turn = legacy_ask["turn"].as_str().unwrap().to_owned();

    let foreign_card = v.create_choice(
        LEAD,
        &v.foreign_place,
        &v.foreign_room,
        &v.owner,
        "Foreign room question?",
        standard_options(),
        Value::Null,
    );
    let foreign_turn = foreign_card["turn"].as_str().unwrap().to_owned();

    // 2. Read-only relay binding sees the full Choice card but CANNOT press.
    let (ro_grant, ro_binding) = v.bind_relay("route-ro", &[READ], ends);
    let (ro_json, ro_page) = v.relay_read_page(&ro_binding, None, None, 32);
    assert!(ro_json.get("line").is_none());
    assert!(ro_page.items.iter().any(|item| matches!(
        item,
        RelayItem::Choice { turn, what, options, rec: Some(rec) }
            if turn.to_hex() == ask_turn
                && what == "Deploy build r-2 tonight?"
                && options.len() == 2
                && rec.option == "blue"
    )));
    let ro_press_err = v.refused_word(
        RELAY,
        &v.place,
        PRESS,
        press_args(
            &ro_binding,
            &v.room,
            "route-ro",
            "ro-1",
            100,
            &ask_turn,
            "r-2",
        ),
    );
    assert!(
        ro_press_err == "grant.missing_power" || ro_press_err == "relay.denied",
        "read-only binding press must fail: {ro_press_err}"
    );
    v.take_back(&ro_grant);

    // 3. Bind relay with READ + PRESS.
    let (grant, binding) = v.bind_relay("route-main", &[READ, PRESS], ends);

    // Refuse unknown option, index, wrong case on live choice -> relay.bad_option.
    for bad_opt in ["nope", "0", "R-2"] {
        assert_eq!(
            v.refused_word(
                RELAY,
                &v.place,
                PRESS,
                press_args(
                    &binding,
                    &v.room,
                    "route-main",
                    "bad-opt",
                    101,
                    &ask_turn,
                    bad_opt
                )
            ),
            "relay.bad_option",
            "bad option {bad_opt}"
        );
    }

    // Refuse malformed source -> relay.bad_source.
    for bad_src in [
        json!({"binding": binding, "room": v.room, "ask": ask_turn, "option": "r-2"}),
        json!({"binding": binding, "room": v.room, "source": {"route": 42, "id": "x", "at": 1}, "ask": ask_turn, "option": "r-2"}),
        json!({"binding": binding, "room": v.room, "source": {"route": "route-main", "id": "  ", "at": 1}, "ask": ask_turn, "option": "r-2"}),
        json!({"binding": binding, "room": v.room, "source": {"route": "route-main", "id": "x", "at": "not-u64"}, "ask": ask_turn, "option": "r-2"}),
    ] {
        assert_eq!(
            v.refused_word(RELAY, &v.place, PRESS, bad_src),
            "relay.bad_source"
        );
    }

    // Refuse wrong route, foreign room, foreign card id -> relay.denied.
    assert_eq!(
        v.refused_word(
            RELAY,
            &v.place,
            PRESS,
            press_args(
                &binding,
                &v.room,
                "other-route",
                "w-1",
                102,
                &ask_turn,
                "r-2"
            )
        ),
        "relay.denied"
    );
    let foreign_place_err = v.refused_word(
        RELAY,
        &v.foreign_place,
        PRESS,
        press_args(
            &binding,
            &v.foreign_room,
            "route-main",
            "w-2",
            102,
            &foreign_turn,
            "r-2",
        ),
    );
    assert!(
        foreign_place_err == "grant.missing_power" || foreign_place_err == "relay.denied",
        "foreign place must be refused: {foreign_place_err}"
    );
    assert_eq!(
        v.refused_word(
            RELAY,
            &v.place,
            PRESS,
            press_args(
                &binding,
                &v.foreign_room,
                "route-main",
                "w-2b",
                102,
                &foreign_turn,
                "r-2",
            ),
        ),
        "relay.denied"
    );
    assert_eq!(
        v.refused_word(
            RELAY,
            &v.place,
            PRESS,
            press_args(
                &binding,
                &v.room,
                "route-main",
                "w-3",
                102,
                &foreign_turn,
                "r-2"
            )
        ),
        "relay.denied"
    );

    // Refuse free-form carry: relay lacks power, and real carrier cannot carry-answer a Choice card.
    assert_eq!(
        v.refused_word(
            RELAY,
            &v.place,
            "talk.turn.carry_answer",
            json!({"room": v.room, "ask": ask_turn, "text": "free-form"})
        ),
        "grant.missing_power"
    );
    assert_eq!(
        v.refused_word(
            CARRIER,
            &v.place,
            "talk.turn.carry_answer",
            json!({"room": v.room, "ask": ask_turn, "text": "carrier free-form"})
        ),
        "relay.denied"
    );
    // Legacy plain ask STILL supports repeated carry_answer!
    let _c1 = v.done(
        CARRIER,
        &v.place,
        "talk.turn.carry_answer",
        json!({"room": v.room, "ask": legacy_turn, "text": "first legacy carry"}),
    );
    let _c2 = v.done(
        CARRIER,
        &v.place,
        "talk.turn.carry_answer",
        json!({"room": v.room, "ask": legacy_turn, "text": "second legacy carry"}),
    );

    // Non-Owner member cannot settle a Choice card via talk.turn.post.
    assert_eq!(
        v.refused_word(
            MEMBER,
            &v.place,
            "talk.turn.post",
            json!({
                "placing": {
                    "room": v.room, "thread": ask_turn, "head": ask_turn,
                    "answers": ask_last_msg, "addressed": [{"Person": v.lead}],
                    "once_for": null, "continues": null, "regenerates": null,
                    "started_session": null
                },
                "parts": [{"text": "member tries to answer", "quote": null}],
                "end": "Complete",
                "level": null
            })
        ),
        "relay.denied"
    );

    // Clear any prior wake takes before pressing so we inspect the press's single wake cleanly.
    let _ = v.wake(true);

    // 4. Press `r-2` over recommendation `blue`!
    let source_at = 1_700_000_123u64;
    let press_reply = v.call(
        RELAY,
        &v.place,
        PRESS,
        press_args(
            &binding,
            &v.room,
            "route-main",
            "press-1",
            source_at,
            &ask_turn,
            "r-2",
        ),
    );
    assert_eq!(press_reply["answer"], "done", "press failed: {press_reply}");
    let raw_out = hex::decode_vec_any_case(press_reply["output_raw"].as_str().unwrap()).unwrap();
    let relay_turn: RelayTurn = postcard::from_bytes(&raw_out).unwrap();
    let reply_turn = press_reply["output"]["turn"].as_str().unwrap().to_owned();
    assert_eq!(relay_turn.turn.to_hex(), reply_turn);

    // Verify receipt actor, for_whom, and under == [grant].
    assert_eq!(press_reply["receipt"]["actor"]["id"], v.relay);
    assert_eq!(press_reply["receipt"]["for_whom"]["id"], v.relay);
    assert_eq!(press_reply["receipt"]["under"], json!([grant]));
    let first_call_id = press_reply["receipt"]["call"].as_str().unwrap().to_owned();

    // Inspect linked reply via talk.read.turn (JSON + postcard + nested output.turn.relay).
    let seen = v.read_turn_verified(OWNER, &reply_turn);
    assert!(
        seen.get("relay").is_none(),
        "relay must nest inside output.turn.relay, not beside turn: {seen}"
    );
    let t = &seen["turn"];
    assert_eq!(t["row"]["author"], v.relay);
    assert_ne!(t["row"]["author"], v.owner);
    assert_eq!(t["row"]["mark"], "Carried");
    assert_eq!(t["row"]["answers"], ask_last_msg);
    assert_eq!(t["row"]["addressed_to"], json!([v.lead]));
    assert_eq!(t["end"], "Complete");
    assert_ne!(t["row"]["at"].as_u64().unwrap(), source_at);
    let expected_line = format!(
        "answer to ask {ask_turn} (ask, carried, not signed by the Owner): r-2: Ship release r-2 tonight"
    );
    assert_eq!(t["messages"][0]["text"].as_str().unwrap(), expected_line);

    let ev = &t["relay"];
    assert_eq!(ev["kind"], "Press");
    assert_eq!(ev["actor"], v.relay);
    assert_eq!(ev["owner"], v.owner);
    assert_eq!(ev["binding"], binding);
    assert_eq!(ev["grant"], grant);
    assert_eq!(ev["call"], first_call_id);
    assert_eq!(
        ev["source"],
        json!({"route": "route-main", "id": "press-1", "at": source_at})
    );
    assert_eq!(ev["ask"], ask_turn);
    assert_eq!(ev["option"], "r-2");
    let decoded_ev: RelayEvidence = serde_json::from_value(ev.clone()).unwrap();
    assert_eq!(decoded_ev.kind, RelayKind::Press);

    // Both open-ask lists and talk.relay.read show the choice closed, and no new ask was created.
    assert!(!v.open_ask_turns(OWNER).contains(&ask_turn));
    assert!(!v.open_ask_turns(LEAD).contains(&reply_turn));
    assert!(!v.place_ask_ids(CARRIER).contains(&ask_turn));
    let (_, after_page) = v.relay_read_page(&binding, None, None, 32);
    assert!(
        !after_page.items.iter().any(
            |item| matches!(item, RelayItem::Choice { turn, .. } if turn.to_hex() == ask_turn)
        )
    );

    // Wake due once, then cleared.
    let take1 = v.wake(true);
    assert_eq!(take1["taken"], true, "press must wake lead: {take1}");
    let takes_after = take1["takes"].as_u64().unwrap();
    let take2 = v.wake(true);
    assert_eq!(take2["taken"], false, "second take must be empty: {take2}");
    assert_eq!(take2["takes"].as_u64().unwrap(), takes_after);

    // 5. Direct Owner answer works on a fresh Choice card (without once_for), and locks out
    //    both subsequent presses and second direct Owner replies with `relay.closed`.
    let direct_card = v.create_choice(
        LEAD,
        &v.place,
        &v.room,
        &v.owner,
        "Direct app choice?",
        standard_options(),
        standard_rec(),
    );
    let direct_ask = direct_card["turn"].as_str().unwrap().to_owned();
    let direct_msg = direct_card["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();

    let direct_reply = v.done(
        OWNER,
        &v.place,
        "talk.turn.post",
        json!({
            "placing": {
                "room": v.room, "thread": direct_ask, "head": direct_ask,
                "answers": direct_msg, "addressed": [{"Person": v.lead}],
                "once_for": null, "continues": null, "regenerates": null,
                "started_session": null
            },
            "parts": [{"text": "Direct Owner answer: blue", "quote": null}],
            "end": "Complete",
            "level": null
        }),
    );
    let direct_reply_turn = direct_reply["turn"].as_str().unwrap().to_owned();
    assert!(!v.open_ask_turns(OWNER).contains(&direct_ask));
    assert!(!v.place_ask_ids(CARRIER).contains(&direct_ask));
    let direct_seen = v.read_turn_verified(OWNER, &direct_reply_turn);
    assert!(direct_seen["turn"].get("relay").is_none());

    assert_eq!(
        v.refused_word(
            RELAY,
            &v.place,
            PRESS,
            press_args(
                &binding,
                &v.room,
                "route-main",
                "after-direct",
                200,
                &direct_ask,
                "r-2"
            )
        ),
        "relay.closed"
    );
    assert_eq!(
        v.refused_word(
            OWNER,
            &v.place,
            "talk.turn.post",
            json!({
                "placing": {
                    "room": v.room, "thread": direct_ask, "head": direct_reply_turn,
                    "answers": direct_msg, "addressed": [{"Person": v.lead}],
                    "once_for": null, "continues": null, "regenerates": null,
                    "started_session": null
                },
                "parts": [{"text": "Second Owner answer", "quote": null}],
                "end": "Complete",
                "level": null
            })
        ),
        "relay.closed"
    );

    // 6. Stored-band ceiling: a Restricted (level 3) choice card is excluded from talk.relay.read
    //    and refused as relay.denied (no title/id disclosure) on talk.relay.press.
    let _restricted_seed = v.done(
        LEAD,
        &v.place,
        "talk.turn.post",
        json!({
            "placing": {
                "room": v.room, "thread": null, "head": reply_turn, "answers": null,
                "addressed": [], "once_for": null,
                "continues": null, "regenerates": null, "started_session": null
            },
            "parts": [{"text": "Restricted room head", "quote": null}],
            "end": "Complete",
            "level": 3
        }),
    );
    let restricted_card = v.create_choice(
        LEAD,
        &v.place,
        &v.room,
        &v.owner,
        "TOP-SECRET-CARD-TITLE",
        standard_options(),
        Value::Null,
    );
    let restricted_turn = restricted_card["turn"].as_str().unwrap().to_owned();
    let (_, after_restricted) = v.relay_read_page(&binding, None, None, 32);
    assert!(!after_restricted.items.iter().any(|item| matches!(
        item,
        RelayItem::Choice { turn, .. } if turn.to_hex() == restricted_turn
    )));
    let denied_reply = v.call(
        RELAY,
        &v.place,
        PRESS,
        press_args(
            &binding,
            &v.room,
            "route-main",
            "restricted-1",
            300,
            &restricted_turn,
            "blue",
        ),
    );
    assert_eq!(denied_reply["data"]["word"], "relay.denied");
    let why = denied_reply["data"]["why"].as_str().unwrap_or("");
    assert!(!why.contains("TOP-SECRET-CARD-TITLE") && !why.contains(&restricted_turn));
}

#[test]
fn relay_press_replay_returns_first_answer_only() {
    let mut v = Vault::new();
    let ends = now_ms() + 600_000;
    let (grant, binding) = v.bind_relay("route-replay", &[READ, PRESS, SAY, STOP], ends);

    let card = v.create_choice(
        LEAD,
        &v.place,
        &v.room,
        &v.owner,
        "Confirm wire transfer?",
        standard_options(),
        standard_rec(),
    );
    let ask_turn = card["turn"].as_str().unwrap().to_owned();
    let _ = v.wake(true);

    let source_at = 1_700_001_000u64;
    let first_args = press_args(
        &binding,
        &v.room,
        "route-replay",
        "evt-stable-1",
        source_at,
        &ask_turn,
        "r-2",
    );
    let first = v.call_named(RELAY, &v.place, PRESS, "press-first", first_args.clone());
    assert_eq!(first["answer"], "done", "first press: {first}");
    let first_turn = first["output"]["turn"].as_str().unwrap().to_owned();
    let first_call = first["receipt"]["call"].as_str().unwrap().to_owned();
    let turns_after_first = v.room_turns().len();
    let take1 = v.wake(true);
    assert_eq!(take1["taken"], true);

    // Restart node: exact replay under a fresh call id MUST return the first turn only.
    v.restart();

    let replayed = v.call_named(
        RELAY,
        &v.place,
        PRESS,
        "press-replay-fresh-call",
        first_args,
    );
    assert_eq!(
        replayed["answer"], "done",
        "replay after restart + key change: {replayed}"
    );
    assert_eq!(replayed["output"]["turn"], first_turn);
    assert_eq!(
        v.room_turns().len(),
        turns_after_first,
        "replay must write no second turn"
    );
    assert_eq!(
        v.wake(true)["taken"],
        false,
        "replay must not trigger a second wake"
    );
    let seen = v.read_turn_verified(OWNER, &first_turn);
    assert_eq!(seen["turn"]["relay"]["call"], first_call);

    // Changed authorised reuse on same (route, id) -> relay.source_conflict.
    assert_eq!(
        v.refused_word(
            RELAY,
            &v.place,
            PRESS,
            press_args(
                &binding,
                &v.room,
                "route-replay",
                "evt-stable-1",
                source_at,
                &ask_turn,
                "blue"
            )
        ),
        "relay.source_conflict"
    );
    assert_eq!(
        v.refused_word(
            RELAY,
            &v.place,
            PRESS,
            press_args(
                &binding,
                &v.room,
                "route-replay",
                "evt-stable-1",
                source_at + 1,
                &ask_turn,
                "r-2"
            )
        ),
        "relay.source_conflict"
    );
    // Cross-verb reuse of same (route, id) on talk.relay.say and notes.relay_stop -> relay.source_conflict.
    assert_eq!(
        v.refused_word(
            RELAY,
            &v.place,
            SAY,
            json!({
                "binding": binding,
                "room": v.room,
                "source": {"route": "route-replay", "id": "evt-stable-1", "at": source_at},
                "text": "reused id in say",
            })
        ),
        "relay.source_conflict"
    );
    assert_eq!(
        v.refused_word(
            RELAY,
            &v.place,
            STOP,
            json!({
                "binding": binding,
                "room": v.room,
                "source": {"route": "route-replay", "id": "evt-stable-1", "at": source_at},
            })
        ),
        "relay.source_conflict"
    );

    // New event id on already-settled card -> relay.closed.
    assert_eq!(
        v.refused_word(
            RELAY,
            &v.place,
            PRESS,
            press_args(
                &binding,
                &v.room,
                "route-replay",
                "evt-new-2",
                source_at + 5,
                &ask_turn,
                "r-2"
            )
        ),
        "relay.closed"
    );

    // Revoke grant + restart: replay AND fresh press on an open card both fail.
    let open_card = v.create_choice(
        LEAD,
        &v.place,
        &v.room,
        &v.owner,
        "Still open after revoke?",
        standard_options(),
        Value::Null,
    );
    let open_turn = open_card["turn"].as_str().unwrap().to_owned();
    v.take_back(&grant);
    v.restart();

    let after_revoke_replay = v.refused_word(
        RELAY,
        &v.place,
        PRESS,
        press_args(
            &binding,
            &v.room,
            "route-replay",
            "evt-stable-1",
            source_at,
            &ask_turn,
            "r-2",
        ),
    );
    assert!(
        after_revoke_replay == "grant.missing_power" || after_revoke_replay == "relay.denied",
        "revoked replay must fail: {after_revoke_replay}"
    );
    let after_revoke_open = v.refused_word(
        RELAY,
        &v.place,
        PRESS,
        press_args(
            &binding,
            &v.room,
            "route-replay",
            "evt-after-revoke",
            source_at + 10,
            &open_turn,
            "blue",
        ),
    );
    assert!(
        after_revoke_open == "grant.missing_power" || after_revoke_open == "relay.denied",
        "revoked press must fail: {after_revoke_open}"
    );
    assert!(v.open_ask_turns(OWNER).contains(&open_turn));
}

#[test]
fn two_presses_one_winner_one_closed_refusal() {
    let v = Vault::new();
    let ends = now_ms() + 600_000;
    let (_grant, binding) = v.bind_relay("route-race", &[READ, PRESS], ends);

    let card = v.create_choice(
        LEAD,
        &v.place,
        &v.room,
        &v.owner,
        "Pick exactly one winner?",
        standard_options(),
        standard_rec(),
    );
    let ask_turn = card["turn"].as_str().unwrap().to_owned();
    let _ = v.wake(true);

    let barrier = Arc::new(Barrier::new(2));
    let program = v.program.clone();
    let root = v.root.clone();
    let place = v.place.clone();
    let args_a = press_args(
        &binding,
        &v.room,
        "route-race",
        "race-a",
        5001,
        &ask_turn,
        "blue",
    );
    let args_b = press_args(
        &binding,
        &v.room,
        "route-race",
        "race-b",
        5002,
        &ask_turn,
        "r-2",
    );

    let spawn = |args: Value, b: Arc<Barrier>, prog: PathBuf, rt: PathBuf, pl: Value| {
        thread::spawn(move || {
            b.wait();
            run_oneiron_call(
                &prog,
                &rt,
                RELAY,
                Some(&pl),
                PRESS,
                None,
                CallBody::Json(&args.to_string()),
            )
        })
    };
    let h1 = spawn(
        args_a,
        Arc::clone(&barrier),
        program.clone(),
        root.clone(),
        place.clone(),
    );
    let h2 = spawn(args_b, barrier, program, root, place);
    let r1 = h1.join().unwrap();
    let r2 = h2.join().unwrap();

    let results = [r1, r2];
    let winners: Vec<&Value> = results.iter().filter(|r| r["answer"] == "done").collect();
    let losers: Vec<&Value> = results
        .iter()
        .filter(|r| r["data"]["word"].as_str() == Some("relay.closed"))
        .collect();
    assert_eq!(winners.len(), 1, "expected exactly 1 winner: {results:?}");
    assert_eq!(
        losers.len(),
        1,
        "expected exactly 1 relay.closed loser: {results:?}"
    );

    let win_turn = winners[0]["output"]["turn"].as_str().unwrap().to_owned();
    let ask_msg = card["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .as_str()
        .unwrap();
    let answering_turns: Vec<&Value> = v
        .room_turns()
        .into_iter()
        .filter(|t| t["row"]["answers"].as_str() == Some(ask_msg))
        .collect::<Vec<_>>()
        .into_iter()
        .map(|_| ())
        .collect::<Vec<_>>()
        .len()
        .eq(&1)
        .then_some(Vec::new())
        .expect("room must have exactly one reply answering the choice card");
    let _ = answering_turns;
    let seen = v.read_turn_verified(OWNER, &win_turn);
    assert_eq!(seen["turn"]["relay"]["ask"], ask_turn);
    assert!(!v.open_ask_turns(OWNER).contains(&ask_turn));
    assert!(!v.place_ask_ids(CARRIER).contains(&ask_turn));
    assert_eq!(v.wake(true)["taken"], true);
    assert_eq!(v.wake(true)["taken"], false);
}

#[test]
fn phone_press_cannot_answer_tasks_or_held_act() {
    let v = Vault::new();
    let ends = now_ms() + 600_000;
    let (_grant, binding) = v.bind_relay("route-scope", &[READ, PRESS], ends);

    // 1. Real Tasks ask addressed to Owner.
    let task_asked = v.done(
        LEAD,
        &v.place,
        "tasks.ask",
        json!({
            "task": null,
            "spec": {
                "what": "Approve quarterly budget?",
                "options": [
                    {"id": "blue", "then": "keep budget"},
                    {"id": "r-2", "then": "expand budget"}
                ],
                "rec": {"option": "blue", "why": "conservative"},
                "who": [v.owner],
                "need": 1,
                "decide": "First",
                "until": null,
                "default": "Proceed",
                "consult": false
            }
        }),
    );
    let task_ask_id = task_asked["asked"]["ask"].as_str().unwrap().to_owned();

    // 2. Real guarded enrolment hold (people.enrol_key left unconfirmed).
    let raw_enrol = v.key_new("relay-key2", &v.relay);
    let held_call = v.next_call("guarded-enrol");
    let held = run_oneiron_call(
        &v.program,
        &v.root,
        OWNER,
        None,
        "people.enrol_key",
        Some(&held_call),
        CallBody::RawHex(&raw_enrol),
    );
    assert_eq!(
        held["answer"], "held",
        "enrolment must hold under Check-in: {held}"
    );
    let checkin_ask_id = held_ask_id(&held);

    // Neither Tasks ask nor Check-in hold appears in talk.relay.read.
    let (_, read_page) = v.relay_read_page(&binding, None, None, 32);
    assert!(
        read_page.items.is_empty(),
        "neither task nor hold is a Talk card: {read_page:?}"
    );

    // Relay press cannot settle Tasks ask or Check-in ask -> relay.denied.
    assert_eq!(
        v.refused_word(
            RELAY,
            &v.place,
            PRESS,
            press_args(
                &binding,
                &v.room,
                "route-scope",
                "try-task",
                6001,
                &task_ask_id,
                "r-2"
            )
        ),
        "relay.denied"
    );
    assert_eq!(
        v.refused_word(
            RELAY,
            &v.place,
            PRESS,
            press_args(
                &binding,
                &v.room,
                "route-scope",
                "try-hold",
                6002,
                &checkin_ask_id,
                "ApproveOnce"
            )
        ),
        "relay.denied"
    );

    // Relay has no Tasks or Check-in authority.
    assert_eq!(
        v.refused_word(
            RELAY,
            &v.place,
            "tasks.answer",
            json!({"ask": task_ask_id, "option": "r-2", "evidence": []})
        ),
        "grant.missing_power"
    );
    let open_holds = v.call_vault(OWNER, "checkin.open_asks", Value::Null);
    assert_eq!(open_holds["answer"], "done");
    let hold_row = open_holds["output"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["ask"].as_str() == Some(checkin_ask_id.as_str()))
        .expect("exact enrolment hold must stay open")
        .clone();
    let relay_checkin = v.call_vault(
        RELAY,
        "checkin.answer",
        json!({
            "ask": checkin_ask_id,
            "effect": hold_row["effect"],
            "reply": "ApproveOnce",
            "proof": "ConfirmByHand",
        }),
    );
    assert_eq!(relay_checkin["data"]["word"], "grant.missing_power");

    // Member not asked cannot answer Tasks (tasks.not_asked); named Owner can.
    assert_eq!(
        v.refused_word(
            MEMBER,
            &v.place,
            "tasks.answer",
            json!({"ask": task_ask_id, "option": "r-2", "evidence": []})
        ),
        "tasks.not_asked"
    );
    let still_asked = v.done(OWNER, &v.place, "tasks.get", json!({"task": task_ask_id}));
    assert_eq!(still_asked["state"], "Asked");

    let answered = v.done(
        OWNER,
        &v.place,
        "tasks.answer",
        json!({"ask": task_ask_id, "option": "r-2", "evidence": []}),
    );
    assert_eq!(answered["counted"], true);
    let settled = v.done(OWNER, &v.place, "tasks.get", json!({"task": task_ask_id}));
    assert_eq!(settled["state"], "Settled");

    // Exact Check-in hold is STILL open until Owner answers Check-in directly.
    let still_open_holds = v.call_vault(OWNER, "checkin.open_asks", Value::Null);
    assert!(
        still_open_holds["output"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["ask"].as_str() == Some(checkin_ask_id.as_str())),
        "exact hold must remain open"
    );
    let approved = v.call_vault(
        OWNER,
        "checkin.answer",
        json!({
            "ask": checkin_ask_id,
            "effect": hold_row["effect"],
            "reply": "ApproveOnce",
            "proof": "ConfirmByHand",
        }),
    );
    assert_eq!(
        approved["answer"], "done",
        "Owner checkin.answer: {approved}"
    );
}

#[test]
fn press_on_other_owners_card_leaves_it_open() {
    let v = Vault::new();
    let owner2 = v.make_human_owner(OWNER2, "OwnerTwo");
    v.add_to_room(&v.place, &v.room, &owner2);

    let ends = now_ms() + 600_000;
    let (grant, binding) = v.bind_relay("route-owner1", &[READ, PRESS], ends);

    // Lead creates one card for Owner 1 and one card for Owner 2 in the same room.
    let card1 = v.create_choice(
        LEAD,
        &v.place,
        &v.room,
        &v.owner,
        "Owner 1 decision?",
        standard_options(),
        standard_rec(),
    );
    let card1_turn = card1["turn"].as_str().unwrap().to_owned();
    let card1_msg = card1["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();

    let card2 = v.create_choice(
        LEAD,
        &v.place,
        &v.room,
        &owner2,
        "Owner 2 decision?",
        standard_options(),
        standard_rec(),
    );
    let card2_turn = card2["turn"].as_str().unwrap().to_owned();
    let card2_msg = card2["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();

    // Owner 1's relay sees ONLY Card 1, never Card 2.
    let (_, page) = v.relay_read_page(&binding, None, None, 32);
    assert_eq!(page.items.len(), 1);
    assert!(
        matches!(&page.items[0], RelayItem::Choice { turn, .. } if turn.to_hex() == card1_turn)
    );

    // Owner 1's relay pressing Owner 2's card -> relay.denied, and Card 2 stays open.
    assert_eq!(
        v.refused_word(
            RELAY,
            &v.place,
            PRESS,
            press_args(
                &binding,
                &v.room,
                "route-owner1",
                "other-owner-1",
                7001,
                &card2_turn,
                "r-2"
            )
        ),
        "relay.denied"
    );

    // Owner 1 directly replying to Owner 2's card -> relay.denied, and Card 2 stays open.
    assert_eq!(
        v.refused_word(
            OWNER,
            &v.place,
            "talk.turn.post",
            json!({
                "placing": {
                    "room": v.room, "thread": card2_turn, "head": card2_turn,
                    "answers": card2_msg, "addressed": [{"Person": v.lead}],
                    "once_for": null, "continues": null, "regenerates": null,
                    "started_session": null
                },
                "parts": [{"text": "wrong owner direct reply", "quote": null}],
                "end": "Complete",
                "level": null
            })
        ),
        "relay.denied"
    );

    assert!(v.open_ask_turns(OWNER2).contains(&card2_turn));
    assert!(v.place_ask_ids(CARRIER).contains(&card2_turn));

    // Owner 2 directly settles Card 2 cleanly.
    let _ = v.done(
        OWNER2,
        &v.place,
        "talk.turn.post",
        json!({
            "placing": {
                "room": v.room, "thread": card2_turn, "head": card2_turn,
                "answers": card2_msg, "addressed": [{"Person": v.lead}],
                "once_for": null, "continues": null, "regenerates": null,
                "started_session": null
            },
            "parts": [{"text": "Owner 2 answers directly", "quote": null}],
            "end": "Complete",
            "level": null
        }),
    );
    assert!(!v.open_ask_turns(OWNER2).contains(&card2_turn));
    assert!(!v.place_ask_ids(CARRIER).contains(&card2_turn));

    // Withdraw Owner 1's relay grant: old button on Card 1 is rejected and Card 1 stays open.
    v.take_back(&grant);
    let withdrawn = v.refused_word(
        RELAY,
        &v.place,
        PRESS,
        press_args(
            &binding,
            &v.room,
            "route-owner1",
            "after-withdraw",
            7002,
            &card1_turn,
            "r-2",
        ),
    );
    assert!(
        withdrawn == "grant.missing_power" || withdrawn == "relay.denied",
        "withdrawn grant must reject old button: {withdrawn}"
    );
    assert!(v.open_ask_turns(OWNER).contains(&card1_turn));

    // Owner 1 can still settle Card 1 directly.
    let _ = v.done(
        OWNER,
        &v.place,
        "talk.turn.post",
        json!({
            "placing": {
                "room": v.room, "thread": card1_turn, "head": card1_turn,
                "answers": card1_msg, "addressed": [{"Person": v.lead}],
                "once_for": null, "continues": null, "regenerates": null,
                "started_session": null
            },
            "parts": [{"text": "Owner 1 settles after revoke", "quote": null}],
            "end": "Complete",
            "level": null
        }),
    );
    assert!(!v.open_ask_turns(OWNER).contains(&card1_turn));
}
