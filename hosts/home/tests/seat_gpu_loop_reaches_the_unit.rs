//! End-to-end proofs for `seat-gpu-loop-reaches-the-unit`: a bounded job flows through one
//! enrolled home's real doors, disposable seats, normal `gpu.loop.place` / `gpu.loop.serve`
//! loops, issuer metering, local-scope host adapter, and `host-job-unit` control without real
//! hardware, network, or external accounts.

use core_gate::core_body::part_a::scope as core_scope;
use core_gate::core_body::part_b::line::{LineArgs, LineSeen};
use core_gate::meter::Stage as MeterStage;
use core_gate::tick::TickBudget;
use core_gate::types::Times;
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::decls::setting::{SettingPlace, SlotValue, Value as SettingValue};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::{ContentHash, FormWalker, WorkTry};
use host_job_unit::{Backend, Cause, End as UnitEnd, Error as UnitError, Observation, Plan};
use host_node::outside::local_scope::{self, LocalScope, UNIT, UnitSpec};
use host_node::program::Linked;
use host_node::{Host, Opening, door};
use pack_budget_presets::policy::{
    Change as PolicyChange, Class as PolicyClass, Kind as PolicyKind, Limit as PolicyLimit,
    LineKey, Scope as PolicyScope,
};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{keys as gpu_keys, verbs as gpu_verbs, words as gpu_words};
use pack_notes::forms as note_forms;
use pack_tasks::forms as task_forms;
use proofs_host::{Machine, output_of};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const WORKER_ACCOUNT: &str = "worker-acct";

fn test_id(label: &str) -> Id {
    Id::of(Purpose::new("test.seat_gpu_loop"), &[label.as_bytes()])
}

fn make_protected_dir(path: &Path) {
    fs::create_dir_all(path).expect("create protected dir");
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).expect("chmod 0700");
}

/// Deterministic test backend standing in for systemd while exercising the real `JobControl`,
/// `Journal`, `LocalScopePort`, issuer metering, and `gpu.loop.place`/`gpu.loop.serve` loops.
#[derive(Default)]
struct ControlledBackend {
    events: Mutex<Vec<(Id, &'static str)>>,
    plans: Mutex<BTreeMap<Id, Vec<Plan>>>,
    observations: Mutex<BTreeMap<Id, Observation>>,
    stops: Mutex<Vec<Id>>,
}

impl ControlledBackend {
    fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn exec_count(&self, key: Id) -> usize {
        self.plans
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .map_or(0, Vec::len)
    }

    fn total_execs(&self) -> usize {
        self.plans
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .map(Vec::len)
            .sum()
    }

    fn last_plan(&self, key: Id) -> Option<Plan> {
        self.plans
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .and_then(|v| v.last())
            .cloned()
    }

    fn events_for(&self, key: Id) -> Vec<&'static str> {
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|(k, _)| *k == key)
            .map(|(_, ev)| *ev)
            .collect()
    }

    fn stop_count(&self, key: Id) -> usize {
        self.stops
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|k| **k == key)
            .count()
    }

    fn finish_exited(&self, key: Id, measured_ms: u64) -> UnitEnd {
        let plan = self
            .last_plan(key)
            .expect("unit must have executed before finishing");
        let empty = Moment(plan.start.0.saturating_add(measured_ms));
        let end = UnitEnd {
            key,
            unit: plan.unit.clone(),
            cause: Cause::Exited,
            exit: Some(0),
            start: plan.start,
            empty,
            release: Id::of(
                Purpose::new("test.unit.release"),
                &[key.as_bytes(), &empty.0.to_be_bytes()],
            ),
        };
        self.observations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, Observation::Empty(end.clone()));
        end
    }

    fn finish_stopped(&self, key: Id, measured_ms: u64) -> UnitEnd {
        let plan = self
            .last_plan(key)
            .expect("unit must have executed before stopping");
        let empty = Moment(plan.start.0.saturating_add(measured_ms));
        let end = UnitEnd {
            key,
            unit: plan.unit.clone(),
            cause: Cause::Stopped,
            exit: None,
            start: plan.start,
            empty,
            release: Id::of(
                Purpose::new("test.unit.stopped"),
                &[key.as_bytes(), &empty.0.to_be_bytes()],
            ),
        };
        self.observations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, Observation::Empty(end.clone()));
        end
    }
}

impl Backend for ControlledBackend {
    fn isolate(&self, plan: &Plan) -> Result<(), UnitError> {
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((plan.request.key, "isolate"));
        Ok(())
    }

    fn arm(&self, plan: &Plan, _journal: &Path) -> Result<(), UnitError> {
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((plan.request.key, "arm"));
        Ok(())
    }

    fn exec(&self, plan: &Plan) -> Result<(), UnitError> {
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((plan.request.key, "exec"));
        self.plans
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(plan.request.key)
            .or_default()
            .push(plan.clone());
        self.observations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(plan.request.key)
            .or_insert(Observation::Live);
        Ok(())
    }

    fn observe(&self, plan: &Plan) -> Result<Observation, UnitError> {
        Ok(self
            .observations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&plan.request.key)
            .cloned()
            .unwrap_or(Observation::Live))
    }

    fn stop(&self, plan: &Plan) -> Result<(), UnitError> {
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((plan.request.key, "stop"));
        self.stops
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(plan.request.key);
        Ok(())
    }
}

fn budget_forms(_: &mut host_node::forms::Forms) {}

fn linked_home_packs() -> Linked {
    let mut home = Linked::default()
        .pack(
            pack_talk::declaration(),
            pack_talk::body(),
            pack_talk::forms,
        )
        .pack(
            pack_notes::declaration(),
            pack_notes::body(),
            pack_notes::forms,
        )
        .pack(
            pack_tasks::declaration(),
            pack_tasks::body(),
            pack_tasks::forms,
        )
        .pack(
            pack_budget_presets::declaration(),
            pack_budget_presets::BudgetBody::new(),
            budget_forms,
        )
        .pack(
            pack_gpu_jobs::declaration(),
            pack_gpu_jobs::body(),
            pack_gpu_jobs::forms,
        )
        .pack(
            pack_linux_scope::declaration(),
            pack_linux_scope::body(),
            pack_linux_scope::forms,
        );
    home.forms.push(|forms| {
        pack_budget_presets::forms(forms);
        forms.form::<WorkTry>(pack_budget_presets::forms::names::TELL_ARGS);
    });
    home
}

struct Seat {
    person: Id,
    holder: Value,
    key: door::OwnKey,
}

impl Seat {
    fn call_raw(&self, seats_sock: &Path, place: Place, verb: &str, args: Value) -> Value {
        let req = json!({"verb": verb, "place": place, "args": args});
        let (reply, _) = door::call_as(seats_sock, &self.key, &req.to_string()).unwrap();
        reply
    }

    fn done<T: DeserializeOwned>(
        &self,
        seats_sock: &Path,
        place: Place,
        verb: &str,
        args: Value,
    ) -> T {
        let mut reply = self.call_raw(seats_sock, place, verb, args);
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        assert_eq!(
            reply["result"]["receipt"]["actor"], self.holder,
            "{verb}: {reply}"
        );
        serde_json::from_value(reply["result"]["output"].take()).expect("typed seat output")
    }

    fn refused(&self, seats_sock: &Path, place: Place, verb: &str, args: Value) -> String {
        let reply = self.call_raw(seats_sock, place, verb, args);
        reply["error"]["data"]["word"]
            .as_str()
            .unwrap_or_else(|| panic!("expected refusal for {verb}, got {reply}"))
            .to_owned()
    }
}

struct DoorClient<'a> {
    owner: &'a Path,
    seats: &'a Path,
    machine: &'a Machine,
}

impl<'a> DoorClient<'a> {
    fn ask(&self, method: &str, params: Value) -> Value {
        door::ask(self.owner, method, &params).unwrap()
    }

    fn owner_call(&self, verb: &str, place: Option<Place>, args: Value) -> Value {
        let mut params = json!({"verb": verb, "args": args});
        if let Some(p) = place {
            params["place"] = json!(p);
        }
        self.ask("call", params)
    }

