//! End-to-end proofs for `seat-gpu-loop-reaches-the-unit`: a bounded job flows through one
//! enrolled home's real doors, disposable seats, normal `gpu.loop.place` / `gpu.loop.serve`
//! loops, issuer metering, local-scope host adapter, and `host-job-unit` control without real
//! hardware, network, or external accounts.

use core_gate::core_body::part_a::scope as core_scope;
use core_gate::core_body::part_b::line::{LineArgs, LineSeen};
use core_gate::effect::{LookUp, OutsidePort, RequestFrame, SendOutcome};
use core_gate::meter::{Quote, Scope as MeterScope, Stage as MeterStage};
use core_gate::tick::TickBudget;
use core_gate::types::{CallId, ReadState, Times};
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::decls::setting::{SettingPlace, SlotValue, Value as SettingValue};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::{ContentHash, FormWalker, WorkTry};
use host_home as _;
use host_job_unit::{Backend, Cause, End as UnitEnd, Error as UnitError, Observation, Plan};
use host_node::outside::local_scope::{self, LocalScope, UNIT, UnitSpec};
use host_node::program::Linked;
use host_node::{Host, Opening, door};
use pack_budget_presets::policy::{
    Change as PolicyChange, Class as PolicyClass, Kind as PolicyKind, Limit as PolicyLimit,
    LineKey, Scope as PolicyScope, Window as PolicyWindow,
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
#[derive(Clone)]
enum ExecBehavior {
    UncertainUnknown,
    UncertainFinishedWithOutput {
        rel_path: String,
        bytes: Vec<u8>,
        measured_ms: u64,
    },
}

#[derive(Default)]
struct ControlledBackend {
    events: Mutex<Vec<(Id, &'static str)>>,
    plans: Mutex<BTreeMap<Id, Vec<Plan>>>,
    observations: Mutex<BTreeMap<Id, Observation>>,
    stops: Mutex<Vec<Id>>,
    exec_behaviors: Mutex<BTreeMap<Id, ExecBehavior>>,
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

    fn set_uncertain_unknown(&self, key: Id) {
        self.exec_behaviors
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, ExecBehavior::UncertainUnknown);
    }

    fn set_uncertain_finished_with_output(
        &self,
        key: Id,
        rel_path: &str,
        bytes: &[u8],
        measured_ms: u64,
    ) {
        self.exec_behaviors
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                key,
                ExecBehavior::UncertainFinishedWithOutput {
                    rel_path: rel_path.to_string(),
                    bytes: bytes.to_vec(),
                    measured_ms,
                },
            );
    }

    fn set_observation(&self, key: Id, obs: Observation) {
        self.observations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, obs);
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
        let behavior = self
            .exec_behaviors
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&plan.request.key);
        match behavior {
            Some(ExecBehavior::UncertainUnknown) => {
                self.observations
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(plan.request.key, Observation::Unknown);
                return Err(UnitError::Unknown);
            }
            Some(ExecBehavior::UncertainFinishedWithOutput {
                rel_path,
                bytes,
                measured_ms,
            }) => {
                let out_path = plan.request.scratch.join(&rel_path);
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent).expect("create output parent");
                }
                fs::write(&out_path, &bytes).expect("write immediate output");
                let empty = Moment(plan.start.0.saturating_add(measured_ms));
                let end = UnitEnd {
                    key: plan.request.key,
                    unit: plan.unit.clone(),
                    cause: Cause::Exited,
                    exit: Some(0),
                    start: plan.start,
                    empty,
                    release: Id::of(
                        Purpose::new("test.unit.immediate_end"),
                        &[plan.request.key.as_bytes(), &empty.0.to_be_bytes()],
                    ),
                };
                self.observations
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(plan.request.key, Observation::Empty(end));
                return Err(UnitError::Unknown);
            }
            None => {}
        }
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

    fn open_bound_with_spy(&self) -> (Host, Arc<SpyOutsidePort>) {
        let mut opening = self.build_opening(Some(self.scope()));
        let inner = opening
            .ports
            .outside
            .remove(&Name::new("linux-scope.host"))
            .expect("linux-scope.host outside port installed");
        let spy = Arc::new(SpyOutsidePort::new(inner));
        opening
            .ports
            .outside
            .insert(Name::new("linux-scope.host"), spy.clone());
        let host = proofs_host::open(opening);
        (host, spy)
    }

    fn read_room_turn_count(&self, door: &DoorClient<'_>) -> usize {
        let page: Value = door.owner_done(
            "talk.read.room",
            Some(self.place),
            json!({
                "room": self.room,
                "after": null,
                "rows": 32,
                "order": "NewestFirst",
            }),
        );
        page["turns"].as_array().expect("turns array").len()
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

    #[allow(clippy::too_many_arguments)]
    fn submit_bound_order_custom(
        &self,
        door: &DoorClient<'_>,
        lead: &Seat,
        lead_grant: Id,
        tag: &str,
        cutoff_ms: u64,
        grace_ms: u64,
        mutate_pin: impl FnOnce(&mut WorkloadPin),
        mutate_args: impl FnOnce(&mut PlaceArgs),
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

        let mut pin = self.fixture.workload_pin(grace_ms);
        mutate_pin(&mut pin);
        let workload: WorkloadRef = lead.done(
            door.seats,
            self.place,
            gpu_verbs::WORKLOAD_PIN.as_str(),
            json!(pin),
        );

        let mut place_args = PlaceArgs {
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
        mutate_args(&mut place_args);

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

            let room_turns_before = env.read_room_turn_count(door);
            assert_eq!(room_turns_before, 0, "bound room starts with zero turns");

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
            assert_eq!(
                env.read_room_turn_count(door),
                room_turns_before,
                "launching an attempt must write zero room posts"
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
            assert!(
                saw_stopping,
                "cancelled running attempt must expose AttemptPhase::Stopping on gpu.order.read"
            );
            assert!(
                env.backend.stop_count(attempt_key) >= 1,
                "cancelled running attempt must trigger Backend::stop"
            );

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

    // Part C: Grant taken back AFTER placing the bound order and BEFORE the serve/booking pass ->
    // zero meter hold is booked (`read_metered` is `None`) and zero `Backend::exec` send happens.
    let env_c = HomeEnv::setup(false, 100, true);
    let mut host_c = env_c.open_bound();
    let attempt_c = run_serving(
        &mut host_c,
        &env_c.owner_sock,
        &env_c.seats_sock,
        &env_c.machine,
        |door| {
            door.post_limits(
                env_c.place,
                "home-policy",
                1,
                vec![
                    env_c.authority_limit(None, 50),
                    env_c.authority_limit(Some(env_c.alice.person), 50),
                ],
            );
            let (_order_c, _key_c, attempt_key) = env_c.submit_bound_order(
                door,
                &env_c.alice,
                env_c.alice_grant,
                "revoke-before-booking",
                6_000,
                1_000,
            );
            // Revoke lead's Line Grant BEFORE enabling execution / running the booking & serve pass.
            let _: Value = door.owner_done(
                "grant.take_back",
                Some(env_c.place),
                json!({"grant": env_c.alice_grant}),
            );
            door.set_setting(
                gpu_keys::SCOPE_FILLED_BY,
                SettingPlace::Machine(env_c.machine_id),
                SettingValue::Text("linux-scope".into()),
            );
            door.set_setting(
                gpu_keys::MACHINE_EXECUTION,
                SettingPlace::Machine(env_c.machine_id),
                SettingValue::Name(Name::new("on")),
            );
            door.step_loops(12, 100);
            assert_eq!(
                env_c.backend.total_execs(),
                0,
                "pre-booking revoked Grant must prevent Backend::exec"
            );
            let line = door.read_line(env_c.line);
            assert_eq!(
                (line.held, line.spent),
                (0, 0),
                "pre-booking revoked Grant must book zero hold"
            );
            attempt_key
        },
    );
    assert_eq!(
        host_c
            .gate()
            .read_metered(attempt_c, now_times(&env_c.machine))
            .unwrap(),
        None,
        "pre-booking revoked Grant must leave zero meter reading"
    );
    host_c.close();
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

struct QuoteProbe {
    label: String,
    person: Id,
    place: Place,
    request: Vec<u8>,
}

struct SpyOutsidePort {
    inner: Arc<dyn OutsidePort + Send + Sync>,
    pending_probes: Mutex<Vec<QuoteProbe>>,
    probe_results: Mutex<BTreeMap<String, Result<Quote, Refusal>>>,
}

impl SpyOutsidePort {
    fn new(inner: Arc<dyn OutsidePort + Send + Sync>) -> Self {
        Self {
            inner,
            pending_probes: Mutex::new(Vec::new()),
            probe_results: Mutex::new(BTreeMap::new()),
        }
    }

    fn queue_probe(&self, label: &str, person: Id, place: Place, request: Vec<u8>) {
        self.pending_probes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(QuoteProbe {
                label: label.to_string(),
                person,
                place,
                request,
            });
    }

    fn take_probe(&self, label: &str) -> Result<Quote, Refusal> {
        self.probe_results
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(label)
            .unwrap_or_else(|| panic!("missing meter_quote probe result for {label}"))
    }
}

impl OutsidePort for SpyOutsidePort {
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        self.inner.send(act, request)
    }

    fn look_up(&self, act: Id, request: &[u8]) -> LookUp {
        self.inner.look_up(act, request)
    }

    fn on_open(&self, read: &ReadState) -> Result<(), Refusal> {
        self.inner.on_open(read)
    }

    fn observes_vault(&self) -> bool {
        self.inner.observes_vault()
    }

    fn observe_vault(&self, read: &ReadState) {
        self.inner.observe_vault(read);
    }

    fn on_tick(&self, read: &ReadState) {
        self.inner.on_tick(read);
        let probes: Vec<QuoteProbe> = std::mem::take(
            &mut *self
                .pending_probes
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        for probe in probes {
            let res = self.inner.meter_quote(
                read,
                CallId(test_id(&format!("spy-probe-{}", probe.label))),
                probe.person,
                probe.place,
                Some(&Name::new("linux-scope.host.launch")),
                &probe.request,
                read.times.authority,
            );
            self.probe_results
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(probe.label, res);
        }
    }

    fn reconcile_tick(&self, gate: &mut core_gate::Gate) {
        self.inner.reconcile_tick(gate);
    }

    fn has_live_work(&self) -> bool {
        self.inner.has_live_work()
    }

    fn meters_operation(&self, operation: Option<&Name>) -> bool {
        self.inner.meters_operation(operation)
    }

    fn meter_quote(
        &self,
        read: &ReadState,
        call: CallId,
        person: Id,
        place: Place,
        operation: Option<&Name>,
        request: &[u8],
        now: Moment,
    ) -> Result<Quote, Refusal> {
        self.inner
            .meter_quote(read, call, person, place, operation, request, now)
    }
}

fn read_order_direct(host: &mut Host, place: Place, order: Id, tag: &str) -> OrderSeen {
    let args = postcard::to_allocvec(&OrderRef { order }).expect("encode OrderRef");
    let input = core_pack_api::ActInput {
        args,
        ..Default::default()
    }
    .encode();
    let ans = host
        .call_with_this_machines_key(CallId(test_id(tag)), gpu_verbs::ORDER_READ, input, place)
        .expect("owner signing key present");
    match ans {
        core_gate::types::CallAnswer::Done { output, .. } => {
            postcard::from_bytes(&output).expect("decode OrderSeen")
        }
        other => panic!("expected Done from gpu.order.read, got {other:?}"),
    }
}

fn build_launch_frame(
    fixture: &MirrorFixture,
    attempt_key: Id,
    cutoff_at: Moment,
    grace_ms: u64,
    tools: Vec<Tool>,
) -> Vec<u8> {
    let spec = fixture.unit_spec(grace_ms);
    let ask = ScopeLaunch {
        key: attempt_key,
        scope_form: UNIT,
        spec: postcard::to_allocvec(&spec).unwrap(),
        args: vec![],
        request: Request {
            threads: 2,
            memory_mib: 64,
            disk_mib: 128,
            devices: vec![],
            tools,
            whole_machine: false,
        },
        devices: vec![],
        cutoff_at: Some(cutoff_at),
        require: vec![],
        network: NETWORK_NONE,
        outputs: vec!["out/result.txt".into()],
    };
    RequestFrame {
        host: "linux-scope.host".into(),
        method: "POST".into(),
        path: "/scope/launch".into(),
        query: vec![],
        headers: vec![],
        body: postcard::to_allocvec(&ask).unwrap(),
        login: None,
        look_up: None,
    }
    .encode()
}

#[test]
fn seat_gpu_loop_hold_fixes() {
    // -------------------------------------------------------------------------
    // Finding 1 (+ Finding 7 no-launch-post): Real active usage passed to
    // `policy::show` enforces `slots: Some(1)` across concurrent attempts.
    // -------------------------------------------------------------------------
    {
        let env = HomeEnv::setup(true, 100, true);
        let mut host = env.open_bound();
        let (winner_attempt, loser_order, loser_attempt) = run_serving(
            &mut host,
            &env.owner_sock,
            &env.seats_sock,
            &env.machine,
            |door| {
                let mut home_limit = env.authority_limit(None, 100);
                home_limit.slots = Some(1);
                door.post_limits(
                    env.place,
                    "slot-policy",
                    1,
                    vec![
                        home_limit,
                        env.authority_limit(Some(env.alice.person), 100),
                        env.authority_limit(Some(env.bob.person), 100),
                    ],
                );
                let turns_before = env.read_room_turn_count(door);
                assert_eq!(turns_before, 0);

                let (alice_order, alice_key, alice_attempt) = env.submit_bound_order(
                    door,
                    &env.alice,
                    env.alice_grant,
                    "slots-alice",
                    6_000,
                    1_000,
                );
                let (bob_order, bob_key, bob_attempt) = env.submit_bound_order(
                    door,
                    &env.bob,
                    env.bob_grant,
                    "slots-bob",
                    6_000,
                    1_000,
                );

                let mut one_running = false;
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
                        one_running = true;
                        break;
                    }
                }
                assert!(
                    one_running,
                    "first attempt must launch under slots: Some(1)"
                );
                assert_eq!(
                    env.read_room_turn_count(door),
                    turns_before,
                    "no launch room posts"
                );

                // Drive additional passes: second concurrent attempt must stay blocked on CAP_FULL.
                let mut loser_cap_full = false;
                for _ in 0..15 {
                    door.step_loops(1, 100);
                    let ab = env.read_bound_as_lead(door, &env.alice, alice_order);
                    let bb = env.read_bound_as_lead(door, &env.bob, bob_order);
                    if [&ab, &bb].iter().any(|b| {
                        matches!(
                            &b.order.state.state,
                            OrderState::Open { blocked, .. }
                                if blocked.iter().any(|bl| bl.word == gpu_words::CAP_FULL)
                        )
                    }) {
                        loser_cap_full = true;
                        break;
                    }
                }
                assert!(
                    loser_cap_full,
                    "second concurrent attempt must surface CAP_FULL under slots: Some(1)"
                );
                assert_eq!(
                    env.backend.total_execs(),
                    1,
                    "slots: Some(1) must refuse a second concurrent launch"
                );

                if env.backend.exec_count(alice_attempt) == 1 {
                    (alice_attempt, bob_order, bob_attempt)
                } else {
                    assert_eq!(env.backend.exec_count(bob_attempt), 1);
                    (bob_attempt, alice_order, alice_attempt)
                }
            },
        );
        assert_eq!(
            host.gate()
                .read_metered(loser_attempt, now_times(&env.machine))
                .unwrap(),
            None,
            "slot-blocked second attempt must hold no meter lease"
        );
        // Once the first unit finishes and settles, the slot frees and the second launches.
        run_serving(
            &mut host,
            &env.owner_sock,
            &env.seats_sock,
            &env.machine,
            |door| {
                let end = env.backend.finish_exited(winner_attempt, 1_500);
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
                assert!(
                    loser_running,
                    "once the first unit settles, the freed slot lets the second run"
                );
                assert_eq!(env.backend.exec_count(loser_attempt), 1);
            },
        );
        host.close();
    }

    // -------------------------------------------------------------------------
    // Finding 2: Multi-limit `PolicyChange` scope & active window filtering.
    // -------------------------------------------------------------------------
    {
        let env = HomeEnv::setup(true, 100, true);
        let (mut host, spy) = env.open_bound_with_spy();
        let other_place = Place {
            facet: Axis::One(test_id("other-facet")),
            ..env.place
        };
        let (alice_attempt, bob_attempt) = run_serving(
            &mut host,
            &env.owner_sock,
            &env.seats_sock,
            &env.machine,
            |door| {
                // Single PolicyChange containing matching + non-matching limits.
                let mut alice_auth = env.authority_limit(Some(env.alice.person), 50);
                alice_auth.windows = vec![
                    PolicyWindow {
                        label: "expired-tight".into(),
                        from: Moment(0),
                        until: Moment(100),
                        cap: 1,
                    },
                    PolicyWindow {
                        label: "active-window".into(),
                        from: Moment(0),
                        until: Moment(1_000_000_000),
                        cap: 40,
                    },
                ];

                let mut pause_bob = env.authority_limit(Some(env.bob.person), 50);
                pause_bob.kind = PolicyKind::Pause;

                let mut pause_expired = env.authority_limit(None, 50);
                pause_expired.kind = PolicyKind::Pause;
                pause_expired.from = Moment(0);
                pause_expired.until = Moment(100);

                let mut pause_other_place = env.authority_limit(None, 50);
                pause_other_place.kind = PolicyKind::Pause;
                pause_other_place.scope.place = other_place;

                let mut pause_other_line = env.authority_limit(None, 50);
                pause_other_line.kind = PolicyKind::Pause;
                pause_other_line.scope.line.provider = "other-provider".into();

                let mut ceiling_account = env.authority_limit(None, 1);
                ceiling_account.kind = PolicyKind::Ceiling;
                ceiling_account.scope.account = Some("other-account".into());

                let mut ceiling_other_place = env.authority_limit(None, 1);
                ceiling_other_place.kind = PolicyKind::Ceiling;
                ceiling_other_place.scope.place = other_place;

                let mut ceiling_expired = env.authority_limit(None, 1);
                ceiling_expired.kind = PolicyKind::Ceiling;
                ceiling_expired.from = Moment(0);
                ceiling_expired.until = Moment(100);

                let mut bob_wrong_place_auth = env.authority_limit(Some(env.bob.person), 50);
                bob_wrong_place_auth.scope.place = other_place;

                door.post_limits(
                    env.place,
                    "multi-limit-policy",
                    1,
                    vec![
                        alice_auth,
                        pause_bob,
                        pause_expired,
                        pause_other_place,
                        pause_other_line,
                        ceiling_account,
                        ceiling_other_place,
                        ceiling_expired,
                        bob_wrong_place_auth,
                    ],
                );

                let (_alice_order, alice_key, alice_attempt) = env.submit_bound_order(
                    door,
                    &env.alice,
                    env.alice_grant,
                    "multi-alice",
                    6_000,
                    1_000,
                );
                let (_bob_order, _bob_key, bob_attempt) = env.submit_bound_order(
                    door,
                    &env.bob,
                    env.bob_grant,
                    "multi-bob",
                    6_000,
                    1_000,
                );

                let mut alice_running = false;
                for _ in 0..25 {
                    door.step_loops(1, 100);
                    let seen = env.read_order_as_lead(door, &env.alice, &alice_key);
                    if seen
                        .attempts
                        .iter()
                        .any(|(_, a)| a.phase == AttemptPhase::Running)
                    {
                        alice_running = true;
                        break;
                    }
                }
                assert!(
                    alice_running,
                    "non-matching pauses/ceilings/expired windows must not block alice"
                );
                assert_eq!(env.backend.exec_count(alice_attempt), 1);
                assert_eq!(
                    env.backend.exec_count(bob_attempt),
                    0,
                    "bob must not be authorized by other-place/alice limits or pass bob pause"
                );
                (alice_attempt, bob_attempt)
            },
        );

        // Verify directly through `meter_quote` (via real `Gate::tick` ReadState) that ONLY
        // matching active limits enter `restrictions` (and bob is refused with `gate.meter_unavailable`).
        let cutoff = Moment(env.machine.now() + 6_000);
        let alice_frame = build_launch_frame(&env.fixture, alice_attempt, cutoff, 1_000, vec![]);
        let bob_frame = build_launch_frame(&env.fixture, bob_attempt, cutoff, 1_000, vec![]);
        spy.queue_probe("multi-alice", env.alice.person, env.place, alice_frame);
        spy.queue_probe("multi-bob", env.bob.person, env.place, bob_frame);
        env.machine.later(100);
        host.tick(TickBudget::default());

        let quote = spy
            .take_probe("multi-alice")
            .expect("alice quote succeeds under multi-limit policy");
        assert_eq!(
            quote.restrictions.len(),
            1,
            "expired, other-place, other-line, and account:Some limits must not enter restrictions"
        );
        assert_eq!(
            quote.restrictions[0].scope,
            MeterScope::Person(env.alice.person)
        );
        assert_eq!(
            quote.restrictions[0].cap, 40,
            "only active window cap (40) applies, never expired window cap (1)"
        );

        let bob_err = spy
            .take_probe("multi-bob")
            .expect_err("bob must be refused");
        assert_eq!(bob_err.word, Name::new("gate.meter_unavailable"));
        host.close();
    }

    // -------------------------------------------------------------------------
    // Finding 3: Cancelled order after `NoRoom` stays `Cancelled` in `gpu.order.bound`.
    // -------------------------------------------------------------------------
    {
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
                    "tight-cancel-policy",
                    1,
                    vec![
                        env.authority_limit(None, 100),
                        env.authority_limit(Some(env.alice.person), 3),
                    ],
                );
                let (order, caller_key, _attempt_key) = env.submit_bound_order(
                    door,
                    &env.alice,
                    env.alice_grant,
                    "cancel-after-no-room",
                    6_000,
                    1_000,
                );
                let mut saw_cap_full = false;
                for _ in 0..25 {
                    door.step_loops(1, 100);
                    let bound = env.read_bound_as_lead(door, &env.alice, order);
                    if matches!(
                        &bound.order.state.state,
                        OrderState::Open { blocked, .. }
                            if blocked.iter().any(|b| b.word == gpu_words::CAP_FULL)
                    ) {
                        saw_cap_full = true;
                        break;
                    }
                }
                assert!(saw_cap_full, "order must first suspend with CAP_FULL");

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

                // Even immediately after cancel (before loops clear suspension), `bound()` must
                // NOT overwrite state with `Open { blocked: [CAP_FULL] }`.
                let bound_imm = env.read_bound_as_lead(door, &env.alice, order);
                assert!(
                    bound_imm.order.cancelled.is_some(),
                    "cancel row recorded immediately"
                );
                assert!(
                    !matches!(bound_imm.order.state.state, OrderState::Open { .. }),
                    "cancelled order must not project stale NoRoom as Open(CAP_FULL), got {:?}",
                    bound_imm.order.state.state
                );

                let mut reached_cancelled = false;
                for _ in 0..25 {
                    door.step_loops(1, 100);
                    let seen = env.read_order_as_lead(door, &env.alice, &caller_key);
                    if seen.state.state == OrderState::Cancelled {
                        reached_cancelled = true;
                        break;
                    }
                }
                assert!(
                    reached_cancelled,
                    "order must close to OrderState::Cancelled"
                );

                let bound_final = env.read_bound_as_lead(door, &env.alice, order);
                assert_eq!(
                    bound_final.order.state.state,
                    OrderState::Cancelled,
                    "gpu.order.bound must preserve OrderState::Cancelled after NoRoom"
                );
                assert_eq!(env.backend.total_execs(), 0);
            },
        );
        host.close();
    }

    // -------------------------------------------------------------------------
    // Finding 4: Crash between `Journal::start` and `DurableState::save` recovery
    // for K1 pause stop, order cancel stop, and meter settlement.
    // -------------------------------------------------------------------------
    {
        let env = HomeEnv::setup(true, 100, true);
        let mut host = env.open_bound();
        let (_order1, caller_key1, attempt1) = run_serving(
            &mut host,
            &env.owner_sock,
            &env.seats_sock,
            &env.machine,
            |door| {
                door.post_limits(
                    env.place,
                    "crash-policy",
                    1,
                    vec![
                        env.authority_limit(None, 100),
                        env.authority_limit(Some(env.alice.person), 100),
                    ],
                );
                let (order, caller_key, attempt_key) = env.submit_bound_order(
                    door,
                    &env.alice,
                    env.alice_grant,
                    "crash-k1",
                    6_000,
                    1_000,
                );
                let mut running = false;
                for _ in 0..25 {
                    door.step_loops(1, 100);
                    if env
                        .read_order_as_lead(door, &env.alice, &caller_key)
                        .attempts
                        .iter()
                        .any(|(_, a)| a.phase == AttemptPhase::Running)
                    {
                        running = true;
                        break;
                    }
                }
                assert!(running, "crash-k1 attempt must reach Running");
                (order, caller_key, attempt_key)
            },
        );
        host.close();

        // Simulate crash between `Journal::start` and `DurableState::save`: delete `receipts.bin`.
        let receipts_path = env.fixture.state.join("receipts.bin");
        assert!(receipts_path.exists());
        fs::remove_file(&receipts_path).expect("remove receipts.bin to simulate crash");

        // Reopen: K1 pause must stop the recovered unit even though `receipts.bin` was missing.
        let mut host2 = env.open_bound();
        run_serving(
            &mut host2,
            &env.owner_sock,
            &env.seats_sock,
            &env.machine,
            |door| {
                door.wake_pause_note(env.place, "paused");
                let mut saw_stopping = false;
                for _ in 0..15 {
                    door.step_loops(1, 100);
                    let seen = env.read_order_as_lead(door, &env.alice, &caller_key1);
                    if seen
                        .attempts
                        .iter()
                        .any(|(_, a)| a.phase == AttemptPhase::Stopping)
                    {
                        saw_stopping = true;
                        break;
                    }
                }
                assert!(
                    env.backend.stop_count(attempt1) >= 1,
                    "recovered unit must obey K1 pause stop after receipts.bin loss"
                );
                assert!(saw_stopping, "recovered stopping unit must expose Stopping");
            },
        );
        host2.close();

        // Simulate a second receipts.bin loss right before the unit finishes: `reconcile_meters`
        // must poll the recovered placement key and settle via `finish_metered` (never stranded on Accepted).
        let _ = fs::remove_file(&receipts_path);
        let end1 = env.backend.finish_stopped(attempt1, 1_400);
        env.machine.at(end1.empty.0.saturating_add(100));
        let mut host3 = env.open_bound();
        run_serving(
            &mut host3,
            &env.owner_sock,
            &env.seats_sock,
            &env.machine,
            |door| {
                let mut ended = false;
                for _ in 0..20 {
                    door.step_loops(1, 100);
                    let seen = env.read_order_as_lead(door, &env.alice, &caller_key1);
                    if seen
                        .attempts
                        .iter()
                        .any(|(_, a)| a.phase == AttemptPhase::Ended)
                    {
                        ended = true;
                        break;
                    }
                }
                assert!(ended, "recovered unit must reach Ended");
                let line = door.read_line(env.line);
                assert_eq!(line.held, 0, "recovered unit hold must not strand");
                assert_eq!(line.spent, 2, "recovered unit measured 1400ms -> 2s");
            },
        );
        let r1 = host3
            .gate()
            .read_metered(attempt1, now_times(&env.machine))
            .unwrap()
            .expect("meter reading present");
        assert_eq!(
            r1.stage,
            MeterStage::Settled,
            "recovered unit meter hold must settle instead of stranding on Accepted"
        );

        // Also test order cancellation stop on a recovered running unit after receipts.bin loss.
        let (order2, caller_key2, attempt2) = run_serving(
            &mut host3,
            &env.owner_sock,
            &env.seats_sock,
            &env.machine,
            |door| {
                door.wake_pause_note(env.place, "resumed");
                let (order, caller_key, attempt_key) = env.submit_bound_order(
                    door,
                    &env.alice,
                    env.alice_grant,
                    "crash-cancel",
                    6_000,
                    1_000,
                );
                let mut running = false;
                for _ in 0..25 {
                    door.step_loops(1, 100);
                    if env
                        .read_order_as_lead(door, &env.alice, &caller_key)
                        .attempts
                        .iter()
                        .any(|(_, a)| a.phase == AttemptPhase::Running)
                    {
                        running = true;
                        break;
                    }
                }
                assert!(running, "crash-cancel attempt must reach Running");
                (order, caller_key, attempt_key)
            },
        );
        host3.close();
        fs::remove_file(&receipts_path).expect("remove receipts.bin before cancel");

        let mut host4 = env.open_bound();
        run_serving(
            &mut host4,
            &env.owner_sock,
            &env.seats_sock,
            &env.machine,
            |door| {
                let _: Value = env.alice.done(
                    door.seats,
                    env.place,
                    gpu_verbs::ORDER_CANCEL.as_str(),
                    json!(CancelArgs {
                        order: order2,
                        why: gpu_words::CANCELLED,
                        key: None,
                    }),
                );
                let mut saw_stopping = false;
                for _ in 0..15 {
                    door.step_loops(1, 100);
                    let seen = env.read_order_as_lead(door, &env.alice, &caller_key2);
                    if seen
                        .attempts
                        .iter()
                        .any(|(_, a)| a.phase == AttemptPhase::Stopping)
                    {
                        saw_stopping = true;
                        break;
                    }
                }
                assert!(
                    env.backend.stop_count(attempt2) >= 1,
                    "recovered unit must obey order cancel stop after receipts.bin loss"
                );
                assert!(
                    saw_stopping,
                    "recovered cancelled unit must expose Stopping"
                );
                let end2 = env.backend.finish_stopped(attempt2, 1_100);
                env.machine.at(end2.empty.0.saturating_add(100));
                let mut ended = false;
                for _ in 0..20 {
                    door.step_loops(1, 100);
                    if env
                        .read_order_as_lead(door, &env.alice, &caller_key2)
                        .attempts
                        .iter()
                        .any(|(_, a)| a.phase == AttemptPhase::Ended)
                    {
                        ended = true;
                        break;
                    }
                }
                assert!(ended);
            },
        );
        let r2 = host4
            .gate()
            .read_metered(attempt2, now_times(&env.machine))
            .unwrap()
            .expect("meter reading present");
        assert_eq!(r2.stage, MeterStage::Settled);
        host4.close();
    }

    // -------------------------------------------------------------------------
    // Finding 5: Local bound-launch validation refuses `gpu.invalid_binding` on
    // `Wait::No`, empty/multi `limits.machines`, and non-empty `ask.request.tools`
    // (and `rent_from: Some(_)` / `Wait::Open` cannot pass authorization).
    // -------------------------------------------------------------------------
    {
        let env = HomeEnv::setup(true, 100, true);
        let (mut host, spy) = env.open_bound_with_spy();
        let (wait_no_attempt, empty_machines_attempt, multi_machines_attempt, valid_attempt) =
            run_serving(
                &mut host,
                &env.owner_sock,
                &env.seats_sock,
                &env.machine,
                |door| {
                    // Keep policy absent during placement so `gpu.loop.place` commits placements
                    // without launching, then test `meter_quote` directly after posting policy.
                    let (_o1, _k1, a_wait_no) = env.submit_bound_order_custom(
                        door,
                        &env.alice,
                        env.alice_grant,
                        "bad-wait-no",
                        6_000,
                        1_000,
                        |_| {},
                        |args| args.wait = Wait::No,
                    );
                    let (_o2, _k2, a_empty_m) = env.submit_bound_order_custom(
                        door,
                        &env.alice,
                        env.alice_grant,
                        "bad-empty-machines",
                        6_000,
                        1_000,
                        |_| {},
                        |args| args.limits.machines.clear(),
                    );
                    let (_o3, _k3, a_multi_m) = env.submit_bound_order_custom(
                        door,
                        &env.alice,
                        env.alice_grant,
                        "bad-multi-machines",
                        6_000,
                        1_000,
                        |_| {},
                        |args| args.limits.machines.push(test_id("second-machine")),
                    );
                    let (o_ok, k_ok, a_ok) = env.submit_bound_order(
                        door,
                        &env.alice,
                        env.alice_grant,
                        "valid-for-tools-check",
                        6_000,
                        1_000,
                    );
                    // Wait until placements commit while policy is absent.
                    let mut all_placed = false;
                    for _ in 0..20 {
                        door.step_loops(1, 100);
                        let seen = env.read_order_as_lead(door, &env.alice, &k_ok);
                        if matches!(seen.state.state, OrderState::Placed { .. }) {
                            all_placed = true;
                            break;
                        }
                    }
                    assert!(
                        all_placed,
                        "orders must be placed before meter_quote checks"
                    );
                    let _ = o_ok;
                    assert_eq!(env.backend.total_execs(), 0);
                    door.post_limits(
                        env.place,
                        "binding-check-policy",
                        1,
                        vec![
                            env.authority_limit(None, 100),
                            env.authority_limit(Some(env.alice.person), 100),
                        ],
                    );
                    (a_wait_no, a_empty_m, a_multi_m, a_ok)
                },
            );

        let cutoff = Moment(env.machine.now() + 6_000);
        for (label, key, tools) in [
            ("wait-no", wait_no_attempt, vec![]),
            ("empty-machines", empty_machines_attempt, vec![]),
            ("multi-machines", multi_machines_attempt, vec![]),
            (
                "non-empty-tools",
                valid_attempt,
                vec![Tool {
                    name: "shell".into(),
                    version: "1".into(),
                }],
            ),
        ] {
            let frame = build_launch_frame(&env.fixture, key, cutoff, 1_000, tools);
            spy.queue_probe(label, env.alice.person, env.place, frame);
        }
        env.machine.later(100);
        host.tick(TickBudget::default());
        for label in [
            "wait-no",
            "empty-machines",
            "multi-machines",
            "non-empty-tools",
        ] {
            let err = spy.take_probe(label).unwrap_err();
            assert_eq!(
                err.word,
                gpu_words::INVALID_BINDING,
                "violation {label} must refuse with gpu.invalid_binding, got {err:?}"
            );
        }
        assert_eq!(env.backend.total_execs(), 0);
        host.close();
    }

    // -------------------------------------------------------------------------
    // Finding 7.2: Real `gpu.order.read` observations of `AttemptPhase::Asked`
    // and `AttemptPhase::Unconfirmed` (on `SendOutcome::Unknown` / uncertain start).
    // -------------------------------------------------------------------------
    {
        let env = HomeEnv::setup(false, 100, true);
        let mut host = env.open_bound();
        let (order_asked, attempt_asked, order_unconf, attempt_unconf) = run_serving(
            &mut host,
            &env.owner_sock,
            &env.seats_sock,
            &env.machine,
            |door| {
                door.post_limits(
                    env.place,
                    "phases-policy",
                    1,
                    vec![
                        env.authority_limit(None, 100),
                        env.authority_limit(Some(env.alice.person), 100),
                    ],
                );
                let (order_asked, _k1, attempt_asked) = env.submit_bound_order(
                    door,
                    &env.alice,
                    env.alice_grant,
                    "phase-asked",
                    6_000,
                    1_000,
                );
                let (order_unconf, _k2, attempt_unconf) = env.submit_bound_order(
                    door,
                    &env.alice,
                    env.alice_grant,
                    "phase-unconfirmed",
                    6_000,
                    1_000,
                );
                env.backend.set_uncertain_finished_with_output(
                    attempt_asked,
                    "out/result.txt",
                    b"asked-output\n",
                    1_200,
                );
                env.backend.set_uncertain_unknown(attempt_unconf);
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
                (order_asked, attempt_asked, order_unconf, attempt_unconf)
            },
        );

        let mut saw_asked = false;
        let mut saw_unconfirmed = false;
        for step in 0..80 {
            env.machine.later(100);
            host.tick(TickBudget::default());
            let seen_a =
                read_order_direct(&mut host, env.place, order_asked, &format!("read-a-{step}"));
            if seen_a
                .attempts
                .iter()
                .any(|(_, a)| a.phase == AttemptPhase::Asked)
            {
                saw_asked = true;
            }
            let seen_u = read_order_direct(
                &mut host,
                env.place,
                order_unconf,
                &format!("read-u-{step}"),
            );
            if seen_u
                .attempts
                .iter()
                .any(|(_, a)| a.phase == AttemptPhase::Unconfirmed)
            {
                saw_unconfirmed = true;
            }
            if saw_asked && saw_unconfirmed {
                break;
            }
        }
        assert!(
            saw_asked,
            "gpu.order.read must expose AttemptPhase::Asked before output collection ends it"
        );
        assert!(
            saw_unconfirmed,
            "gpu.order.read must expose AttemptPhase::Unconfirmed on uncertain launch"
        );

        // Reconcile the uncertain attempt back to Running -> Ended and settle both.
        env.backend
            .set_observation(attempt_unconf, Observation::Live);
        let mut unconf_running = false;
        for step in 0..40 {
            env.machine.later(100);
            host.tick(TickBudget::default());
            let seen_u = read_order_direct(
                &mut host,
                env.place,
                order_unconf,
                &format!("read-ur-{step}"),
            );
            if seen_u
                .attempts
                .iter()
                .any(|(_, a)| a.phase == AttemptPhase::Running)
            {
                unconf_running = true;
                break;
            }
        }
        assert!(
            unconf_running,
            "uncertain attempt must reconcile to Running once backend reports Live"
        );
        let end_u = env.backend.finish_exited(attempt_unconf, 1_300);
        env.machine.at(end_u.empty.0.saturating_add(2_000));
        let mut both_ended = false;
        for step in 0..40 {
            env.machine.later(100);
            host.tick(TickBudget::default());
            let seen_a = read_order_direct(
                &mut host,
                env.place,
                order_asked,
                &format!("read-ae-{step}"),
            );
            let seen_u = read_order_direct(
                &mut host,
                env.place,
                order_unconf,
                &format!("read-ue-{step}"),
            );
            if seen_a
                .attempts
                .iter()
                .any(|(_, a)| a.phase == AttemptPhase::Ended)
                && seen_u
                    .attempts
                    .iter()
                    .any(|(_, a)| a.phase == AttemptPhase::Ended)
            {
                both_ended = true;
                break;
            }
        }
        assert!(
            both_ended,
            "both Asked and Unconfirmed attempts must end cleanly"
        );
        let ra = host
            .gate()
            .read_metered(attempt_asked, now_times(&env.machine))
            .unwrap()
            .expect("asked meter reading");
        let ru = host
            .gate()
            .read_metered(attempt_unconf, now_times(&env.machine))
            .unwrap()
            .expect("unconfirmed meter reading");
        assert_eq!(ra.stage, MeterStage::Settled);
        assert_eq!(ru.stage, MeterStage::Settled);
        host.close();
    }
}
