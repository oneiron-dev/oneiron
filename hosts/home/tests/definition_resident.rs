//! Tests for `oneiron resident admit REF` and `oneiron resident show PERSON PLACE_JSON`.

use core_gate::core_body::part_b::people::WhoIsIn;
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{GrantId, GrantKind, Holder, Reach};
use core_pack_api::decls::people::{PersonId, PersonKind};
use core_pack_api::rows::scope::{Axis, Moment, Place};
use host_home as _;
use host_node::door::{self, OwnKey};
use pack_agent_definitions::forms::{
    Admitted, Bound, Definition, MadeAs, MadeSeen, SaveArgs, Saved, SeatOf, SwitchArgs, VersionRef,
};
use pack_agent_definitions::verbs as adef_verbs;
use proofs_host::{Machine, output_of};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const TEST_PURPOSE: Purpose = Purpose::new("host.tests.definition_resident");
const SECRET_INSTRUCTIONS: &str = "SECRET_INSTRUCTIONS_DO_NOT_LEAK_IN_PROFILE";

#[derive(Deserialize)]
struct ShownGrants {
    grants: Vec<(GrantEntry, GrantState)>,
    #[serde(default)]
    ends: Vec<GrantEndEntry>,
}

#[derive(Deserialize)]
struct GrantEntry {
    id: GrantId,
    holder: Holder,
    role: Option<Name>,
    powers: BTreeSet<Name>,
    reach: Reach,
    kind: GrantKind,
}

#[derive(Deserialize, PartialEq, Eq, Debug)]
enum GrantState {
    None,
    Standing,
    Ended,
}

#[derive(Deserialize)]
struct GrantEndEntry {
    grant: GrantId,
    cause: String,
    ended_at: Option<Moment>,
    ended_by: Option<PersonId>,
}

struct Lab {
    program: PathBuf,
    machine: Machine,
    host: Child,
    owner_door: PathBuf,
    seats_door: PathBuf,
    vault_hex: String,
    machine_hex: String,
    owner_person: PersonId,
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = door::ask(&self.owner_door, "stop", &json!({}));
        let _ = self.host.kill();
        let _ = self.host.wait();
    }
}

impl Lab {
    fn start(packs: &[&str]) -> Self {
        let program = PathBuf::from(env!("CARGO_BIN_EXE_oneiron"));
        let machine = Machine::new();
        let kit_file = machine.folder().join("recovery.kit");
        let made = output_of(
            Command::new(&program)
                .arg("make")
                .arg(machine.data())
                .arg(machine.keys())
                .args(["--first-person", "Owner"])
                .arg("--recovery-kit")
                .arg(&kit_file),
        );
        assert!(made.status.success(), "{made:?}");

        let owner_door = door::door_in(&machine.keys());
        let seats_door = machine.folder().join("seats.door");
        let host = Command::new(&program)
            .arg("run")
            .arg(machine.data())
            .arg(machine.keys())
            .arg("--seats")
            .arg(&seats_door)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();

        let at = Instant::now();
        while UnixStream::connect(&owner_door).is_err() || UnixStream::connect(&seats_door).is_err()
        {
            assert!(at.elapsed() < Duration::from_secs(30));
            thread::sleep(Duration::from_millis(20));
        }

        for pack in packs {
            let installed = output_of(
                Command::new(&program)
                    .args(["install", pack])
                    .env(door::DOOR_VAR, &owner_door),
            );
            assert!(installed.status.success(), "{pack}: {installed:?}");
        }

        let status = door::ask(&owner_door, "status", &json!({})).unwrap();
        let vault_hex = status["result"]["vault"].as_str().unwrap().to_string();
        let machine_hex = status["result"]["machine"].as_str().unwrap().to_string();
        let owner_person =
            serde_json::from_value(status["result"]["first_person"].clone()).unwrap();

        Self {
            program,
            machine,
            host,
            owner_door,
            seats_door,
            vault_hex,
            machine_hex,
            owner_person,
        }
    }

    fn new_place(&self) -> Place {
        let out = output_of(Command::new(&self.program).arg("id"));
        assert!(out.status.success(), "{out:?}");
        let text = String::from_utf8(out.stdout).unwrap();
        serde_json::from_str(text.trim()).unwrap()
    }

    fn run_resident(&self, door_path: Option<&Path>, args: &[&str]) -> Output {
        let mut cmd = Command::new(&self.program);
        cmd.env_remove(door::DOOR_VAR);
        if let Some(path) = door_path {
            cmd.env(door::DOOR_VAR, path);
        }
        cmd.arg("resident").args(args);
        output_of(&mut cmd)
    }