    fn owner_done<T: DeserializeOwned>(&self, verb: &str, place: Option<Place>, args: Value) -> T {
        let mut reply = self.owner_call(verb, place, args.clone());
        if reply["result"]["answer"] == "held" {
            self.approve_all_open_asks();
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(
                    start.elapsed() < Duration::from_secs(15),
                    "held {verb}: {reply}"
                );
                self.machine.later(50);
                thread::sleep(Duration::from_millis(15));
                reply = self.owner_call(verb, place, args.clone());
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        serde_json::from_value(reply["result"]["output"].take()).expect("typed owner output")
    }

    fn owner_refused(&self, verb: &str, place: Option<Place>, args: Value) -> String {
        let reply = self.owner_call(verb, place, args);
        reply["error"]["data"]["word"]
            .as_str()
            .unwrap_or_else(|| panic!("expected refusal for {verb}, got {reply}"))
            .to_owned()
    }

    fn approve_all_open_asks(&self) {
        let reply = self.owner_call("checkin.open_asks", None, Value::Null);
        assert_eq!(reply["result"]["answer"], "done", "open_asks: {reply}");
        for ask in reply["result"]["output"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            let ans = self.owner_call(
                "checkin.answer",
                None,
                json!({
                    "ask": ask["ask"],
                    "effect": ask["effect"],
                    "reply": "ApproveOnce",
                    "proof": "ConfirmByHand",
                }),
            );
            assert_eq!(ans["result"]["answer"], "done", "checkin.answer: {ans}");
        }
    }

    fn install_pack(&self, pack_name: &str) {
        let linked = self.ask("linked", json!({}));
        let packs = linked["result"]["packs"].as_array().unwrap();
        let decl_hex = packs
            .iter()
            .find(|p| p["name"] == pack_name)
            .and_then(|p| p["declaration_raw"].as_str())
            .unwrap_or_else(|| panic!("pack {pack_name} not linked"));
        let mut reply = self.ask(
            "call",
            json!({
                "verb": "pack.install",
                "args_raw": decl_hex,
                "call": format!("install-{pack_name}"),
            }),
        );
        if reply["result"]["answer"] == "held" {
            self.approve_all_open_asks();
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(
                    start.elapsed() < Duration::from_secs(15),
                    "install {pack_name}: {reply}"
                );
                self.machine.later(50);
                thread::sleep(Duration::from_millis(15));
                reply = self.ask(
                    "call",
                    json!({
                        "verb": "pack.install",
                        "args_raw": decl_hex,
                        "call": format!("install-{pack_name}"),
                    }),
                );
            }
        }
        assert_eq!(
            reply["result"]["answer"], "done",
            "pack.install {pack_name}: {reply}"
        );
    }

    fn enrol_seat(&self, label: &str, key_dir: &Path) -> Seat {
        let invited: Value = self.owner_done(
            "people.invite",
            None,
            json!({
                "kind": "Agent",
                "label": label,
                "lasts": 86_400_000,
                "by_link": false,
                "asks_account": false,
            }),
        );
        let person_val = invited["person"].clone();
        let person: Id = serde_json::from_value(person_val.clone()).unwrap();
        let _: Value = self.owner_done(
            "people.accept",
            None,
            json!({"invitation": invited["invitation"]}),
        );
        let status = self.ask("status", json!({}));
        let _: Value = self.owner_done(
            "machine.name_agent",
            None,
            json!({
                "agent": person_val,
                "machine": status["result"]["machine"],
                "moved_from": null,
            }),
        );
        let key = door::OwnKey::make(&key_dir.join(format!("key-{label}"))).unwrap();
        let enrol_args = key.enrol_args(
            serde_json::from_value(status["result"]["vault"].clone()).unwrap(),
            serde_json::from_value(person_val.clone()).unwrap(),
        );
        let call_name = format!("enrol-{label}");
        let mut reply = self.ask(
            "call",
            json!({"verb": "people.enrol_key", "args": enrol_args, "call": call_name}),
        );
        if reply["result"]["answer"] == "held" {
            self.approve_all_open_asks();
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(
                    start.elapsed() < Duration::from_secs(15),
                    "enrol {label}: {reply}"
                );
                self.machine.later(50);
                thread::sleep(Duration::from_millis(15));
                reply = self.ask(
                    "call",
                    json!({"verb": "people.enrol_key", "args": enrol_args, "call": call_name}),
                );
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "enrol {label}: {reply}");
        Seat {
            person,
            holder: json!({"kind": "Person", "id": person_val}),
            key,
        }
    }

    fn set_setting(&self, key: Name, place: SettingPlace, value: SettingValue) {
        let slot = SlotValue { key, place, value };
        let _: Value = self.owner_done("setting.set", None, json!(slot));
    }

    fn give_grant(
        &self,
        holder: Value,
        powers_list: &[Name],
        reach: Value,
        line_maxima: BTreeMap<Id, u64>,
    ) -> Id {
        let maxima: serde_json::Map<String, Value> = line_maxima
            .into_iter()
            .map(|(k, v)| (k.to_hex(), json!(v)))
            .collect();
        let args = json!({
            "holder": holder,
            "role": null,
            "powers": powers_list,
            "reach": reach,
            "kind": "Ordinary",
            "line_maxima": Value::Object(maxima),
            "widens": null,
        });
        let call_name = format!("give-{}", test_id(&args.to_string()).to_hex());
        let mut reply = self.ask(
            "call",
            json!({"verb": "grant.give", "args": args, "call": call_name}),
        );
        if reply["result"]["answer"] == "held" {
            self.approve_all_open_asks();
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(
                    start.elapsed() < Duration::from_secs(15),
                    "grant.give: {reply}"
                );
                self.machine.later(50);
                thread::sleep(Duration::from_millis(15));
                reply = self.ask(
                    "call",
                    json!({"verb": "grant.give", "args": args, "call": call_name}),
                );
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "grant.give: {reply}");
        let shown: Value = self.owner_done("grant.show", None, Value::Null);
        shown["grants"]
            .as_array()
            .unwrap()
            .iter()
            .rev()
            .find(|pair| pair[0]["holder"] == holder && pair[1] == "Standing")
            .map(|pair| serde_json::from_value(pair[0]["id"].clone()).unwrap())
            .expect("newly granted id present in grant.show")
    }

    fn read_line(&self, line: LineId) -> LineSeen {
        self.owner_done("line.read", None, json!(LineArgs { line }))
    }

    fn wake_pause_note(&self, place: Place, title: &str) {
        let args = note_forms::CreateArgs {
            kind: "observation".into(),
            title: title.into(),
            text: format!("wake control decision: {title}"),
            tags: vec!["wake-pause".into()],
            about: vec![],
            overrides: Default::default(),
            source: Source::UserStated,
            written_from: vec![],
            origin: None,
        };
        let _: Value = self.owner_done("notes.create", Some(place), json!(args));
    }

    fn post_limits(&self, place: Place, source: &str, revision: u64, limits: Vec<PolicyLimit>) {
        let change = PolicyChange {
            source: source.into(),
            place,
            revision,
            replaces: None,
            words: format!("Signed local scope policy revision {revision}"),
            spoken_at: Moment(self.machine.now()),
            limits,
        };
        let _: Value = self.owner_done(
            pack_budget_presets::verbs::LIMITS_CHANGE.as_str(),
            Some(place),
            json!(change),
        );
    }

    fn step_loops(&self, rounds: usize, advance_ms: u64) {
        for _ in 0..rounds {
            self.machine.later(advance_ms);
            let _ = self.ask("status", json!({}));
            thread::sleep(Duration::from_millis(65));
        }
    }
}

struct MirrorFixture {
    mirror: PathBuf,
    state: PathBuf,
    scratch: PathBuf,
    entry_rel: String,
    entry_hash: ContentHash,
    input_rel: String,
    input_hash: ContentHash,
    input_file_hash: [u8; 32],
}

impl MirrorFixture {
    fn create(base: &Path) -> Self {
        let mirror = base.join("mirror");
        let state = base.join("state");
        let scratch = base.join("scratch");
        fs::create_dir_all(mirror.join("bin")).unwrap();
        fs::create_dir_all(mirror.join("data")).unwrap();
        make_protected_dir(&state);
        make_protected_dir(&scratch);

        let entry_bytes = b"#!/bin/sh\necho bounded-local-job\n";
        let input_bytes = b"pinned-local-input-bytes";
        fs::write(mirror.join("bin/run"), entry_bytes).unwrap();
        fs::write(mirror.join("data/in.bin"), input_bytes).unwrap();

        Self {
            mirror,
            state,
            scratch,
            entry_rel: "bin/run".into(),
            entry_hash: ContentHash::of(entry_bytes),
            input_rel: "data/in.bin".into(),
            input_hash: ContentHash::of(input_bytes),
            input_file_hash: file_hash(input_bytes),
        }
    }

    fn unit_spec(&self, grace_ms: u64) -> UnitSpec {
        UnitSpec {
            entry: self.entry_rel.clone(),
            pin: self.entry_hash,
            inputs: vec![(self.input_rel.clone(), self.input_hash)],
            tasks: 16,
            grace_ms,
        }
    }

    fn workload_pin(&self, grace_ms: u64) -> WorkloadPin {
        let spec = self.unit_spec(grace_ms);
        WorkloadPin {
            scope_form: UNIT,
            spec: postcard::to_allocvec(&spec).unwrap(),
            args: vec![
                self.entry_rel.clone(),
                "local-unit".into(),
                "1".into(),
                "exact".into(),
                self.input_rel.clone(),
                hex::encode(&self.input_file_hash),
            ],
            outputs: vec!["out/result.txt".into()],
            network: NETWORK_NONE,
            require: vec![],
            request: Request {
                threads: 2,
                memory_mib: 64,
                disk_mib: 128,
                devices: vec![],
                tools: vec![],
                whole_machine: false,
            },
            retry_safe: false,
            resumable: false,
        }
    }
}

struct HomeEnv {
    machine: Machine,
    fixture: MirrorFixture,
    backend: Arc<ControlledBackend>,
    place: Place,
    owner_sock: PathBuf,
    seats_sock: PathBuf,
    machine_id: Id,
    owner_person: Id,
    room: Id,
    line: LineId,
    alice: Seat,
    bob: Seat,
    carrier: Seat,
    alice_grant: Id,
    bob_grant: Id,
}

