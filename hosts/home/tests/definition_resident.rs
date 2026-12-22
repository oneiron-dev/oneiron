//! Tests for `oneiron resident admit REF` and `oneiron resident show PERSON PLACE_JSON`.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{GrantId, GrantKind, Holder, Reach};
use core_pack_api::decls::people::PersonId;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use host_home as _;
use host_node::door::{self, OwnKey};
use pack_agent_definitions::forms::{
    Bound, Definition, MadeAs, MadeSeen, SaveArgs, Saved, SwitchArgs,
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