    fn owner_json(&self, verb: &str, args: Value, place: Place) -> Value {
        let call_name = door::fresh_name();
        let params = json!({
            "verb": verb,
            "args": args,
            "place": place,
            "call": call_name,
        });
        let mut reply = door::ask(&self.owner_door, "call", &params).unwrap();
        if reply["result"]["answer"] == "held" {
            let asks = door::ask(
                &self.owner_door,
                "call",
                &json!({
                    "verb": "checkin.open_asks",
                    "args": Value::Null,
                    "place": place,
                    "call": door::fresh_name(),
                }),
            )
            .unwrap();
            let ask = asks["result"]["output"].as_array().unwrap().last().unwrap();
            let ans = door::ask(
                &self.owner_door,
                "call",
                &json!({
                    "verb": "checkin.answer",
                    "args": {
                        "ask": ask["ask"],
                        "effect": ask["effect"],
                        "reply": "ApproveOnce",
                        "proof": "ConfirmByHand",
                    },
                    "place": place,
                    "call": door::fresh_name(),
                }),
            )
            .unwrap();
            assert_eq!(ans["result"]["answer"], "done", "confirm: {ans}");
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(start.elapsed() < Duration::from_secs(10));
                thread::sleep(Duration::from_millis(20));
                reply = door::ask(&self.owner_door, "call", &params).unwrap();
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn save_definition(
        &self,
        definition: Option<Id>,
        after: Option<u32>,
        fields: Definition,
        place: Place,
    ) -> Saved {
        let out = self.owner_json(
            adef_verbs::SAVE.as_str(),
            serde_json::to_value(SaveArgs {
                definition,
                after,
                fields,
            })
            .unwrap(),
            place,
        );
        serde_json::from_value(out).unwrap()
    }

    fn grants_shown(&self, place: Place) -> ShownGrants {
        let out = self.owner_json("grant.show", Value::Null, place);
        serde_json::from_value(out).unwrap()
    }

    fn standing_grants_of(&self, person: PersonId, place: Place) -> Vec<GrantEntry> {
        let holder = Holder::person(person);
        self.grants_shown(place)
            .grants
            .into_iter()
            .filter(|(g, s)| g.holder == holder && *s == GrantState::Standing)
            .map(|(g, _)| g)
            .collect()
    }

    fn people_read(&self, place: Place) -> WhoIsIn {
        let out = self.owner_json("people.read", Value::Null, place);
        serde_json::from_value(out).unwrap()
    }

    fn enrol_key(&self, folder_name: &str, person: PersonId, place: Place) -> OwnKey {
        self.owner_json(
            "machine.name_agent",
            json!({
                "agent": person,
                "machine": self.machine_hex,
                "moved_from": null,
            }),
            place,
        );
        let folder = self.machine.folder().join(folder_name);
        let key = OwnKey::make(&folder).unwrap();
        let vault_opt = serde_json::from_value(Value::String(self.vault_hex.clone())).unwrap();
        let args = key.enrol_args(Some(vault_opt), person);
        self.owner_json(
            "people.enrol_key",
            serde_json::to_value(&args).unwrap(),
            place,
        );
        OwnKey::open(&folder).unwrap()
    }

    fn seat_call(&self, key: &OwnKey, verb: &str, args: Value, place: Place) -> Value {
        let params = json!({"verb": verb, "args": args, "place": place});
        let (reply, _) = door::call_as(&self.seats_door, key, &params.to_string()).unwrap();
        reply
    }
}

fn kit_bound() -> Vec<Name> {
    vec![
        Name::new("memory.read"),
        Name::new("notes.brief.view"),
        Name::new("notes.create"),
        Name::new("notes.find"),
        Name::new("notes.list"),
        Name::new("talk.read.room"),
        Name::new("talk.turn.post"),
    ]
}

fn sample_definition(
    name: &str,
    seat: Option<&'static str>,
    models: &[&str],
    verbs: Vec<Name>,
) -> Definition {
    Definition {
        name: name.to_string(),
        description: format!("Description for {name}"),
        instructions: SECRET_INSTRUCTIONS.to_string(),
        skills: vec![],
        connectors: vec![],
        models: models.iter().map(|s| (*s).to_string()).collect(),
        voice: None,
        persona_hole: None,
        seat: seat.map(Name::new),
        bound: Bound {
            verbs,
            places: vec![],
            propose_only: false,
        },
        dials: vec![],
    }
}

fn admit_ref_json(place: Place, definition: Id, version: u32) -> String {
    json!({
        "place": place,
        "definition": definition,
        "version": version,
    })
    .to_string()
}

fn parse_stdout_json(out: &Output) -> Value {
    assert!(
        out.status.success(),
        "expected exit 0, got {:?}\nstdout: {}\nstderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout.clone()).unwrap();
    serde_json::from_str(text.trim()).unwrap()
}

fn assert_failed_without_profile(out: &Output, expected_code: i32) -> String {
    assert_eq!(
        out.status.code(),
        Some(expected_code),
        "expected exit {expected_code}, got {:?}\nstdout: {}\nstderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stdout.is_empty(),
        "failed command must never print a profile on stdout: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    String::from_utf8(out.stderr.clone()).unwrap()
}

fn assert_no_secret_or_instructions(profile: &Value) {
    let text = profile.to_string();
    assert!(
        !text.contains(SECRET_INSTRUCTIONS),
        "leaked instructions: {text}"
    );
    let obj = profile.as_object().unwrap();
    assert!(!obj.contains_key("instructions"));
    assert!(!obj.contains_key("private_key"));
    assert!(!obj.contains_key("secret"));
    assert!(!obj.contains_key("key"));
}

enum ProxyAction {
    Forward,
    Drop,
    Reply(Value),
    ForwardAndMutate(Box<dyn FnOnce(&Value, &mut Value) + Send>),
}

type ProxyHandler = Box<dyn Fn(&Value, &[String]) -> ProxyAction + Send + Sync>;

struct DoorProxy {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    calls: Arc<Mutex<Vec<String>>>,
    thread: Option<JoinHandle<()>>,
}

impl DoorProxy {
    fn start(real_door: PathBuf, path: PathBuf, handler: ProxyHandler) -> Self {
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path).unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let calls = Arc::new(Mutex::new(Vec::new()));

        let stop_bg = Arc::clone(&stop);
        let calls_bg = Arc::clone(&calls);
        let thread = thread::spawn(move || {
            while !stop_bg.load(Ordering::Relaxed) {
                let mut client = match listener.accept() {
                    Ok((stream, _)) => stream,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    Err(_) => break,
                };
                let mut reader = BufReader::new(client.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    continue;
                }
                let req: Value = serde_json::from_str(line.trim()).unwrap();
                let verb = req
                    .pointer("/params/verb")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let action = {
                    let mut log = calls_bg.lock().unwrap();
                    let act = handler(&req, &log);
                    if !verb.is_empty() {
                        log.push(verb);
                    }
                    act
                };
                match action {
                    ProxyAction::Drop => {
                        drop(client);
                    }
                    ProxyAction::Reply(reply) => {
                        let _ = writeln!(client, "{reply}");
                        let _ = client.flush();
                    }
                    ProxyAction::Forward => {
                        let mut upstream = UnixStream::connect(&real_door).unwrap();
                        writeln!(upstream, "{}", line.trim()).unwrap();
                        upstream.flush().unwrap();
                        let mut up_reader = BufReader::new(upstream);
                        let mut up_line = String::new();
                        up_reader.read_line(&mut up_line).unwrap();
                        let _ = write!(client, "{up_line}");
                        let _ = client.flush();
                    }
                    ProxyAction::ForwardAndMutate(mutate) => {
                        let mut upstream = UnixStream::connect(&real_door).unwrap();
                        writeln!(upstream, "{}", line.trim()).unwrap();
                        upstream.flush().unwrap();
                        let mut up_reader = BufReader::new(upstream);
                        let mut up_line = String::new();
                        up_reader.read_line(&mut up_line).unwrap();
                        let mut reply: Value = serde_json::from_str(up_line.trim()).unwrap();
                        mutate(&req, &mut reply);
                        let _ = writeln!(client, "{reply}");
                        let _ = client.flush();
                    }
                }
            }
        });

        Self {
            path,
            stop,
            calls,
            thread: Some(thread),
        }
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl Drop for DoorProxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

#[test]
fn admit_and_show_pinned_kit_resident_and_later_edit() {
    let lab = Lab::start(&["agentdef", "notes", "talk"]);
    let place = lab.new_place();
    let other_world = lab.new_place();

    let v1_fields = sample_definition(
        "Harbour Kit Resident",
        Some("claude_code"),
        &["model-zeta", "model-alpha", "model-beta"],
        kit_bound(),
    );
    let expected_digest =
        hex::encode(&ContentHash::of(&postcard::to_allocvec(&v1_fields).unwrap()).0);
    let saved_v1 = lab.save_definition(None, None, v1_fields.clone(), place);
    assert_eq!(saved_v1.made.version, 1);

    let ref_v1 = admit_ref_json(place, saved_v1.made.definition, 1);
    let admit_out = lab.run_resident(Some(&lab.owner_door), &["admit", &ref_v1]);
    let profile = parse_stdout_json(&admit_out);
    assert_no_secret_or_instructions(&profile);

    let expected_keys: BTreeSet<&str> = [
        "agent",
        "place",
        "definition",
        "version",
        "name",
        "seat",
        "models",
        "on",
        "retired",
        "max_powers",
        "digest",
    ]
    .into_iter()
    .collect();
    let actual_keys: BTreeSet<&str> = profile
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(actual_keys, expected_keys);

    let agent_str = profile["agent"].as_str().unwrap().to_string();
    let agent_person: PersonId = serde_json::from_value(profile["agent"].clone()).unwrap();
    let expected_powers: BTreeSet<Name> = kit_bound().into_iter().collect();

    assert_eq!(profile["place"], serde_json::to_value(place).unwrap());
    assert_eq!(
        profile["definition"],
        serde_json::to_value(saved_v1.made.definition).unwrap()
    );
    assert_eq!(profile["version"], json!(1));
    assert_eq!(profile["name"], json!("Harbour Kit Resident"));
    assert_eq!(profile["seat"], json!("claude_code"));
    assert_eq!(
        profile["models"],
        json!(["model-zeta", "model-alpha", "model-beta"])
    );
    assert_eq!(profile["on"], json!(true));
    assert_eq!(profile["retired"], json!(false));
    assert_eq!(
        profile["max_powers"],
        serde_json::to_value(&expected_powers).unwrap()
    );
    assert_eq!(profile["digest"], json!(expected_digest));
    assert_eq!(profile["digest"].as_str().unwrap().len(), 64);

    // Returned person carries the definition name in people.read.
    let who = lab.people_read(place);
    assert!(
        who.people
            .iter()
            .any(|(p, k)| *p == agent_person && *k == PersonKind::Agent)
    );
    let label = who
        .labels
        .iter()
        .find(|(p, _)| *p == agent_person)
        .map(|(_, l)| l.as_str());
    assert_eq!(label, Some("Harbour Kit Resident"));

    // Returned person is the Resident in agentdef.made_from.
    let made: Vec<MadeSeen> = serde_json::from_value(lab.owner_json(
        adef_verbs::MADE_FROM.as_str(),
        json!({"definition": saved_v1.made.definition}),
        place,
    ))
    .unwrap();
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].made, agent_person.0);
    assert_eq!(made[0].made_as, MadeAs::Resident);
    assert_eq!(made[0].from, saved_v1.made);

    // Initial Vault grant is Ended (TakenBack); sole standing grant is roleless Ordinary At(place)
    // holding exactly the bound powers.
    let shown = lab.grants_shown(place);
    let holder = Holder::person(agent_person);
    let ended_vault: Vec<_> = shown
        .grants
        .iter()
        .filter(|(g, s)| g.holder == holder && *s == GrantState::Ended && g.reach == Reach::Vault)
        .collect();
    assert_eq!(ended_vault.len(), 1, "initial Vault grant must be Ended");
    let end_rec = shown
        .ends
        .iter()
        .find(|e| e.grant == ended_vault[0].0.id)
        .expect("end record for broad Vault grant");
    assert_eq!(end_rec.cause, "TakenBack");
    assert!(end_rec.ended_at.is_some());
    assert_eq!(end_rec.ended_by, Some(lab.owner_person));

    let standing = lab.standing_grants_of(agent_person, place);
    assert_eq!(standing.len(), 1);
    assert_eq!(standing[0].role, None);
    assert_eq!(standing[0].reach, Reach::At(place));
    assert_eq!(standing[0].kind, GrantKind::Ordinary);
    assert_eq!(standing[0].powers, expected_powers);

    // Enrol a key separately and prove the narrowed grant works at place, not elsewhere, and not
    // for ungranted verbs.
    let room = lab.owner_json("scope.make_room", Value::Null, place);
    lab.owner_json(
        "scope.add_to_room",
        json!({"room": room, "who": agent_person, "history": "Full", "role": null}),
        place,
    );
    let key = lab.enrol_key("harbour-resident-key", agent_person, place);
    let listed_at_place = lab.seat_call(
        &key,
        "notes.list",
        json!({"kind": null, "tag": null, "about": null, "count": null}),
        place,
    );
    assert_eq!(
        listed_at_place["result"]["answer"], "done",
        "{listed_at_place}"
    );
    assert_eq!(
        listed_at_place["result"]["receipt"]["under"],
        json!([standing[0].id])
    );

    let room_read = lab.seat_call(
        &key,
        "talk.read.room",
        json!({"room": room, "after": null, "rows": 5}),
        place,
    );
    assert_eq!(room_read["result"]["answer"], "done", "{room_read}");

    let owner_note = lab.owner_json(
        "notes.create",
        json!({
            "kind": "observation",
            "title": "owner-note",
            "tags": [],
            "about": [],
            "text": "note at dedicated place",
            "overrides": {"extraction": "disabled"},
            "source": "UserStated",
            "written_from": [],
            "origin": null,
        }),
        place,
    );
    let note_id = owner_note["note"].clone();

    let elsewhere = lab.seat_call(
        &key,
        "notes.list",
        json!({"kind": null, "tag": null, "about": null, "count": null}),
        other_world,
    );
    assert!(
        elsewhere.get("error").is_some(),
        "narrowed grant must not reach another world: {elsewhere}"
    );
    let ungranted = lab.seat_call(&key, "notes.archive", json!({"note": note_id}), place);
    assert!(
        ungranted.get("error").is_some(),
        "narrowed grant must not cover ungranted verb: {ungranted}"
    );

    // `oneiron resident show PERSON PLACE_JSON` matches the profile without requiring digest.
    let place_json = serde_json::to_string(&place).unwrap();
    let show_v1 = parse_stdout_json(
        &lab.run_resident(Some(&lab.owner_door), &["show", &agent_str, &place_json]),
    );
    assert_no_secret_or_instructions(&show_v1);
    let mut admit_without_digest = profile.clone();
    admit_without_digest
        .as_object_mut()
        .unwrap()
        .remove("digest");
    assert_eq!(show_v1, admit_without_digest);

    // Later edit saves v2 with different name, seat, model order, and powers.
    let v2_fields = sample_definition(
        "Harbour Kit Resident v2",
        Some("other_seat"),
        &["model-beta", "model-zeta"],
        vec![Name::new("memory.read"), Name::new("notes.find")],
    );
    let saved_v2 = lab.save_definition(Some(saved_v1.made.definition), Some(1), v2_fields, place);
    assert_eq!(saved_v2.made.version, 2);

    // Newest version in agentdef.get changed to v2...
    let newest = lab.owner_json(
        adef_verbs::GET.as_str(),
        json!({"definition": saved_v1.made.definition, "version": null}),
        place,
    );
    assert_eq!(newest["made"]["version"], json!(2));
    assert_eq!(newest["fields"]["name"], json!("Harbour Kit Resident v2"));

    // ...but `resident show` for v1's person keeps original seat, version, name, model order, powers.
    let show_after_edit = parse_stdout_json(
        &lab.run_resident(Some(&lab.owner_door), &["show", &agent_str, &place_json]),
    );
    assert_eq!(show_after_edit, admit_without_digest);

    // Admitting v2 makes a second resident without disturbing v1's resident or grant.
    let ref_v2 = admit_ref_json(place, saved_v1.made.definition, 2);
    let profile_v2 =
        parse_stdout_json(&lab.run_resident(Some(&lab.owner_door), &["admit", &ref_v2]));
    assert_eq!(profile_v2["version"], json!(2));
    assert_eq!(profile_v2["seat"], json!("other_seat"));
    assert_eq!(profile_v2["models"], json!(["model-beta", "model-zeta"]));
    assert_ne!(profile_v2["agent"], profile["agent"]);
    assert_eq!(lab.standing_grants_of(agent_person, place).len(), 1);

    // Second admit of v1 is refused and does not disturb the existing narrowed grant.
    let dup = lab.run_resident(Some(&lab.owner_door), &["admit", &ref_v1]);
    let dup_err = assert_failed_without_profile(&dup, 1);
    assert!(
        dup_err.contains("agent_admitted_already"),
        "expected duplicate refusal, got: {dup_err}"
    );
    let standing_after_dup = lab.standing_grants_of(agent_person, place);
    assert_eq!(standing_after_dup.len(), 1);
    assert_eq!(standing_after_dup[0].reach, Reach::At(place));

    // Switching definition off updates `on` in `show`, and refuses admitting new versions.
    lab.owner_json(
        adef_verbs::SET_OFF.as_str(),
        serde_json::to_value(SwitchArgs {
            definition: saved_v1.made.definition,
        })
        .unwrap(),
        place,
    );
    let show_off = parse_stdout_json(
        &lab.run_resident(Some(&lab.owner_door), &["show", &agent_str, &place_json]),
    );
    assert_eq!(show_off["on"], json!(false));
    assert_eq!(show_off["retired"], json!(false));
    assert_eq!(show_off["version"], json!(1));
    assert_eq!(
        show_off["models"],
        json!(["model-zeta", "model-alpha", "model-beta"])
    );
}

#[test]
fn omitted_seat_follows_setting_and_invited_id_show_preserves_invite_and_loop() {
    let lab = Lab::start(&["agentdef", "notes"]);
    let place = lab.new_place();
    let place_json = serde_json::to_string(&place).unwrap();

    // Verify default loop seat behavior is preserved.
    let default_setting = lab.owner_json("setting.read", json!("agentdef.default_seat"), place);
    assert_eq!(default_setting["value"], json!({"Name": "loop"}));

    let omitted_def = sample_definition(
        "Omitted Seat Resident",
        None,
        &["first-model", "second-model"],
        vec![Name::new("memory.read"), Name::new("notes.find")],
    );
    let pinned_def = sample_definition(
        "Pinned Seat Resident",
        Some("pinned_seat"),
        &["only-model"],
        vec![Name::new("memory.read"), Name::new("notes.find")],
    );
    let saved_omitted = lab.save_definition(None, None, omitted_def, place);
    let saved_pinned = lab.save_definition(None, None, pinned_def, place);

    let admitted_omitted = parse_stdout_json(&lab.run_resident(
        Some(&lab.owner_door),
        &[
            "admit",
            &admit_ref_json(place, saved_omitted.made.definition, 1),
        ],
    ));
    assert_eq!(admitted_omitted["seat"], json!("loop"));
    let omitted_agent = admitted_omitted["agent"].as_str().unwrap().to_string();

    let admitted_pinned = parse_stdout_json(&lab.run_resident(
        Some(&lab.owner_door),
        &[
            "admit",
            &admit_ref_json(place, saved_pinned.made.definition, 1),
        ],
    ));
    assert_eq!(admitted_pinned["seat"], json!("pinned_seat"));
    let pinned_agent = admitted_pinned["agent"].as_str().unwrap().to_string();

    // `agentdef.get` still returns null for omitted seat, while `resident show` resolves the Setting.
    let raw_get = lab.owner_json(
        adef_verbs::GET.as_str(),
        json!({"definition": saved_omitted.made.definition, "version": 1}),
        place,
    );
    assert!(raw_get["fields"]["seat"].is_null());

    // Change agentdef.default_seat Setting -> omitted-seat resident follows it, pinned keeps its own.
    lab.owner_json(
        "setting.set",
        json!({"key": "agentdef.default_seat", "place": "Vault", "value": {"Name": "custom_seat"}}),
        place,
    );
    let shown_omitted = parse_stdout_json(&lab.run_resident(
        Some(&lab.owner_door),
        &["show", &omitted_agent, &place_json],
    ));
    assert_eq!(shown_omitted["seat"], json!("custom_seat"));

    let shown_pinned = parse_stdout_json(
        &lab.run_resident(Some(&lab.owner_door), &["show", &pinned_agent, &place_json]),
    );
    assert_eq!(shown_pinned["seat"], json!("pinned_seat"));

    // A fresh omitted-seat admission under the updated Setting reports the new effective seat.
    let second_omitted = sample_definition(
        "Omitted Seat Resident Two",
        None,
        &["m-one"],
        vec![Name::new("memory.read")],
    );
    let saved_second = lab.save_definition(None, None, second_omitted, place);
    let admitted_second = parse_stdout_json(&lab.run_resident(
        Some(&lab.owner_door),
        &[
            "admit",
            &admit_ref_json(place, saved_second.made.definition, 1),
        ],
    ));
    assert_eq!(admitted_second["seat"], json!("custom_seat"));

    // Ordinary people.invite + accept + role + key enrolment still works cleanly.
    let invite = lab.owner_json(
        "people.invite",
        json!({
            "kind": "Agent",
            "label": "Ordinary Invited Seat",
            "lasts": 86_400_000,
            "by_link": false,
            "asks_account": false,
        }),
        place,
    );
    let invited_person: PersonId = serde_json::from_value(invite["person"].clone()).unwrap();
    let invited_hex = invite["person"].as_str().unwrap().to_string();
    lab.owner_json(
        "people.accept",
        json!({"invitation": invite["invitation"]}),
        place,
    );
    lab.owner_json(
        "grant.give_role",
        json!({
            "holder": {"kind": "Person", "id": invited_person},
            "role": "member",
            "reach": {"At": place},
        }),
        place,
    );
    let invited_key = lab.enrol_key("invited-key", invited_person, place);
    let invited_read = lab.seat_call(
        &invited_key,
        "notes.list",
        json!({"kind": null, "tag": null, "about": null, "count": null}),
        place,
    );
    assert_eq!(invited_read["result"]["answer"], "done", "{invited_read}");

    // `resident show` also works for an invited id after binding without inferring the person id
    // from the definition digest.
    let def_id = saved_omitted.made.definition;
    let owner_id = lab.owner_person.0;
    let proxy_path = lab.machine.folder().join("invited-bind.door");
    let proxy = DoorProxy::start(
        lab.owner_door.clone(),
        proxy_path.clone(),
        Box::new(move |req, _| {
            let verb = req.pointer("/params/verb").and_then(Value::as_str);
            let id = req.get("id").cloned().unwrap_or(json!(1));
            match verb {
                Some("agentdef.seat_of") => {
                    let seat = SeatOf {
                        definition: def_id,
                        version: 1,
                        on: true,
                        retired: false,
                        seat: Name::new("custom_seat"),
                    };
                    let raw = hex::encode(&postcard::to_allocvec(&seat).unwrap());
                    ProxyAction::Reply(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "answer": "done",
                            "output": serde_json::to_value(&seat).unwrap(),
                            "output_raw": raw,
                        }
                    }))
                }
                Some("agentdef.made_from") => {
                    let made = vec![MadeSeen {
                        from: VersionRef {
                            definition: def_id,
                            version: 1,
                        },
                        made: invited_person.0,
                        made_as: MadeAs::Resident,
                        by: owner_id,
                        at: Moment(1),
                    }];
                    let raw = hex::encode(&postcard::to_allocvec(&made).unwrap());
                    ProxyAction::Reply(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "answer": "done",
                            "output": serde_json::to_value(&made).unwrap(),
                            "output_raw": raw,
                        }
                    }))
                }
                _ => ProxyAction::Forward,
            }
        }),
    );

    let shown_invited = parse_stdout_json(
        &lab.run_resident(Some(&proxy.path), &["show", &invited_hex, &place_json]),
    );
    assert_no_secret_or_instructions(&shown_invited);
    assert_eq!(shown_invited["agent"], json!(invited_hex));
    assert_eq!(
        shown_invited["definition"],
        serde_json::to_value(def_id).unwrap()
    );
    assert_eq!(shown_invited["version"], json!(1));
    assert_eq!(shown_invited["name"], json!("Omitted Seat Resident"));
    assert_eq!(shown_invited["seat"], json!("custom_seat"));
    assert_eq!(
        shown_invited["models"],
        json!(["first-model", "second-model"])
    );
}