impl HomeEnv {
    fn build_opening(&self, scope: Option<LocalScope>) -> Opening {
        let mut opening = self.machine.opening();
        let packs = linked_home_packs();
        opening.compiled = packs.compiled;
        opening.bodies = packs.bodies;
        opening.forms = packs.forms;
        if let Some(s) = scope {
            local_scope::install(&mut opening, s, self.backend.clone())
                .expect("local_scope::install succeeds");
        }
        opening
    }

    fn scope(&self) -> LocalScope {
        LocalScope {
            machine: self.machine_id,
            place: self.place,
            room: self.room,
            lead: self.alice.person,
            mirror: self.fixture.mirror.clone(),
            state: self.fixture.state.clone(),
            scratch: self.fixture.scratch.clone(),
            account: WORKER_ACCOUNT.into(),
            line: self.line.0,
            unit: Name::new("second"),
        }
    }

    /// Creates a fresh enrolled home:
    /// 1. Proves `Host::open` with `local_scope::install` succeeds on a fresh vault BEFORE
    ///    `line.open` or `scope.make_room` (Attempt 4 rule).
    /// 2. Installs `talk`, `notes`, `tasks`, `budget`, `gpu`, `linux-scope`.
    /// 3. Enrols `alice` (lead), `bob` (second orderer), and `carrier`, builds the room, K1 wake
    ///    clock + `resumed` note, home ComputeSeconds Line (`second`) + `line.cap`, and Grants.
    fn setup(enable_execution: bool, line_cap: u64, grant_line_to_orderers: bool) -> Self {
        let machine = Machine::new();
        machine.at(10_000);
        let fixture = MirrorFixture::create(machine.folder());
        let backend = ControlledBackend::new();
        let place = Place::whole_world(test_id("world-home"));
        let owner_sock = machine.folder().join("owner.door");
        let seats_sock = machine.folder().join("seats.door");

        // First open BEFORE line.open / scope.make_room (Attempt 4 fresh-vault requirement):
        // obtain the real machine id from an initial open, then verify fresh-vault open with
        // `local_scope::install` while neither `line` nor `room` exists yet.
        let (machine_id, owner_person) = {
            let mut opening = machine.opening();
            let packs = linked_home_packs();
            opening.compiled = packs.compiled;
            opening.bodies = packs.bodies;
            opening.forms = packs.forms;
            let host = proofs_host::open(opening);
            let m = host.gate().machine();
            let p = host.gate().first_person().expect("first person").0;
            host.close();
            (m, p)
        };

        let fresh_scope = LocalScope {
            machine: machine_id,
            place,
            room: test_id("absent-room-before-setup"),
            lead: test_id("absent-lead-before-setup"),
            mirror: fixture.mirror.clone(),
            state: fixture.state.clone(),
            scratch: fixture.scratch.clone(),
            account: WORKER_ACCOUNT.into(),
            line: test_id("absent-line-before-setup"),
            unit: Name::new("second"),
        };
        let mut opening = machine.opening();
        let packs = linked_home_packs();
        opening.compiled = packs.compiled;
        opening.bodies = packs.bodies;
        opening.forms = packs.forms;
        local_scope::install(&mut opening, fresh_scope, backend.clone())
            .expect("install succeeds on fresh vault");
        let mut host = proofs_host::open(opening);

        let (room, line, alice, bob, carrier, alice_grant, bob_grant) =
            run_serving(&mut host, &owner_sock, &seats_sock, &machine, |door| {
                for pack in ["talk", "notes", "tasks", "budget", "gpu", "linux-scope"] {
                    door.install_pack(pack);
                }
                // Direct calls to `linux-scope` verbs must be refused with `gate.no_such_verb`.
                assert_eq!(
                    door.owner_refused("linux-scope.scope.launch", Some(place), Value::Null),
                    "gate.no_such_verb"
                );
                assert_eq!(
                    door.owner_refused("linux-scope.launch", Some(place), Value::Null),
                    "gate.no_such_verb"
                );

                // Allow reversible work without manual check-in prompts in automated loop runs.
                let _: Value = door.owner_done(
                    "checkin.write_mode_row",
                    None,
                    json!({
                        "Put": {
                            "id": test_id("mode-reversible-work"),
                            "about": {"Class": "checkin.class.reversible_work"},
                            "at": "Vault",
                            "whom": "Everyone",
                            "mode": "NeverAsk",
                            "author": {"PolicyHolder": owner_person},
                        }
                    }),
                );

                // Fast loop cadences for deterministic test execution.
                let fast_every = core_pack_api::decls::schedule::Trigger::Every {
                    period_ms: 50,
                    first: None,
                }
                .to_value();
                door.set_setting(
                    gpu_keys::LOOP_PLACE_EVERY,
                    SettingPlace::Vault,
                    fast_every.clone(),
                );
                door.set_setting(gpu_keys::LOOP_SERVE_EVERY, SettingPlace::Vault, fast_every);

                let alice = door.enrol_seat("alice", machine.folder());
                let bob = door.enrol_seat("bob", machine.folder());
                let carrier = door.enrol_seat("carrier", machine.folder());

                let room: Id = door.owner_done("scope.make_room", Some(place), Value::Null);
                for who in [alice.person, bob.person, carrier.person] {
                    let add = core_scope::RoomAdd {
                        room,
                        who,
                        history: core_scope::History::Full,
                        role: None,
                    };
                    let _: Value = door.owner_done("scope.add_to_room", Some(place), json!(add));
                }

                // Register note kind `observation` if needed (pack-notes registers built-in kinds,
                // or ensure `notes.create` succeeds).
                let wake_map = SettingValue::Map(BTreeMap::from([(
                    place.world.to_hex(),
                    SettingValue::Map(BTreeMap::from([
                        ("gap_s".into(), SettingValue::Int(1)),
                        ("per_hour".into(), SettingValue::Int(60)),
                        ("deadline_s".into(), SettingValue::Int(300)),
                    ])),
                )]));
                door.set_setting(Name::new("talk.wake.clock"), SettingPlace::Vault, wake_map);
                door.wake_pause_note(place, "resumed");

                let line: LineId = door.owner_done(
                    "line.open",
                    None,
                    json!(LineSpec {
                        payer: owner_person,
                        unit: Unit {
                            class: UnitClass::ComputeSeconds,
                            name: Name::new("second"),
                        },
                        place,
                        issuer: None,
                    }),
                );
                door.set_setting(
                    Name::new("line.cap"),
                    SettingPlace::Item(line.0),
                    SettingValue::Int(line_cap as i64),
                );

                // Grant `gpu` pack the intake read powers at `place`.
                let gpu_pack = pack_holder(&pack_gpu_jobs::PACK);
                door.give_grant(
                    json!(gpu_pack),
                    &[
                        pack_tasks::verbs::GET,
                        pack_tasks::verbs::BRIEF,
                        powers::READ,
                    ],
                    json!({"At": place}),
                    BTreeMap::new(),
                );

                // Grant orderers (`alice`, `bob`) and `carrier` their exact intake & read powers.
                let lead_powers = [
                    powers::READ,
                    pack_tasks::verbs::GET,
                    pack_tasks::verbs::BRIEF,
                    pack_tasks::verbs::DISPATCH,
                    pack_notes::verbs::CREATE,
                    gpu_verbs::WORKLOAD_PIN,
                    gpu_verbs::ORDER_AUTHORIZE,
                    gpu_verbs::ORDER_READ,
                    gpu_verbs::ORDER_BY_KEY,
                    gpu_verbs::ORDER_BOUND,
                    gpu_verbs::ORDER_CANCEL,
                ];
                let mut maxima = BTreeMap::new();
                if grant_line_to_orderers {
                    maxima.insert(line.0, line_cap);
                }
                let alice_grant = door.give_grant(
                    alice.holder.clone(),
                    &lead_powers,
                    json!({"At": place}),
                    maxima.clone(),
                );
                let bob_grant = door.give_grant(
                    bob.holder.clone(),
                    &lead_powers,
                    json!({"At": place}),
                    maxima,
                );

                let carrier_powers = [
                    powers::READ,
                    pack_tasks::verbs::GET,
                    pack_tasks::verbs::BRIEF,
                    gpu_verbs::ORDER_PLACE_BOUND,
                    gpu_verbs::ORDER_BOUND,
                ];
                door.give_grant(
                    carrier.holder.clone(),
                    &carrier_powers,
                    json!({"At": place}),
                    BTreeMap::new(),
                );

                if enable_execution {
                    door.set_setting(
                        gpu_keys::SCOPE_FILLED_BY,
                        SettingPlace::Machine(machine_id),
                        SettingValue::Text("linux-scope".into()),
                    );
                    door.set_setting(
                        gpu_keys::MACHINE_EXECUTION,
                        SettingPlace::Machine(machine_id),
                        SettingValue::Name(Name::new("on")),
                    );
                }

                (room, line, alice, bob, carrier, alice_grant, bob_grant)
            });
        host.close();

        Self {
            machine,
            fixture,
            backend,
            place,
            owner_sock,
            seats_sock,
            machine_id,
            owner_person,
            room,
            line,
            alice,
            bob,
            carrier,
            alice_grant,
            bob_grant,
        }
    }

    fn open_bound(&self) -> Host {
        proofs_host::open(self.build_opening(Some(self.scope())))
    }

    fn authority_limit(&self, person: Option<Id>, cap: u64) -> PolicyLimit {
        PolicyLimit {
            scope: PolicyScope {
                line: LineKey {
                    provider: "linux-scope".into(),
                    payer: self.owner_person,
                    class: PolicyClass::ComputeSeconds,
                    unit: Name::new("second"),
                },
                place: self.place,
                account: None,
                person,
                tree: None,
                project: None,
                purpose: None,
            },
            aliases: vec![],
            owner: self.owner_person,
            kind: PolicyKind::Authority,
            from: Moment(0),
            until: Moment(1_000_000_000),
            zone: "UTC".into(),
            windows: vec![],
            cap,
            max_price: None,
            slots: None,
            permission: test_id("limit-permission"),
        }
    }

    /// Submits one full H2 bound order (task dispatch + lead request note + pinned UNIT workload
    /// + lead `gpu.order.authorize` + carrier `gpu.order.place_bound`). Returns `(order_id,
    /// caller_key, attempt_0_key)`.
    fn submit_bound_order(
        &self,
        door: &DoorClient<'_>,
        lead: &Seat,
        lead_grant: Id,
        tag: &str,
        cutoff_ms: u64,
        grace_ms: u64,
    ) -> (Id, CallerKey, Id) {
        let title = format!("Bound job {tag}");
        let mut create = task_forms::CreateArgs::line(&title);
        create.brief.objective = format!("Run local bounded job {tag}");
        let created_task: task_forms::Created = door.owner_done(
            pack_tasks::verbs::CREATE.as_str(),
            Some(self.place),
            json!(create),
        );

        let _: Value = lead.done(
            door.seats,
            self.place,
            pack_tasks::verbs::DISPATCH.as_str(),
            json!(task_forms::DispatchArgs {
                gives: vec![task_forms::AssignArgs {
                    task: created_task.task,
                    to: self.carrier.person,
                }],
            }),
        );

        let query = task_forms::DispatchQuery {
            task: created_task.task,
            dispatch_view: true,
        };
        let raw_query = hex::encode(&postcard::to_allocvec(&query).unwrap());
        let get_req = json!({
            "verb": pack_tasks::verbs::GET.as_str(),
            "place": self.place,
            "args_raw": raw_query,
        });
        let (get_reply, _) = door::call_as(door.seats, &lead.key, &get_req.to_string()).unwrap();
        assert_eq!(
            get_reply["result"]["answer"], "done",
            "tasks.get: {get_reply}"
        );
        let raw_get = hex::decode_vec(get_reply["result"]["output_raw"].as_str().unwrap()).unwrap();
        let (prefix, len_bytes) = raw_get.split_last_chunk::<4>().unwrap();
        let (_, tail) = prefix.split_at(prefix.len() - u32::from_le_bytes(*len_bytes) as usize);
        let assignment: DispatchSeen = postcard::from_bytes::<Option<DispatchSeen>>(tail)
            .unwrap()
            .expect("dispatch view present");

        let ticket_id = test_id(&format!("ticket-{tag}"));
        let note_text = format!("ticket:{}", ticket_id.to_hex());
        let note_created: note_forms::Created = lead.done(
            door.seats,
            self.place,
            pack_notes::verbs::CREATE.as_str(),
            json!(note_forms::CreateArgs {
                kind: "observation".into(),
                title: format!("request job: ticket:{}", ticket_id.to_hex()),
                text: note_text,
                tags: vec!["request".into(), "request-job".into()],
                about: vec![],
                overrides: Default::default(),
                source: Source::Generated,
                written_from: vec![],
                origin: None,
            }),
        );

        let pin = self.fixture.workload_pin(grace_ms);
        let workload: WorkloadRef = lead.done(
            door.seats,
            self.place,
            gpu_verbs::WORKLOAD_PIN.as_str(),
            json!(pin),
        );

        let place_args = PlaceArgs {
            workload: workload.workload,
            request: None,
            cutoff_ms: Some(cutoff_ms),
            limits: Limits {
                machines: vec![self.machine_id],
                ..Limits::default()
            },
            wishes: Wishes::default(),
            class: OrderClass::Normal,
            wait: Wait::Until(Moment(
                self.machine
                    .now()
                    .saturating_add(cutoff_ms)
                    .saturating_add(60_000),
            )),
            retry_on: vec![],
            rent_from: None,
            after: None,
            output_to: Some(note_created.note),
        };

        let ticket = JobTicket {
            ticket: ticket_id,
            target: ReturnPath {
                place: self.place,
                lead: lead.person,
                carrier: self.carrier.person,
                room: self.room,
                request: note_created.note,
                task: assignment.task,
                dispatch: assignment.given,
                attempt: assignment.attempt,
                grant: lead_grant,
            },
            assignment,
            need: format!("Bounded job {tag}"),
            prompt: format!("run-{tag}"),
            difficulty: Difficulty::Easy,
            deliverable: "out/result.txt".into(),
            budget: cutoff_ms.div_ceil(1_000),
            unit: "second".into(),
            deadline: Moment(
                self.machine
                    .now()
                    .saturating_add(cutoff_ms)
                    .saturating_add(120_000),
            ),
            entry: self.fixture.entry_rel.clone(),
            inputs: vec![(self.fixture.input_rel.clone(), self.fixture.input_file_hash)],
            model: "local-unit".into(),
            revision: "1".into(),
            rule: "exact".into(),
            verdict_file: "out/result.txt".into(),
            recipient: lead.person,
            order: place_args,
        };

        let authorized_ticket: Id = lead.done(
            door.seats,
            self.place,
            gpu_verbs::ORDER_AUTHORIZE.as_str(),
            json!(ticket),
        );
        assert_eq!(authorized_ticket, ticket_id);

        let redeemed: OrderOutcome = self.carrier.done(
            door.seats,
            self.place,
            gpu_verbs::ORDER_PLACE_BOUND.as_str(),
            json!(Redemption {
                ticket: ticket_id,
                request: note_created.note,
                expected: None,
            }),
        );
        let authorized_order = redeemed.order;

        let caller_key = note_created.note.to_stored().to_vec();
        let attempt_key = Id::of(
            pack_gpu_jobs::purposes::ATTEMPT_KEY,
            &[authorized_order.as_bytes(), &1u16.to_be_bytes()],
        );
        (authorized_order, caller_key, attempt_key)
    }

    fn read_order_as_lead(
        &self,
        door: &DoorClient<'_>,
        lead: &Seat,
        caller_key: &CallerKey,
    ) -> OrderSeen {
        let found: OrderFound = lead.done(
            door.seats,
            self.place,
            gpu_verbs::ORDER_BY_KEY.as_str(),
            json!(caller_key),
        );
        let order = found.expect("lead finds order by caller key").order;
        lead.done(
            door.seats,
            self.place,
            gpu_verbs::ORDER_READ.as_str(),
            json!(OrderRef { order }),
        )
    }

    fn read_bound_as_lead(&self, door: &DoorClient<'_>, lead: &Seat, order: Id) -> BoundOrder {
        lead.done(
            door.seats,
            self.place,
            gpu_verbs::ORDER_BOUND.as_str(),
            json!(OrderRef { order }),
        )
    }

    fn read_order_as_owner(&self, door: &DoorClient<'_>, order: Id) -> OrderSeen {
        let listed: Vec<OrderListed> = door.owner_done(
            gpu_verbs::ORDER_LIST.as_str(),
            Some(self.place),
            Value::Null,
        );
        assert!(
            listed.iter().any(|o| o.order == order),
            "owner lists order {order:?}"
        );
        door.owner_done(
            gpu_verbs::ORDER_READ.as_str(),
            Some(self.place),
            json!(OrderRef { order }),
        )
    }
}

fn run_serving<T>(
    host: &mut Host,
    owner_sock: &Path,
    seats_sock: &Path,
    machine: &Machine,
    f: impl FnOnce(&DoorClient<'_>) -> T,
) -> T {
    let _ = fs::remove_file(owner_sock);
    let _ = fs::remove_file(seats_sock);
    thread::scope(|scope| {
        let server = scope.spawn(|| {
            host.serve_with_seats(owner_sock, Some(seats_sock))
                .expect("serve_with_seats exits cleanly");
        });
        let start = Instant::now();
        while UnixStream::connect(owner_sock).is_err() || UnixStream::connect(seats_sock).is_err() {
            assert!(
                !server.is_finished(),
                "host server exited before binding sockets"
            );
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "timeout binding sockets"
            );
            thread::sleep(Duration::from_millis(10));
        }
        let client = DoorClient {
            owner: owner_sock,
            seats: seats_sock,
            machine,
        };
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&client)));
        let stop_res = door::ask(owner_sock, "stop", &json!({}));
        if let Ok(reply) = stop_res {
            assert_eq!(reply["result"]["stopping"], true, "stop reply: {reply}");
        }
        server.join().expect("server thread joined cleanly");
        match out {
            Ok(v) => v,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    })
}

fn now_times(machine: &Machine) -> Times {
    let m = Moment(machine.now());
    Times {
        recording: m,
        authority: m,
    }
}