#[test]
fn failed_narrowing_and_held_unknown_stopped_never_release_profile_or_wide_grant() {
    let lab = Lab::start(&["agentdef", "notes"]);
    let place = lab.new_place();

    // 1. agentdef.admit returns `held` -> preserved, no second automatic admission, no grant.give.
    {
        let saved = lab.save_definition(
            None,
            None,
            sample_definition("Held Admit", None, &["m1"], vec![Name::new("memory.read")]),
            place,
        );
        let proxy = DoorProxy::start(
            lab.owner_door.clone(),
            lab.machine.folder().join("held-admit.door"),
            Box::new(|req, _| {
                if req.pointer("/params/verb").and_then(Value::as_str) == Some("agentdef.admit") {
                    let id = req.get("id").cloned().unwrap_or(json!(1));
                    ProxyAction::Reply(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {"answer": "held", "held": {"ask": "held-ask-1"}}
                    }))
                } else {
                    ProxyAction::Forward
                }
            }),
        );
        let out = lab.run_resident(
            Some(&proxy.path),
            &["admit", &admit_ref_json(place, saved.made.definition, 1)],
        );
        let err = assert_failed_without_profile(&out, 1);
        assert!(err.contains("held"), "expected held in stderr: {err}");
        let calls = proxy.calls();
        assert_eq!(
            calls
                .iter()
                .filter(|v| v.as_str() == "agentdef.admit")
                .count(),
            1
        );
        assert!(!calls.iter().any(|v| v == "grant.give"));
    }

    // 2. agentdef.admit transport drops -> unknown outcome preserved, never retried.
    {
        let saved = lab.save_definition(
            None,
            None,
            sample_definition(
                "Unknown Admit",
                None,
                &["m1"],
                vec![Name::new("memory.read")],
            ),
            place,
        );
        let proxy = DoorProxy::start(
            lab.owner_door.clone(),
            lab.machine.folder().join("unknown-admit.door"),
            Box::new(|req, _| {
                if req.pointer("/params/verb").and_then(Value::as_str) == Some("agentdef.admit") {
                    ProxyAction::Drop
                } else {
                    ProxyAction::Forward
                }
            }),
        );
        let out = lab.run_resident(
            Some(&proxy.path),
            &["admit", &admit_ref_json(place, saved.made.definition, 1)],
        );
        let err = assert_failed_without_profile(&out, 1);
        assert!(err.contains("unknown"), "expected unknown in stderr: {err}");
        let calls = proxy.calls();
        assert_eq!(calls, vec!["agentdef.admit"]);
    }

    // 3. agentdef.admit returns definition_stopped -> rejected, no grant.give, wide grant cleaned.
    {
        let saved = lab.save_definition(
            None,
            None,
            sample_definition(
                "Stopped Admit",
                None,
                &["m1"],
                vec![Name::new("memory.read")],
            ),
            place,
        );
        let admitted_person: Arc<Mutex<Option<PersonId>>> = Arc::new(Mutex::new(None));
        let cap = Arc::clone(&admitted_person);
        let proxy = DoorProxy::start(
            lab.owner_door.clone(),
            lab.machine.folder().join("stopped-admit.door"),
            Box::new(move |req, _| {
                if req.pointer("/params/verb").and_then(Value::as_str) == Some("agentdef.admit") {
                    let cap_inner = Arc::clone(&cap);
                    ProxyAction::ForwardAndMutate(Box::new(move |_, reply| {
                        let raw_hex = reply["result"]["output_raw"].as_str().unwrap();
                        let bytes = hex::decode_vec_any_case(raw_hex).unwrap();
                        let mut admitted: Admitted = postcard::from_bytes(&bytes).unwrap();
                        *cap_inner.lock().unwrap() = Some(PersonId(admitted.agent));
                        admitted.definition_stopped = Some(Name::new("agentdef.off"));
                        reply["result"]["output"] = serde_json::to_value(&admitted).unwrap();
                        reply["result"]["output_raw"] =
                            json!(hex::encode(&postcard::to_allocvec(&admitted).unwrap()));
                    }))
                } else {
                    ProxyAction::Forward
                }
            }),
        );
        let out = lab.run_resident(
            Some(&proxy.path),
            &["admit", &admit_ref_json(place, saved.made.definition, 1)],
        );
        let err = assert_failed_without_profile(&out, 1);
        assert!(
            err.contains("agentdef.off"),
            "expected agentdef.off in stderr: {err}"
        );
        let calls = proxy.calls();
        assert!(!calls.iter().any(|v| v == "grant.give"));
        let person = admitted_person.lock().unwrap().expect("captured person");
        assert!(
            lab.standing_grants_of(person, place).is_empty(),
            "stopped admission must not leave a standing Vault grant"
        );
    }

    // 4. grant.take_back fails (held) -> no reissue, no profile, single admit.
    {
        let saved = lab.save_definition(
            None,
            None,
            sample_definition(
                "TakeBack Held",
                None,
                &["m1"],
                vec![Name::new("memory.read")],
            ),
            place,
        );
        let proxy = DoorProxy::start(
            lab.owner_door.clone(),
            lab.machine.folder().join("takeback-held.door"),
            Box::new(|req, _| {
                if req.pointer("/params/verb").and_then(Value::as_str) == Some("grant.take_back") {
                    let id = req.get("id").cloned().unwrap_or(json!(1));
                    ProxyAction::Reply(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {"answer": "held", "held": {"ask": "tb-ask"}}
                    }))
                } else {
                    ProxyAction::Forward
                }
            }),
        );
        let out = lab.run_resident(
            Some(&proxy.path),
            &["admit", &admit_ref_json(place, saved.made.definition, 1)],
        );
        let err = assert_failed_without_profile(&out, 1);
        assert!(err.contains("held"), "{err}");
        let calls = proxy.calls();
        assert_eq!(
            calls
                .iter()
                .filter(|v| v.as_str() == "agentdef.admit")
                .count(),
            1
        );
        assert!(!calls.iter().any(|v| v == "grant.give"));
    }

    // 5. grant.show after take_back fails to observe end -> no reissue, no profile.
    {
        let saved = lab.save_definition(
            None,
            None,
            sample_definition(
                "End Unobserved",
                None,
                &["m1"],
                vec![Name::new("memory.read")],
            ),
            place,
        );
        let first_show_reply: Arc<Mutex<Option<Value>>> = Arc::new(Mutex::new(None));
        let cap = Arc::clone(&first_show_reply);
        let proxy = DoorProxy::start(
            lab.owner_door.clone(),
            lab.machine.folder().join("unobserved-end.door"),
            Box::new(move |req, prev| {
                if req.pointer("/params/verb").and_then(Value::as_str) == Some("grant.show") {
                    let show_count = prev.iter().filter(|v| v.as_str() == "grant.show").count();
                    if show_count == 0 {
                        let cap_inner = Arc::clone(&cap);
                        ProxyAction::ForwardAndMutate(Box::new(move |_, reply| {
                            *cap_inner.lock().unwrap() = Some(reply.clone());
                        }))
                    } else {
                        // Replay stale grant.show where broad Vault grant still appears Standing.
                        let mut stale = cap.lock().unwrap().clone().unwrap();
                        stale["id"] = req.get("id").cloned().unwrap_or(json!(1));
                        ProxyAction::Reply(stale)
                    }
                } else {
                    ProxyAction::Forward
                }
            }),
        );
        let out = lab.run_resident(
            Some(&proxy.path),
            &["admit", &admit_ref_json(place, saved.made.definition, 1)],
        );
        let err = assert_failed_without_profile(&out, 1);
        assert!(err.contains("standing"), "{err}");
        assert!(!proxy.calls().iter().any(|v| v == "grant.give"));
    }

    // 6. grant.give fails (refused) after real take_back + observed end -> no profile, AND real
    // vault keeps ZERO standing grants (wide Vault give stays Ended).
    {
        let saved = lab.save_definition(
            None,
            None,
            sample_definition(
                "Give Refused",
                None,
                &["m1"],
                vec![Name::new("memory.read")],
            ),
            place,
        );
        let admitted_person: Arc<Mutex<Option<PersonId>>> = Arc::new(Mutex::new(None));
        let cap = Arc::clone(&admitted_person);
        let proxy = DoorProxy::start(
            lab.owner_door.clone(),
            lab.machine.folder().join("give-refused.door"),
            Box::new(
                move |req, _| match req.pointer("/params/verb").and_then(Value::as_str) {
                    Some("agentdef.admit") => {
                        let cap_inner = Arc::clone(&cap);
                        ProxyAction::ForwardAndMutate(Box::new(move |_, reply| {
                            let person: PersonId =
                                serde_json::from_value(reply["result"]["output"]["agent"].clone())
                                    .unwrap();
                            *cap_inner.lock().unwrap() = Some(person);
                        }))
                    }
                    Some("grant.give") => {
                        let id = req.get("id").cloned().unwrap_or(json!(1));
                        ProxyAction::Reply(json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": {
                                "code": -32000,
                                "message": "grant.refused: injected reissue refusal",
                                "data": {"word": "grant.refused"}
                            }
                        }))
                    }
                    _ => ProxyAction::Forward,
                },
            ),
        );
        let out = lab.run_resident(
            Some(&proxy.path),
            &["admit", &admit_ref_json(place, saved.made.definition, 1)],
        );
        let err = assert_failed_without_profile(&out, 1);
        assert!(err.contains("grant.refused"), "{err}");
        let person = admitted_person.lock().unwrap().expect("captured person");
        assert!(
            lab.standing_grants_of(person, place).is_empty(),
            "failed narrowing reissue must never leave the wide Vault grant standing"
        );
    }

    // 7. grant.give drops socket (unknown outcome) -> no retry, no profile, 0 standing grants.
    {
        let saved = lab.save_definition(
            None,
            None,
            sample_definition(
                "Give Unknown",
                None,
                &["m1"],
                vec![Name::new("memory.read")],
            ),
            place,
        );
        let admitted_person: Arc<Mutex<Option<PersonId>>> = Arc::new(Mutex::new(None));
        let cap = Arc::clone(&admitted_person);
        let proxy = DoorProxy::start(
            lab.owner_door.clone(),
            lab.machine.folder().join("give-unknown.door"),
            Box::new(
                move |req, _| match req.pointer("/params/verb").and_then(Value::as_str) {
                    Some("agentdef.admit") => {
                        let cap_inner = Arc::clone(&cap);
                        ProxyAction::ForwardAndMutate(Box::new(move |_, reply| {
                            let person: PersonId =
                                serde_json::from_value(reply["result"]["output"]["agent"].clone())
                                    .unwrap();
                            *cap_inner.lock().unwrap() = Some(person);
                        }))
                    }
                    Some("grant.give") => ProxyAction::Drop,
                    _ => ProxyAction::Forward,
                },
            ),
        );
        let out = lab.run_resident(
            Some(&proxy.path),
            &["admit", &admit_ref_json(place, saved.made.definition, 1)],
        );
        let err = assert_failed_without_profile(&out, 1);
        assert!(err.contains("unknown"), "{err}");
        let calls = proxy.calls();
        assert_eq!(
            calls.iter().filter(|v| v.as_str() == "grant.give").count(),
            1
        );
        assert_eq!(
            calls
                .iter()
                .filter(|v| v.as_str() == "agentdef.admit")
                .count(),
            1
        );
        let person = admitted_person.lock().unwrap().expect("captured person");
        assert!(lab.standing_grants_of(person, place).is_empty());
    }
}