#[test]
fn local_order_reaches_unit_through_normal_loop_passes() {
    let env = HomeEnv::setup(false, 100, true);
    let mut host = env.open_bound();

    let (order, caller_key, attempt_key) = run_serving(
        &mut host,
        &env.owner_sock,
        &env.seats_sock,
        &env.machine,
        |door| {
            door.post_limits(
                env.place,
                "home-policy",
                1,
                vec![
                    env.authority_limit(None, 50),
                    env.authority_limit(Some(env.alice.person), 50),
                ],
            );

            let (order, caller_key, attempt_key) = env.submit_bound_order(
                door,
                &env.alice,
                env.alice_grant,
                "normal-loop",
                6_000,
                1_000,
            );

            // Before Owner enables `gpu.scope.filled_by` and `gpu.machine.execution`, nothing launches.
            door.step_loops(5, 100);
            assert_eq!(
                env.backend.total_execs(),
                0,
                "no launch before owner enables execution"
            );
            let line = door.read_line(env.line);
            assert_eq!((line.held, line.spent), (0, 0));

            // Owner enables local scope filling and execution.
            door.set_setting(
                gpu_keys::SCOPE_FILLED_BY,
                SettingPlace::Machine(env.machine_id),
                SettingValue::Text("linux-scope".into()),
            );
            door.set_setting(
                gpu_keys::MACHINE_EXECUTION,
                SettingPlace::Machine(env.machine_id),
                SettingValue::Name(Name::new("on")),
            );

            // Drive normal loops until the unit runs and both reads observe Running.
            let mut running = false;
            for _ in 0..25 {
                door.step_loops(1, 100);
                let seen = env.read_order_as_lead(door, &env.alice, &caller_key);
                if seen
                    .attempts
                    .iter()
                    .any(|(_, a)| a.phase == AttemptPhase::Running)
                {
                    running = true;
                    break;
                }
            }
            assert!(
                running,
                "order must reach Running through normal loop passes"
            );

            // Check Backend sequence and exact Plan invariants.
            assert_eq!(env.backend.exec_count(attempt_key), 1);
            assert_eq!(
                env.backend.events_for(attempt_key),
                vec!["isolate", "arm", "exec"]
            );
            let plan = env.backend.last_plan(attempt_key).unwrap();
            assert_eq!(plan.unit, format!("oneiron-job-{}", attempt_key.to_hex()));
            assert_eq!(plan.request.key, attempt_key);
            assert_eq!(
                plan.request.scratch,
                env.fixture.scratch.join(attempt_key.to_hex())
            );
            assert_eq!(plan.request.bounds.memory_bytes, 64 * 1_048_576);
            assert_eq!(plan.request.bounds.disk_bytes, 128 * 1_048_576);
            assert_eq!(plan.request.bounds.tasks, 16);
            assert_eq!(plan.request.bounds.grace_ms, 1_000);
            assert_eq!(plan.request.bounds.device, None);
            assert!(!plan.network);

            // Verify both lead read (`by_key` -> `read` -> `bound`) and Owner read (`list` -> `read`).
            let lead_seen = env.read_order_as_lead(door, &env.alice, &caller_key);
            let owner_seen = env.read_order_as_owner(door, order);
            let bound_seen = env.read_bound_as_lead(door, &env.alice, order);
            assert_eq!(lead_seen.attempts.len(), 1);
            assert_eq!(lead_seen.attempts[0].1.key, attempt_key);
            assert_eq!(lead_seen.attempts[0].1.phase, AttemptPhase::Running);
            assert_eq!(owner_seen.attempts.len(), 1);
            assert_eq!(owner_seen.attempts[0].1.phase, AttemptPhase::Running);
            assert_eq!(bound_seen.order.attempts.len(), 1);
            assert_eq!(bound_seen.order.attempts[0].1.phase, AttemptPhase::Running);

            // Foreign seat (`bob`) cannot read or cancel `alice`'s bound order (`gpu.no_such_order`).
            assert_eq!(
                env.bob.refused(
                    door.seats,
                    env.place,
                    gpu_verbs::ORDER_READ.as_str(),
                    json!(OrderRef { order }),
                ),
                gpu_words::NO_SUCH_ORDER.as_str()
            );
            assert_eq!(
                env.bob.refused(
                    door.seats,
                    env.place,
                    gpu_verbs::ORDER_CANCEL.as_str(),
                    json!(CancelArgs {
                        order,
                        why: gpu_words::CANCELLED,
                        key: None,
                    }),
                ),
                gpu_words::NO_SUCH_ORDER.as_str()
            );

            // Additional loop passes over the running attempt must book no second hold and never re-exec.
            door.step_loops(4, 100);
            assert_eq!(env.backend.exec_count(attempt_key), 1);
            let line = door.read_line(env.line);
            assert_eq!((line.held, line.spent), (6, 0));

            (order, caller_key, attempt_key)
        },
    );

    // Inspect Gate meter reading: bound to attempt_key and receipt `for_whom` is `alice` (not carrier/pack).
    let reading = host
        .gate()
        .read_metered(attempt_key, now_times(&env.machine))
        .expect("read_metered succeeds")
        .expect("meter reading present");
    assert_eq!(reading.admission.lease.effect, attempt_key);
    assert_eq!(reading.stage, MeterStage::Accepted);
    assert_eq!(reading.hold.amount, 6);
    assert!(
        reading
            .receipts
            .iter()
            .any(|r| r.for_whom == Holder::person(env.alice.person)),
        "hold receipt must name the authorising lead as beneficiary"
    );

    // Jobs-only hold + K1 pause must stop the running unit even with execution switched off.
    run_serving(
        &mut host,
        &env.owner_sock,
        &env.seats_sock,
        &env.machine,
        |door| {
            door.set_setting(
                gpu_keys::MACHINE_EXECUTION,
                SettingPlace::Machine(env.machine_id),
                SettingValue::Name(Name::new("off")),
            );
            door.wake_pause_note(env.place, "paused");
            door.step_loops(4, 100);
            assert!(
                env.backend.stop_count(attempt_key) >= 1,
                "active K1 pause must trigger Backend::stop even when execution is off"
            );
            let end = env.backend.finish_stopped(attempt_key, 1_500);
            env.machine.at(end.empty.0.saturating_add(100));
            let mut ended = false;
            for _ in 0..15 {
                door.step_loops(1, 100);
                let seen = env.read_order_as_lead(door, &env.alice, &caller_key);
                if seen
                    .attempts
                    .iter()
                    .any(|(_, a)| a.phase == AttemptPhase::Ended)
                {
                    ended = true;
                    break;
                }
            }
            assert!(ended, "stopped order must reach Ended");
            let line = door.read_line(env.line);
            assert_eq!(line.held, 0);
            assert_eq!(line.spent, 2); // ceil(1500 / 1000) = 2
            let _ = env.read_order_as_owner(door, order);
        },
    );
    host.close();
}

#[test]
fn placed_without_attempt_is_not_running_in_reads() {
    let env = HomeEnv::setup(true, 100, true);
    let mut host = env.open_bound();

    run_serving(
        &mut host,
        &env.owner_sock,
        &env.seats_sock,
        &env.machine,
        |door| {
            // No signed `budget.limits` posted yet -> `gpu.loop.place` places the order, while
            // `gpu.loop.serve` refuses with `gate.meter_unavailable` and fabricates NO attempt.
            let (order, caller_key, attempt_key) = env.submit_bound_order(
                door,
                &env.alice,
                env.alice_grant,
                "placed-only",
                6_000,
                1_000,
            );

            // Initially open with no placement or attempt.
            let initial = env.read_order_as_lead(door, &env.alice, &caller_key);
            assert!(matches!(initial.state.state, OrderState::Open { .. }));
            assert!(initial.attempts.is_empty());

            // Drive loops so `gpu.loop.place` commits placement 0 while `gpu.loop.serve` cannot
            // book authority yet.
            let mut placed = false;
            for _ in 0..15 {
                door.step_loops(1, 100);
                let seen = env.read_order_as_lead(door, &env.alice, &caller_key);
                if matches!(seen.state.state, OrderState::Placed { .. }) {
                    placed = true;
                    break;
                }
            }
            assert!(placed, "order must become Placed");

            // Both lead read and Owner read must show Placed with ZERO attempts (not running!).
            let lead_seen = env.read_order_as_lead(door, &env.alice, &caller_key);
            let owner_seen = env.read_order_as_owner(door, order);
            assert!(matches!(
                lead_seen.state.state,
                OrderState::Placed { n: 1, .. }
            ));
            assert!(
                lead_seen.attempts.is_empty(),
                "placed without attempt is not running"
            );
            assert!(matches!(
                owner_seen.state.state,
                OrderState::Placed { n: 1, .. }
            ));
            assert!(
                owner_seen.attempts.is_empty(),
                "owner read agrees: no attempt yet"
            );
            assert_eq!(env.backend.total_execs(), 0);
            assert_eq!(door.read_line(env.line).held, 0);

            // Now Owner signs authority limits -> SAME placement launches without creating placement 1.
            door.post_limits(
                env.place,
                "home-policy",
                1,
                vec![
                    env.authority_limit(None, 50),
                    env.authority_limit(Some(env.alice.person), 50),
                ],
            );

            let mut saw_running = false;
            for _ in 0..20 {
                door.step_loops(1, 100);
                let seen = env.read_order_as_lead(door, &env.alice, &caller_key);
                if seen
                    .attempts
                    .iter()
                    .any(|(_, a)| a.phase == AttemptPhase::Running)
                {
                    saw_running = true;
                    break;
                }
            }
            assert!(
                saw_running,
                "after authority is signed, same placement runs"
            );
            assert_eq!(env.backend.exec_count(attempt_key), 1);

            // Cancel while running -> transitions through Stopping -> Ended.
            let _: Value = env.alice.done(
                door.seats,
                env.place,
                gpu_verbs::ORDER_CANCEL.as_str(),
                json!(CancelArgs {
                    order,
                    why: gpu_words::CANCELLED,
                    key: None,
                }),
            );
            let mut saw_stopping = false;
            for _ in 0..10 {
                door.step_loops(1, 100);
                let seen = env.read_order_as_lead(door, &env.alice, &caller_key);
                if seen
                    .attempts
                    .iter()
                    .any(|(_, a)| a.phase == AttemptPhase::Stopping)
                {
                    saw_stopping = true;
                    break;
                }
            }
            assert!(saw_stopping || env.backend.stop_count(attempt_key) >= 1);

            let end = env.backend.finish_stopped(attempt_key, 1_100);
            env.machine.at(end.empty.0.saturating_add(100));
            let mut saw_ended = false;
            for _ in 0..15 {
                door.step_loops(1, 100);
                let seen = env.read_order_as_lead(door, &env.alice, &caller_key);
                if seen
                    .attempts
                    .iter()
                    .any(|(_, a)| a.phase == AttemptPhase::Ended)
                {
                    saw_ended = true;
                    break;
                }
            }
            assert!(saw_ended, "cancelled attempt must reach Ended");
        },
    );
    host.close();
}

#[test]
fn measured_end_verified_with_same_attempt_key() {
    let env = HomeEnv::setup(true, 100, true);
    let mut host = env.open_bound();

    let (order, caller_key, attempt_key) = run_serving(
        &mut host,
        &env.owner_sock,
        &env.seats_sock,
        &env.machine,
        |door| {
            door.post_limits(
                env.place,
                "home-policy",
                1,
                vec![
                    env.authority_limit(None, 50),
                    env.authority_limit(Some(env.alice.person), 50),
                ],
            );

            let (order, caller_key, attempt_key) = env.submit_bound_order(
                door,
                &env.alice,
                env.alice_grant,
                "measured-end",
                10_000,
                1_000,
            );

            let mut running = false;
            for _ in 0..25 {
                door.step_loops(1, 100);
                let seen = env.read_order_as_lead(door, &env.alice, &caller_key);
                if seen
                    .attempts
                    .iter()
                    .any(|(_, a)| a.phase == AttemptPhase::Running)
                {
                    running = true;
                    break;
                }
            }
            assert!(running, "attempt must reach Running");
            assert_eq!(door.read_line(env.line).held, 10);
            assert_eq!(door.read_line(env.line).spent, 0);

            // End after exactly 2_500 ms -> ceil(2500 / 1000) = 3 seconds charged.
            let unit_end = env.backend.finish_exited(attempt_key, 2_500);
            env.machine.at(unit_end.empty.0.saturating_add(100));

            let mut ended = false;
            for _ in 0..20 {
                door.step_loops(1, 100);
                let seen = env.read_order_as_lead(door, &env.alice, &caller_key);
                if seen
                    .attempts
                    .iter()
                    .any(|(_, a)| a.phase == AttemptPhase::Ended)
                {
                    ended = true;
                    break;
                }
            }
            assert!(ended, "attempt must record Ended");

            let seen = env.read_order_as_lead(door, &env.alice, &caller_key);
            let attempt = &seen.attempts[0].1;
            assert_eq!(attempt.key, attempt_key);
            let end = attempt.end.as_ref().expect("recorded attempt end");
            assert_eq!(end.cause, gpu_words::EXITED);
            assert!(end.occupied_ms >= 2_500);

            let line = door.read_line(env.line);
            assert_eq!(line.held, 0);
            assert_eq!(line.spent, 3);

            (order, caller_key, attempt_key)
        },
    );

    let reading = host
        .gate()
        .read_metered(attempt_key, now_times(&env.machine))
        .unwrap()
        .expect("meter reading present");
    assert_eq!(reading.stage, MeterStage::Settled);
    assert_eq!(reading.admission.lease.effect, attempt_key);
    assert_eq!(reading.hold.amount, 10);
    assert_eq!(reading.hold.charged, 3);
    host.close();

    // Attempt 6 / Attempt 9 regression test: reopen Host on the SAME LocalScope.state binary
    // durable receipts file without error, and confirm settled state and zero re-execution.
    let mut reopened = env.open_bound();
    let reading_after = reopened
        .gate()
        .read_metered(attempt_key, now_times(&env.machine))
        .unwrap()
        .expect("meter reading survives reopen");
    assert_eq!(reading_after.stage, MeterStage::Settled);
    assert_eq!(reading_after.hold.charged, 3);
    // Reopening with a different LocalScope.unit name against an existing ComputeSeconds line must
    // also open cleanly (line class/issuer and policy unit name are checked live against the Line).
    let mut alt_scope = env.scope();
    alt_scope.unit = Name::new("gpu.second");
    reopened.close();
    let alt_host = proofs_host::open(env.build_opening(Some(alt_scope)));
    alt_host.close();
    let mut reopened = env.open_bound();
    run_serving(
        &mut reopened,
        &env.owner_sock,
        &env.seats_sock,
        &env.machine,
        |door| {
            door.step_loops(3, 100);
            assert_eq!(env.backend.exec_count(attempt_key), 1);
            let seen = env.read_order_as_owner(door, order);
            assert_eq!(seen.attempts.len(), 1);
            assert_eq!(seen.attempts[0].1.phase, AttemptPhase::Ended);
            let _ = env.read_order_as_lead(door, &env.alice, &caller_key);
        },
    );
    reopened.close();
}

#[test]
fn race_for_last_allowance_has_one_winner() {
    let env = HomeEnv::setup(true, 100, true);
    let mut host = env.open_bound();

    let (alice_order, _alice_key, alice_attempt, bob_order, _bob_key, bob_attempt, winner_is_alice) =
        run_serving(
            &mut host,
            &env.owner_sock,
            &env.seats_sock,
            &env.machine,
            |door| {
                // Home limit allows 10s total; each order asks for 6s -> only ONE can win!
                // Both `alice` and `bob` have ample personal limits (20s each) and Grants naming the
                // home Line; `LocalScope.lead` is `alice` (never compared against orderer).
                door.post_limits(
                    env.place,
                    "home-policy",
                    1,
                    vec![
                        env.authority_limit(None, 10),
                        env.authority_limit(Some(env.alice.person), 20),
                        env.authority_limit(Some(env.bob.person), 20),
                    ],
                );

                let (alice_order, alice_key, alice_attempt) = env.submit_bound_order(
                    door,
                    &env.alice,
                    env.alice_grant,
                    "race-alice",
                    6_000,
                    1_000,
                );
                let (bob_order, bob_key, bob_attempt) =
                    env.submit_bound_order(door, &env.bob, env.bob_grant, "race-bob", 6_000, 1_000);

                let mut winner_seen = false;
                for _ in 0..25 {
                    door.step_loops(1, 100);
                    let a = env.read_order_as_lead(door, &env.alice, &alice_key);
                    let b = env.read_order_as_lead(door, &env.bob, &bob_key);
                    if a.attempts
                        .iter()
                        .any(|(_, x)| x.phase == AttemptPhase::Running)
                        || b.attempts
                            .iter()
                            .any(|(_, x)| x.phase == AttemptPhase::Running)
                    {
                        winner_seen = true;
                        break;
                    }
                }
                assert!(winner_seen, "exactly one racer must reach Running");
                for _ in 0..15 {
                    door.step_loops(1, 100);
                    let a_bound = env.read_bound_as_lead(door, &env.alice, alice_order);
                    let b_bound = env.read_bound_as_lead(door, &env.bob, bob_order);
                    let has_cap_full = [&a_bound, &b_bound].iter().any(|b| {
                        matches!(
                            &b.order.state.state,
                            OrderState::Open { blocked, .. }
                                if blocked.iter().any(|bl| bl.word == gpu_words::CAP_FULL)
                        )
                    });
                    if has_cap_full {
                        break;
                    }
                }

                assert_eq!(env.backend.total_execs(), 1, "exactly one unit launched");
                let a_exec = env.backend.exec_count(alice_attempt);
                let b_exec = env.backend.exec_count(bob_attempt);
                assert_eq!(a_exec + b_exec, 1);
                let winner_is_alice = a_exec == 1;

                let (loser_seat, loser_order, _loser_attempt) = if winner_is_alice {
                    (&env.bob, bob_order, bob_attempt)
                } else {
                    (&env.alice, alice_order, alice_attempt)
                };

                // Loser has zero attempts and exposes `CAP_FULL` on `gpu.order.bound`.
                let loser_bound = env.read_bound_as_lead(door, loser_seat, loser_order);
                assert!(loser_bound.order.attempts.is_empty());
                match &loser_bound.order.state.state {
                    OrderState::Open { blocked, earliest } => {
                        assert_eq!(*earliest, None);
                        assert_eq!(
                            blocked,
                            &vec![Blocker {
                                word: gpu_words::CAP_FULL,
                                machine: Some(env.machine_id),
                                key: None,
                                clears_at: None,
                            }]
                        );
                    }
                    other => panic!("expected Open(CAP_FULL) on bound loser read, got {other:?}"),
                }

                let line = door.read_line(env.line);
                assert_eq!((line.held, line.spent), (6, 0));

                (
                    alice_order,
                    alice_key,
                    alice_attempt,
                    bob_order,
                    bob_key,
                    bob_attempt,
                    winner_is_alice,
                )
            },
        );

    let (winner_attempt, winner_person, loser_attempt, loser_order, loser_person) =
        if winner_is_alice {
            (
                alice_attempt,
                env.alice.person,
                bob_attempt,
                bob_order,
                env.bob.person,
            )
        } else {
            (
                bob_attempt,
                env.bob.person,
                alice_attempt,
                alice_order,
                env.alice.person,
            )
        };

    let w_reading = host
        .gate()
        .read_metered(winner_attempt, now_times(&env.machine))
        .unwrap()
        .expect("winner has meter reading");
    assert_eq!(w_reading.stage, MeterStage::Accepted);
    assert!(
        w_reading
            .receipts
            .iter()
            .any(|r| r.for_whom == Holder::person(winner_person))
    );
    assert!(
        host.gate()
            .read_metered(loser_attempt, now_times(&env.machine))
            .unwrap()
            .is_none(),
        "loser must have no meter reading"
    );
    host.close();

    // Reopen on the same state while winner is live, finish winner after 2s (leaving 8s >= 6s),
    // and verify the loser now launches cleanly!
    let mut reopened = env.open_bound();
    run_serving(
        &mut reopened,
        &env.owner_sock,
        &env.seats_sock,
        &env.machine,
        |door| {
            let end = env.backend.finish_exited(winner_attempt, 2_000);
            env.machine.at(end.empty.0.saturating_add(100));
            let mut loser_running = false;
            for _ in 0..30 {
                door.step_loops(1, 100);
                let seen = env.read_order_as_owner(door, loser_order);
                if seen
                    .attempts
                    .iter()
                    .any(|(_, a)| a.phase == AttemptPhase::Running)
                {
                    loser_running = true;
                    break;
                }
            }
            assert!(loser_running, "once winner settles, loser must run");
            assert_eq!(env.backend.exec_count(loser_attempt), 1);
        },
    );
    let l_reading = reopened
        .gate()
        .read_metered(loser_attempt, now_times(&env.machine))
        .unwrap()
        .expect("loser now has meter reading");
    assert_eq!(l_reading.stage, MeterStage::Accepted);
    assert!(
        l_reading
            .receipts
            .iter()
            .any(|r| r.for_whom == Holder::person(loser_person))
    );
    reopened.close();
}