#[test]
fn place_version_bound_and_cli_boundaries_never_guess() {
    let lab = Lab::start(&["agentdef", "notes"]);
    let place_p = lab.new_place();
    let place_q = lab.new_place();
    let sub_p = Place {
        facet: Axis::One(Id::of(TEST_PURPOSE, &[b"sub-facet"])),
        ..place_p
    };

    let saved_p = lab.save_definition(
        None,
        None,
        sample_definition(
            "World P Resident",
            None,
            &["m1"],
            vec![Name::new("memory.read")],
        ),
        place_p,
    );
    let saved_sub = lab.save_definition(
        None,
        None,
        sample_definition(
            "Sub-P Resident",
            None,
            &["m1"],
            vec![Name::new("memory.read")],
        ),
        sub_p,
    );

    // Wrong world Q is never guessed back to P.
    let err_q = assert_failed_without_profile(
        &lab.run_resident(
            Some(&lab.owner_door),
            &[
                "admit",
                &admit_ref_json(place_q, saved_p.made.definition, 1),
            ],
        ),
        1,
    );
    assert!(err_q.contains("no_such_definition"), "{err_q}");

    // Non-existent version is never guessed back to newest.
    let err_v99 = assert_failed_without_profile(
        &lab.run_resident(
            Some(&lab.owner_door),
            &[
                "admit",
                &admit_ref_json(place_p, saved_p.made.definition, 99),
            ],
        ),
        1,
    );
    assert!(err_v99.contains("no_such_definition"), "{err_v99}");

    // Version 0 and pack stamp strings are rejected as bad CLI refs (exit 2).
    assert_failed_without_profile(
        &lab.run_resident(
            Some(&lab.owner_door),
            &[
                "admit",
                &admit_ref_json(place_p, saved_p.made.definition, 0),
            ],
        ),
        2,
    );
    let pack_stamp_ref = json!({
        "place": place_p,
        "definition": saved_p.made.definition,
        "version": "0.5.0",
    })
    .to_string();
    assert_failed_without_profile(
        &lab.run_resident(Some(&lab.owner_door), &["admit", &pack_stamp_ref]),
        2,
    );
    let extra_field_ref = json!({
        "place": place_p,
        "definition": saved_p.made.definition,
        "version": 1,
        "extra": true,
    })
    .to_string();
    assert_failed_without_profile(
        &lab.run_resident(Some(&lab.owner_door), &["admit", &extra_field_ref]),
        2,
    );

    // Definition saved at sub_p cannot be admitted from wider place_p, and after admitting at
    // sub_p cannot be shown from wider place_p or other world Q.
    let err_wider = assert_failed_without_profile(
        &lab.run_resident(
            Some(&lab.owner_door),
            &[
                "admit",
                &admit_ref_json(place_p, saved_sub.made.definition, 1),
            ],
        ),
        1,
    );
    assert!(err_wider.contains("not_at_its_place"), "{err_wider}");

    let admitted_sub = parse_stdout_json(&lab.run_resident(
        Some(&lab.owner_door),
        &[
            "admit",
            &admit_ref_json(sub_p, saved_sub.made.definition, 1),
        ],
    ));
    let sub_agent = admitted_sub["agent"].as_str().unwrap();
    let sub_p_json = serde_json::to_string(&sub_p).unwrap();
    let p_json = serde_json::to_string(&place_p).unwrap();
    let q_json = serde_json::to_string(&place_q).unwrap();

    assert_failed_without_profile(
        &lab.run_resident(Some(&lab.owner_door), &["show", sub_agent, &p_json]),
        1,
    );
    assert_failed_without_profile(
        &lab.run_resident(Some(&lab.owner_door), &["show", sub_agent, &q_json]),
        1,
    );
    let shown_sub = parse_stdout_json(
        &lab.run_resident(Some(&lab.owner_door), &["show", sub_agent, &sub_p_json]),
    );
    assert_eq!(shown_sub["place"], serde_json::to_value(sub_p).unwrap());

    // Current bound semantics preserved: bound.places, propose_only, empty bound.verbs, and retired.
    let mut with_places =
        sample_definition("With Places", None, &[], vec![Name::new("memory.read")]);
    with_places.bound.places = vec![place_p];
    let saved_places = lab.save_definition(None, None, with_places, place_p);
    let err_places = assert_failed_without_profile(
        &lab.run_resident(
            Some(&lab.owner_door),
            &[
                "admit",
                &admit_ref_json(place_p, saved_places.made.definition, 1),
            ],
        ),
        1,
    );
    assert!(err_places.contains("not_built"), "{err_places}");

    let mut propose_only =
        sample_definition("Propose Only", None, &[], vec![Name::new("memory.read")]);
    propose_only.bound.propose_only = true;
    let saved_prop = lab.save_definition(None, None, propose_only, place_p);
    let err_prop = assert_failed_without_profile(
        &lab.run_resident(
            Some(&lab.owner_door),
            &[
                "admit",
                &admit_ref_json(place_p, saved_prop.made.definition, 1),
            ],
        ),
        1,
    );
    assert!(err_prop.contains("not_built"), "{err_prop}");

    let empty_verbs = sample_definition("Empty Verbs", None, &[], vec![]);
    let saved_empty = lab.save_definition(None, None, empty_verbs, place_p);
    let err_empty = assert_failed_without_profile(
        &lab.run_resident(
            Some(&lab.owner_door),
            &[
                "admit",
                &admit_ref_json(place_p, saved_empty.made.definition, 1),
            ],
        ),
        1,
    );
    assert!(err_empty.contains("empty_give"), "{err_empty}");

    let retired_def = sample_definition("Retired Def", None, &[], vec![Name::new("memory.read")]);
    let saved_retired = lab.save_definition(None, None, retired_def, place_p);
    lab.owner_json(
        adef_verbs::RETIRE.as_str(),
        serde_json::to_value(SwitchArgs {
            definition: saved_retired.made.definition,
        })
        .unwrap(),
        place_p,
    );
    let err_retired = assert_failed_without_profile(
        &lab.run_resident(
            Some(&lab.owner_door),
            &[
                "admit",
                &admit_ref_json(place_p, saved_retired.made.definition, 1),
            ],
        ),
        1,
    );
    assert!(err_retired.contains("retired"), "{err_retired}");

    // Missing ONEIRON_DOOR -> exit 2; seats door -> refused as not the Owner's side (exit 1).
    let no_door_err = assert_failed_without_profile(
        &lab.run_resident(None, &["show", sub_agent, &sub_p_json]),
        2,
    );
    assert!(no_door_err.contains("host.no_door"), "{no_door_err}");

    let seats_err = assert_failed_without_profile(
        &lab.run_resident(Some(&lab.seats_door), &["show", sub_agent, &sub_p_json]),
        1,
    );
    assert!(
        seats_err.contains("door_not_the_owners_side"),
        "{seats_err}"
    );

    // `show` rejects a made_from entry whose made_as is Run (not Resident).
    let run_proxy = DoorProxy::start(
        lab.owner_door.clone(),
        lab.machine.folder().join("run-not-resident.door"),
        Box::new(|req, _| {
            if req.pointer("/params/verb").and_then(Value::as_str) == Some("agentdef.made_from") {
                ProxyAction::ForwardAndMutate(Box::new(|_, reply| {
                    let raw_hex = reply["result"]["output_raw"].as_str().unwrap();
                    let bytes = hex::decode_vec_any_case(raw_hex).unwrap();
                    let mut entries: Vec<MadeSeen> = postcard::from_bytes(&bytes).unwrap();
                    for e in &mut entries {
                        e.made_as = MadeAs::Run;
                    }
                    reply["result"]["output"] = serde_json::to_value(&entries).unwrap();
                    reply["result"]["output_raw"] =
                        json!(hex::encode(&postcard::to_allocvec(&entries).unwrap()));
                }))
            } else {
                ProxyAction::Forward
            }
        }),
    );
    assert_failed_without_profile(
        &lab.run_resident(Some(&run_proxy.path), &["show", sub_agent, &sub_p_json]),
        1,
    );
}