#[test]
fn ample_home_short_person_room_suspends_visibly_without_send() {
    let env = HomeEnv::setup(true, 100, true);
    let mut host = env.open_bound();

    let attempt_key = run_serving(
        &mut host,
        &env.owner_sock,
        &env.seats_sock,
        &env.machine,
        |door| {
            // Ample home limit (100s) and ample line cap (100s), short person limit (3s < 6s).
            door.post_limits(
                env.place,
                "home-policy",
                1,
                vec![
                    env.authority_limit(None, 100),
                    env.authority_limit(Some(env.alice.person), 3),
                ],
            );

            let (order, caller_key, attempt_key) = env.submit_bound_order(
                door,
                &env.alice,
                env.alice_grant,
                "short-person",
                6_000,
                1_000,
            );

            // Drive normal loop passes until placement commits and the serve pass records CAP_FULL.
            let mut suspended = false;
            for _ in 0..25 {
                door.step_loops(1, 100);
                let plain = env.read_order_as_lead(door, &env.alice, &caller_key);
                let bound = env.read_bound_as_lead(door, &env.alice, order);
                if matches!(plain.state.state, OrderState::Placed { n: 1, .. })
                    && matches!(bound.order.state.state, OrderState::Open { ref blocked, .. } if !blocked.is_empty())
                {
                    suspended = true;
                    break;
                }
            }
            assert!(
                suspended,
                "order must become Placed and visibly suspended on CAP_FULL"
            );

            assert_eq!(
                env.backend.total_execs(),
                0,
                "no send when person room is short"
            );
            let line = door.read_line(env.line);
            assert_eq!((line.held, line.spent), (0, 0), "no hold or spend");

            let plain = env.read_order_as_lead(door, &env.alice, &caller_key);
            assert!(matches!(plain.state.state, OrderState::Placed { n: 1, .. }));
            assert!(plain.attempts.is_empty());

            let bound = env.read_bound_as_lead(door, &env.alice, order);
            assert!(bound.order.attempts.is_empty());
            match &bound.order.state.state {
                OrderState::Open { blocked, earliest } => {
                    assert_eq!(*earliest, None);
                    assert_eq!(
                        blocked,
                        &vec![Blocker {
                            word: gpu_words::CAP_FULL,
                            machine: Some(env.machine_id),
                            key: None,
                            clears_at: None,
                        }]
                    );
                }
                other => panic!("expected Open(CAP_FULL) on bound read, got {other:?}"),
            }

            // Second wave of passes keeps the exact same placement without stranding anything.
            door.step_loops(6, 100);
            let plain2 = env.read_order_as_owner(door, order);
            assert!(matches!(
                plain2.state.state,
                OrderState::Placed { n: 1, .. }
            ));
            assert!(plain2.attempts.is_empty());
            assert_eq!(env.backend.total_execs(), 0);
            attempt_key
        },
    );

    assert!(
        host.gate()
            .read_metered(attempt_key, now_times(&env.machine))
            .unwrap()
            .is_none(),
        "no meter reading created on person shortage"
    );
    host.close();
}

#[test]
fn loop_pass_alone_buys_nothing() {
    let env = HomeEnv::setup(true, 100, true);
    let mut host = env.open_bound();

    run_serving(
        &mut host,
        &env.owner_sock,
        &env.seats_sock,
        &env.machine,
        |door| {
            door.post_limits(
                env.place,
                "home-policy",
                1,
                vec![
                    env.authority_limit(None, 50),
                    env.authority_limit(Some(env.alice.person), 50),
                ],
            );

            door.step_loops(8, 100);
            assert_eq!(env.backend.total_execs(), 0);
            let line = door.read_line(env.line);
            assert_eq!((line.held, line.spent), (0, 0));
        },
    );
    host.close();
}

#[test]
fn payer_permission_and_grant_revocation_before_send_refuse_and_return_hold() {
    // Part A: Orderer Grant does NOT name the home Line, even when both `gpu` and `linux-scope`
    // packs hold Grants naming the home Line -> must refuse without hold or send.
    let env_no_line = HomeEnv::setup(true, 100, false);
    let mut host_a = env_no_line.open_bound();
    let attempt_a = run_serving(
        &mut host_a,
        &env_no_line.owner_sock,
        &env_no_line.seats_sock,
        &env_no_line.machine,
        |door| {
            door.post_limits(
                env_no_line.place,
                "home-policy",
                1,
                vec![
                    env_no_line.authority_limit(None, 50),
                    env_no_line.authority_limit(Some(env_no_line.alice.person), 50),
                ],
            );
            // Give BOTH packs Grants naming the home Line — still must NOT let `alice` spend!
            let mut pack_maxima = BTreeMap::new();
            pack_maxima.insert(env_no_line.line.0, 100);
            for pack in [pack_gpu_jobs::PACK, pack_linux_scope::PACK] {
                door.give_grant(
                    json!(pack_holder(&pack)),
                    &[powers::READ],
                    json!({"At": env_no_line.place}),
                    pack_maxima.clone(),
                );
            }
            let (_order, _key, attempt_key) = env_no_line.submit_bound_order(
                door,
                &env_no_line.alice,
                env_no_line.alice_grant,
                "no-payer-line",
                6_000,
                1_000,
            );
            door.step_loops(10, 100);
            assert_eq!(env_no_line.backend.total_execs(), 0);
            let line = door.read_line(env_no_line.line);
            assert_eq!((line.held, line.spent), (0, 0));
            attempt_key
        },
    );
    assert!(
        host_a
            .gate()
            .read_metered(attempt_a, now_times(&env_no_line.machine))
            .unwrap()
            .is_none()
    );
    host_a.close();

    // Part B: Grant taken back AFTER IntentWritten + Hold booking and BEFORE OutsidePort::send ->
    // `Meter::live` refuses before send, zero Backend::exec calls, hold returned (`Stage::Returned`).
    let env_b = HomeEnv::setup(false, 100, true);
    let mut host_b = env_b.open_bound();
    let (_order_b, attempt_b) = run_serving(
        &mut host_b,
        &env_b.owner_sock,
        &env_b.seats_sock,
        &env_b.machine,
        |door| {
            door.post_limits(
                env_b.place,
                "home-policy",
                1,
                vec![
                    env_b.authority_limit(None, 50),
                    env_b.authority_limit(Some(env_b.alice.person), 50),
                ],
            );
            let (order, _key, attempt_key) = env_b.submit_bound_order(
                door,
                &env_b.alice,
                env_b.alice_grant,
                "revoke-before-send",
                6_000,
                1_000,
            );
            // Enable execution right before stopping the door so loops have not launched yet.
            door.set_setting(
                gpu_keys::SCOPE_FILLED_BY,
                SettingPlace::Machine(env_b.machine_id),
                SettingValue::Text("linux-scope".into()),
            );
            door.set_setting(
                gpu_keys::MACHINE_EXECUTION,
                SettingPlace::Machine(env_b.machine_id),
                SettingValue::Name(Name::new("on")),
            );
            (order, attempt_key)
        },
    );

    // Tick one tick at a time: `due` (`gpu.loop.serve`) runs AFTER `markers`, so the tick that
    // runs `gpu.loop.serve` commits `IntentWritten` (`Stage::Intended`) BEFORE the next tick sends!
    let mut reached_intended = false;
    for _ in 0..40 {
        env_b.machine.later(100);
        host_b.tick(TickBudget::default());
        if let Ok(Some(reading)) = host_b
            .gate()
            .read_metered(attempt_b, now_times(&env_b.machine))
        {
            if reading.stage == MeterStage::Intended {
                reached_intended = true;
                break;
            }
        }
    }
    assert!(reached_intended, "must observe Stage::Intended before send");
    assert_eq!(
        env_b.backend.total_execs(),
        0,
        "not sent yet at Stage::Intended"
    );

    // Take back `alice`'s Grant IMMEDIATELY at Stage::Intended (zero intervening ticks!)
    // so the very next tick's `markers` step hits `Meter::live` (`before_send`), refuses BEFORE
    // `OutsidePort::send`, and `reconcile_tick` returns the full hold (`End::NotSent`).
    let take_back_args = host_b
        .forms()
        .args(
            &Name::new("grant.take_back"),
            &json!({"grant": env_b.alice_grant}).to_string(),
            None,
        )
        .unwrap()
        .unwrap();
    let take_back_input = core_pack_api::ActInput {
        args: take_back_args,
        ..Default::default()
    }
    .encode();
    let ans = host_b
        .call_with_this_machines_key(
            core_gate::types::CallId(test_id("take-back-before-send")),
            Name::new("grant.take_back"),
            take_back_input,
            env_b.place,
        )
        .expect("owner signing key present");
    assert!(
        matches!(ans, core_gate::types::CallAnswer::Done { .. }),
        "grant.take_back must succeed directly: {ans:?}"
    );
    for _ in 0..6 {
        env_b.machine.later(100);
        host_b.tick(TickBudget::default());
    }
    assert_eq!(
        env_b.backend.total_execs(),
        0,
        "revoked Grant before send must prevent Backend::exec"
    );
    run_serving(
        &mut host_b,
        &env_b.owner_sock,
        &env_b.seats_sock,
        &env_b.machine,
        |door| {
            let line = door.read_line(env_b.line);
            assert_eq!(
                (line.held, line.spent),
                (0, 0),
                "pre-send refusal must return the full hold"
            );
        },
    );
    let reading_b = host_b
        .gate()
        .read_metered(attempt_b, now_times(&env_b.machine))
        .unwrap()
        .expect("meter reading retained after return");
    assert_eq!(reading_b.stage, MeterStage::Returned);
    host_b.close();
}

#[test]
fn oneiron_cli_local_scope_flags_validation_and_linked() {
    let copy = Machine::new();
    let made = output_of(
        Command::new(PROGRAM)
            .arg("make")
            .arg(copy.data())
            .arg(copy.keys())
            .args(["--first-person", "Ann"]),
    );
    assert!(made.status.success(), "oneiron make failed: {made:?}");

    // 1. Without `--local-scope`: serves door cleanly, `linked` includes `linux-scope` with exact
    //    declaration bytes, `install gpu` & `install linux-scope` succeed, direct launch refused,
    //    `stop` exits 0.
    let owner = door::door_in(&copy.keys());
    let mut child: Child = Command::new(PROGRAM)
        .arg("run")
        .arg(copy.data())
        .arg(copy.keys())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while UnixStream::connect(&owner).is_err() {
        assert_eq!(child.try_wait().unwrap(), None, "oneiron exited early");
        assert!(start.elapsed() < Duration::from_secs(20));
        thread::sleep(Duration::from_millis(20));
    }
    let status = door::ask(&owner, "status", &json!({})).unwrap();
    let actual_machine: Id = serde_json::from_value(status["result"]["machine"].clone()).unwrap();
    let linked = door::ask(&owner, "linked", &json!({})).unwrap();
    let packs = linked["result"]["packs"].as_array().unwrap();
    let ls = packs
        .iter()
        .find(|p| p["name"] == "linux-scope")
        .expect("linux-scope must be linked");
    assert_eq!(
        ls["declaration_raw"],
        hex::encode(&pack_linux_scope::declaration().encode())
    );
    for pack in ["gpu", "linux-scope"] {
        let out = output_of(
            Command::new(PROGRAM)
                .args(["install", pack])
                .env(door::DOOR_VAR, &owner),
        );
        assert!(out.status.success(), "install {pack}: {out:?}");
    }
    for verb in ["linux-scope.scope.launch", "linux-scope.launch"] {
        let reply = door::ask(&owner, "call", &json!({"verb": verb, "args": null})).unwrap();
        assert_eq!(
            reply["error"]["data"]["word"], "gate.no_such_verb",
            "{reply}"
        );
    }
    assert_eq!(
        door::ask(&owner, "stop", &json!({})).unwrap()["result"]["stopping"],
        true
    );
    assert!(child.wait().unwrap().success());

    // 2. CLI syntax / duplicate `--local-scope` -> exit 2.
    let missing_val = output_of(
        Command::new(PROGRAM)
            .arg("run")
            .arg(copy.data())
            .arg(copy.keys())
            .arg("--local-scope"),
    );
    assert_eq!(
        missing_val.status.code(),
        Some(2),
        "missing value -> exit 2"
    );

    let dummy = copy.folder().join("dummy.json");
    fs::write(&dummy, "{}").unwrap();
    let dup = output_of(
        Command::new(PROGRAM)
            .arg("run")
            .arg(copy.data())
            .arg(copy.keys())
            .arg("--local-scope")
            .arg(&dummy)
            .arg("--local-scope")
            .arg(&dummy),
    );
    assert_eq!(
        dup.status.code(),
        Some(2),
        "duplicate --local-scope -> exit 2"
    );

    // 3. Invalid JSON / extra 11th key / relative root / wrong machine -> exit 1 before serving.
    let fixture = MirrorFixture::create(copy.folder());
    let valid_scope = LocalScope {
        machine: actual_machine,
        place: Place::whole_world(test_id("cli-world")),
        room: test_id("cli-room"),
        lead: test_id("cli-lead"),
        mirror: fixture.mirror.clone(),
        state: fixture.state.clone(),
        scratch: fixture.scratch.clone(),
        account: WORKER_ACCOUNT.into(),
        line: test_id("cli-line"),
        unit: Name::new("second"),
    };
    // Exact 10-key JSON round-trip check.
    let scope_val = serde_json::to_value(&valid_scope).unwrap();
    assert_eq!(scope_val.as_object().unwrap().len(), 10);
    let roundtrip: LocalScope = serde_json::from_value(scope_val.clone()).unwrap();
    assert_eq!(roundtrip, valid_scope);

    // Extra 11th key rejected with exit 1 before serving.
    let mut extra_key = scope_val.clone();
    extra_key["policy"] = json!(test_id("extra-policy"));
    let extra_path = copy.folder().join("extra.json");
    fs::write(&extra_path, serde_json::to_vec(&extra_key).unwrap()).unwrap();
    let res_extra = output_of(
        Command::new(PROGRAM)
            .arg("run")
            .arg(copy.data())
            .arg(copy.keys())
            .arg("--local-scope")
            .arg(&extra_path),
    );
    assert_eq!(
        res_extra.status.code(),
        Some(1),
        "extra key -> exit 1: {res_extra:?}"
    );

    // Wrong machine id rejected with exit 1 before serving.
    let mut wrong_machine = valid_scope.clone();
    wrong_machine.machine = test_id("other-machine");
    let wrong_path = copy.folder().join("wrong-machine.json");
    fs::write(&wrong_path, serde_json::to_vec(&wrong_machine).unwrap()).unwrap();
    let res_wrong = output_of(
        Command::new(PROGRAM)
            .arg("run")
            .arg(copy.data())
            .arg(copy.keys())
            .arg("--local-scope")
            .arg(&wrong_path),
    );
    assert_eq!(
        res_wrong.status.code(),
        Some(1),
        "wrong machine -> exit 1: {res_wrong:?}"
    );

    // 4. Valid 10-key `--local-scope` JSON -> serves door cleanly and `stop` exits 0!
    let valid_path = copy.folder().join("valid-scope.json");
    fs::write(&valid_path, serde_json::to_vec(&valid_scope).unwrap()).unwrap();
    let mut child2 = Command::new(PROGRAM)
        .arg("run")
        .arg(copy.data())
        .arg(copy.keys())
        .arg("--local-scope")
        .arg(&valid_path)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let start2 = Instant::now();
    while UnixStream::connect(&owner).is_err() {
        assert_eq!(
            child2.try_wait().unwrap(),
            None,
            "oneiron --local-scope exited early"
        );
        assert!(start2.elapsed() < Duration::from_secs(20));
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        door::ask(&owner, "stop", &json!({})).unwrap()["result"]["stopping"],
        true
    );
    assert!(child2.wait().unwrap().success());
}
