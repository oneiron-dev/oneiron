//! seat-measures-again-before-exec: the home's normal service publishes this node's own reading in
//! the units the admission check compares, and a unit is measured for once more right before it
//! runs. The kernel's files are text of the kernel's own form in a folder of the test, the service
//! manager is a controlled `Backend`; the Gate, the host, the packs, the loops, the meter and both
//! journals are the real ones.

use core_gate::core_body::part_a::scope as core_scope;
use core_gate::core_body::part_b::line::{LineArgs, LineSeen};
use core_gate::meter::Stage as MeterStage;
use core_gate::tick::TickBudget;
use core_gate::types::{CallAnswer, CallId, Times};
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::{SettingPlace, SlotValue, Value as SettingValue};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActInput, ContentHash, FormWalker as _, WorkTry};
use host_home as _;
use host_job_unit::{
    Backend, Cause, End as UnitEnd, Error as UnitError, JobControl, Observation, Plan,
};
use host_node::outside::job_journal::{self, Record, State as JournalState};
use host_node::outside::local_scope::measure::Node;
use host_node::outside::local_scope::{self, LocalScope, UNIT, UnitSpec};
use host_node::program::Linked;
use host_node::{Host, Opening, door};
use pack_budget_presets::policy::{
    Change as PolicyChange, Class as PolicyClass, Kind as PolicyKind, Limit as PolicyLimit,
    LineKey, Scope as PolicyScope,
};
use pack_gpu_jobs::fleet::admission::READER_BOUND;
use pack_gpu_jobs::fleet::snapshot::{Sample, Snapshot};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{fleet, keys as gpu_keys, verbs as gpu_verbs, words as gpu_words};
use pack_notes::forms as note_forms;
use pack_tasks::forms as task_forms;
use proofs_host::Machine;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

const WORKER_ACCOUNT: &str = "worker-acct";
const LINE_CAP: u64 = 10_000;

fn test_id(label: &str) -> Id {
    Id::of(Purpose::new("test.seat_measures"), &[label.as_bytes()])
}

fn make_protected_dir(path: &Path) {
    fs::create_dir_all(path).expect("create protected dir");
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).expect("chmod 0700");
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The kernel's files this node reads its load from. Every other window, the `full` line and the
/// memory that is merely free say something else, so a reader of the wrong figure shows.
#[derive(Clone)]
struct Kernel {
    root: PathBuf,
}

impl Kernel {
    fn quiet(root: PathBuf) -> Self {
        fs::create_dir_all(root.join("pressure")).expect("the pressure folder");
        fs::write(root.join("loadavg"), "26.5 26.95 28.63 3/912 77\n").expect("loadavg");
        let kernel = Self { root };
        kernel.stalled("16.73");
        kernel.available(116_645_408);
        kernel
    }

    fn node(&self) -> Node {
        Node::at(&self.root)
    }

    /// The five-minute share of time stalled on I/O; the CPU and the memory stay below it.
    fn stalled(&self, io: &str) {
        for (part, avg300) in [("cpu", "4.01"), ("memory", "0.00"), ("io", io)] {
            let text = format!(
                "some avg10=99.00 avg60=98.00 avg300={avg300} total=5\n\
                 full avg10=97.00 avg60=96.00 avg300=95.00 total=4\n"
            );
            fs::write(self.root.join("pressure").join(part), text).expect("a pressure file");
        }
    }

    fn available(&self, kib: u64) {
        let text = format!(
            "MemTotal:       131989244 kB\nMemFree:            1024 kB\nMemAvailable:   {kib} kB\n"
        );
        fs::write(self.root.join("meminfo"), text).expect("meminfo");
    }
}

type Once = Box<dyn FnOnce() + Send>;

/// The controlled service manager: it notes every step and runs nothing.
#[derive(Default)]
struct ControlledBackend {
    steps: Mutex<Vec<(Id, &'static str)>>,
    plans: Mutex<BTreeMap<Id, Plan>>,
    ends: Mutex<BTreeMap<Id, UnitEnd>>,
    /// What happens to the node while the next unit is prepared.
    while_arming: Mutex<Option<Once>>,
    /// While set, `disarm` cannot tell whether the unit is gone.
    in_doubt: Mutex<bool>,
}

impl ControlledBackend {
    fn note(&self, plan: &Plan, step: &'static str) {
        locked(&self.steps).push((plan.request.key, step));
    }

    fn steps_of(&self, key: Id) -> Vec<&'static str> {
        let steps = locked(&self.steps);
        steps
            .iter()
            .filter(|(of, _)| *of == key)
            .map(|(_, step)| *step)
            .collect()
    }

    fn execs(&self, key: Id) -> usize {
        self.steps_of(key)
            .iter()
            .filter(|step| **step == "exec")
            .count()
    }

    fn finish(&self, key: Id, after_ms: u64) {
        let plan = locked(&self.plans)[&key].clone();
        let end = UnitEnd {
            key,
            unit: plan.unit,
            start: plan.start,
            empty: Moment(plan.start.0 + after_ms),
            cause: Cause::Exited,
            exit: Some(0),
            release: Id::of(Purpose::new("test.unit.release"), &[key.as_bytes()]),
        };
        locked(&self.ends).insert(key, end);
    }
}

impl Backend for ControlledBackend {
    fn isolate(&self, plan: &Plan) -> Result<(), UnitError> {
        self.note(plan, "isolate");
        Ok(())
    }

    fn arm(&self, plan: &Plan, _: &Path) -> Result<(), UnitError> {
        self.note(plan, "arm");
        if let Some(happens) = locked(&self.while_arming).take() {
            happens();
        }
        Ok(())
    }

    fn exec(&self, plan: &Plan) -> Result<(), UnitError> {
        self.note(plan, "exec");
        locked(&self.plans).insert(plan.request.key, plan.clone());
        Ok(())
    }

    fn observe(&self, plan: &Plan) -> Result<Observation, UnitError> {
        let key = plan.request.key;
        if let Some(end) = locked(&self.ends).get(&key) {
            return Ok(Observation::Empty(end.clone()));
        }
        let ran = locked(&self.plans).contains_key(&key);
        Ok(if ran {
            Observation::Live
        } else {
            Observation::Unknown
        })
    }

    fn stop(&self, plan: &Plan) -> Result<(), UnitError> {
        self.note(plan, "stop");
        Ok(())
    }

    fn disarm(&self, plan: &Plan) -> Result<(), UnitError> {
        self.note(plan, "disarm");
        if *locked(&self.in_doubt) {
            return Err(UnitError::Unknown);
        }
        Ok(())
    }
}

fn opening_of(machine: &Machine) -> Opening {
    let mut opening = machine.opening();
    let packs = linked_home_packs();
    opening.compiled = packs.compiled;
    opening.bodies = packs.bodies;
    opening.forms = packs.forms;
    opening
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

    fn open_asks(&self) -> Vec<Value> {
        let reply = self.owner_call("checkin.open_asks", None, Value::Null);
        assert_eq!(reply["result"]["answer"], "done", "open_asks: {reply}");
        let asks = reply["result"]["output"].as_array();
        asks.cloned().unwrap_or_default()
    }

    /// Whether every launch waits for the Owner's go before the host is asked.
    fn launches_ask(&self, owner: Id, mode: &str) {
        let row = json!({
            "id": test_id("mode-launch"),
            "about": {"Effect": "linux-scope.host.launch"},
            "at": "Vault",
            "whom": "Everyone",
            "mode": mode,
            "author": {"PolicyHolder": owner},
        });
        let _: Value = self.owner_done("checkin.write_mode_row", None, json!({"Put": row}));
    }

    fn approve_all_open_asks(&self) {
        for ask in self.open_asks() {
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
    kernel: Kernel,
    place: Place,
    owner_sock: PathBuf,
    seats_sock: PathBuf,
    machine_id: Id,
    owner_person: Id,
    room: Id,
    line: LineId,
    alice: Seat,
    carrier: Seat,
    alice_grant: Id,
}

impl HomeEnv {
    /// The home as its program opens it, but for the kernel's files and the service manager.
    fn open(&self, node: Node) -> Host {
        let mut opening = opening_of(&self.machine);
        let backend = self.backend.clone();
        local_scope::install_measured(&mut opening, self.scope(), backend, node)
            .expect("the measured scope installs");
        proofs_host::open(opening)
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

    fn setup() -> Self {
        let machine = Machine::new();
        machine.at(10_000);
        let fixture = MirrorFixture::create(machine.folder());
        let backend = Arc::new(ControlledBackend::default());
        let kernel = Kernel::quiet(machine.folder().join("kernel"));
        let place = Place::whole_world(test_id("world-home"));
        let owner_sock = machine.folder().join("owner.door");
        let seats_sock = machine.folder().join("seats.door");

        let (machine_id, owner_person) = {
            let host = proofs_host::open(opening_of(&machine));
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
        let mut opening = opening_of(&machine);
        local_scope::install_measured(&mut opening, fresh_scope, backend.clone(), kernel.node())
            .expect("the measured scope installs on a fresh vault");
        let mut host = proofs_host::open(opening);

        let (room, line, alice, carrier, alice_grant) =
            run_serving(&mut host, &owner_sock, &seats_sock, &machine, |door| {
                for pack in ["talk", "notes", "tasks", "budget", "gpu", "linux-scope"] {
                    door.install_pack(pack);
                }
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
                let carrier = door.enrol_seat("carrier", machine.folder());

                let room: Id = door.owner_done("scope.make_room", Some(place), Value::Null);
                for who in [alice.person, carrier.person] {
                    let add = core_scope::RoomAdd {
                        room,
                        who,
                        history: core_scope::History::Full,
                        role: None,
                    };
                    let _: Value = door.owner_done("scope.add_to_room", Some(place), json!(add));
                }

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
                    SettingValue::Int(LINE_CAP as i64),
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
                let maxima = BTreeMap::from([(line.0, LINE_CAP)]);
                let alice_grant = door.give_grant(
                    alice.holder.clone(),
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

                // The one power this machine reports its own readings under.
                door.give_grant(
                    json!(Holder::machine(machine_id)),
                    &[fleet::REPORT],
                    json!({"At": place}),
                    BTreeMap::new(),
                );
                let here = SettingPlace::Machine(machine_id);
                let filler = SettingValue::Text("linux-scope".into());
                door.set_setting(gpu_keys::SCOPE_FILLED_BY, here.clone(), filler);
                let on = SettingValue::Name(Name::new("on"));
                door.set_setting(gpu_keys::MACHINE_EXECUTION, here, on);

                (room, line, alice, carrier, alice_grant)
            });
        host.close();

        Self {
            machine,
            fixture,
            backend,
            kernel,
            place,
            owner_sock,
            seats_sock,
            machine_id,
            owner_person,
            room,
            line,
            alice,
            carrier,
            alice_grant,
        }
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

    /// One full bound order of the lead; returns the order.
    fn submit_bound_order(&self, door: &DoorClient<'_>, tag: &str, cutoff_ms: u64) -> Id {
        let (lead, lead_grant, grace_ms) = (&self.alice, self.alice_grant, 1_000);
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

        let waits_until = self.machine.now() + cutoff_ms + 600_000;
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
            wait: Wait::Until(Moment(waits_until)),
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
            deadline: Moment(waits_until + cutoff_ms),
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
        redeemed.order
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

/// The home under test with one reader of its load, and the ticks that drive it.
struct Rig {
    env: HomeEnv,
    host: Option<Host>,
    /// Tells the calls of one test apart.
    asked: u32,
}

impl Rig {
    fn open() -> Self {
        let env = HomeEnv::setup();
        let host = env.open(env.kernel.node());
        let mut rig = Self {
            env,
            host: Some(host),
            asked: 0,
        };
        rig.at_the_door(|env, door| {
            let person = Some(env.alice.person);
            let limits = [None, person].map(|who| env.authority_limit(who, LINE_CAP));
            door.post_limits(env.place, "home-policy", 1, limits.to_vec());
        });
        rig
    }

    fn host(&mut self) -> &mut Host {
        self.host.as_mut().expect("an open host")
    }

    fn reopen(&mut self, node: Node) {
        self.host.take().expect("an open host").close();
        self.host = Some(self.env.open(node));
    }

    fn at_the_door<T>(&mut self, f: impl FnOnce(&HomeEnv, &DoorClient<'_>) -> T) -> T {
        let host = self.host.as_mut().expect("an open host");
        let env = &self.env;
        let (owner, seats) = (&env.owner_sock, &env.seats_sock);
        run_serving(host, owner, seats, &env.machine, |door| f(env, door))
    }

    /// One tick of the host, `ms` later.
    fn tick(&mut self, ms: u64) {
        self.env.machine.later(ms);
        self.host().tick(TickBudget::default());
    }

    /// Ticks `ms` apart until `found` answers, at most `most` times.
    fn until<T>(
        &mut self,
        ms: u64,
        most: usize,
        what: &str,
        mut found: impl FnMut(&mut Self) -> Option<T>,
    ) -> T {
        for _ in 0..most {
            if let Some(answer) = found(self) {
                return answer;
            }
            self.tick(ms);
        }
        panic!("never in {most} ticks of {ms} ms: {what}");
    }

    fn row<T: serde::Serialize + DeserializeOwned>(&mut self, kind: Name) -> Option<(Id, T)> {
        let key = RowKey::by_id(kind, self.env.machine_id);
        let row = self.host().gate().store_snapshot().get(&key)?;
        Some((row.stamp.who, row.read_in_form().expect("a stored reading")))
    }

    /// The published reading, once one was taken at `since` or later.
    fn published(&mut self, since: u64) -> Snapshot {
        self.until(1_000, 95, "a published reading", |rig| {
            let (_, head) = rig.row::<Snapshot>(fleet::HEAD)?;
            (head.stamp.at.0 >= since).then_some(head)
        })
    }

    fn order(&mut self, tag: &str, cutoff_ms: u64) -> Id {
        self.at_the_door(|env, door| env.submit_bound_order(door, tag, cutoff_ms))
    }

    fn read(&mut self, order: Id) -> OrderSeen {
        self.asked += 1;
        let place = self.env.place;
        let call = CallId(test_id(&format!("read-{}", self.asked)));
        let args = postcard::to_allocvec(&OrderRef { order }).expect("an order");
        let input = ActInput {
            args,
            ..ActInput::default()
        };
        let verb = gpu_verbs::ORDER_READ;
        let answer = self
            .host()
            .call_with_this_machines_key(call, verb, input.encode(), place);
        match answer.expect("the Owner's key") {
            CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("an order"),
            other => panic!("gpu.order.read: {other:?}"),
        }
    }

    fn attempt(&mut self, order: Id, n: u16) -> Option<AttemptRow> {
        let seen = self.read(order);
        let mut attempts = seen.attempts.into_iter();
        attempts.find(|(of, _)| *of == n).map(|(_, row)| row)
    }

    fn stage(&mut self, key: Id) -> Option<MeterStage> {
        let now = now_times(&self.env.machine);
        let reading = self
            .host()
            .gate()
            .read_metered(key, now)
            .expect("the meter");
        reading.map(|reading| reading.stage)
    }

    /// Ticks until the `n`th try of `order` runs, and answers its key.
    fn running(&mut self, order: Id, n: u16, ms: u64, most: usize) -> Id {
        self.until(ms, most, "a running unit", |rig| {
            let row = rig.attempt(order, n)?;
            (row.phase == AttemptPhase::Running).then_some(row.key)
        })
    }

    /// A new order whose launch is written down and held for its amount, and not sent yet.
    fn asked_not_sent(&mut self, tag: &str) -> (Id, Id) {
        let order = self.order(tag, 300_000);
        let key = attempt_key(order, 1);
        self.until(100, 60, "a launch written and not sent", |rig| {
            (rig.stage(key) == Some(MeterStage::Intended)).then_some(())
        });
        assert_eq!(self.env.backend.steps_of(key), Vec::<&str>::new());
        (order, key)
    }

    fn journalled(&self, key: Id) -> Option<Record> {
        let journal = self.env.fixture.state.join("journal");
        job_journal::committed(&journal, key).expect("the job journal")
    }

    /// The whole of a refusal at the release: the order hears `word`, nothing ran, the amount is
    /// given back in full, the key is closed with its one end, and `live` runs on untouched.
    fn barred(&mut self, order: Id, key: Id, word: &Name, live: (Id, Id)) {
        let end = self.until(200, 100, "a refused start", |rig| {
            rig.attempt(order, 1)?.end
        });
        let refused = End {
            cause: word.clone(),
            occupied_ms: 0,
            exit: None,
            checkpoint: None,
        };
        assert_eq!(end, refused);
        assert_eq!(self.env.backend.execs(key), 0, "{word}: nothing ran");
        self.until(1_000, 60, "the amount given back", |rig| {
            (rig.stage(key) == Some(MeterStage::Settled)).then_some(())
        });
        let record = self.journalled(key).expect("the refused job's record");
        assert_eq!((record.state, record.lease), (JournalState::Closed, None));
        let units = JobControl::open(&self.env.fixture.state.join("units")).expect("the units");
        let end = units.end(key).expect("the unit journal").expect("one end");
        assert_eq!((end.cause, end.empty), (Cause::Barred, end.start));
        assert_eq!(units.barred(key).expect("the word").as_ref(), Some(word));

        let (live_order, live_key) = live;
        let row = self.attempt(live_order, 1).expect("the live try");
        assert_eq!((row.phase, row.end), (AttemptPhase::Running, None));
        let record = self.journalled(live_key).expect("the live job's record");
        assert_eq!(record.state, JournalState::Running);
        assert_eq!(record.lease, Some(live_key));
        let steps = self.env.backend.steps_of(live_key);
        assert_eq!(steps, ["isolate", "arm", "exec"], "never stopped");
        assert_eq!(self.held(), 3_000, "only the live job's amount is held");
    }

    fn held(&mut self) -> u64 {
        self.at_the_door(|env, door| door.read_line(env.line).held)
    }

    /// The refused order is not lost: once the node is quiet its next try runs, once.
    fn runs_after_all(&mut self, order: Id) {
        let again = self.running(order, 2, 1_000, 200);
        assert_eq!(again, attempt_key(order, 2));
        assert_eq!(self.env.backend.execs(again), 1);
        assert_eq!(self.env.backend.execs(attempt_key(order, 1)), 0);
        self.env.backend.finish(again, 1_000);
        self.until(1_000, 60, "the second try's end", |rig| {
            rig.attempt(order, 2)?.end
        });
        self.until(1_000, 60, "its amount settled", |rig| {
            (rig.stage(again) == Some(MeterStage::Settled)).then_some(())
        });
        let since = self.env.machine.now();
        self.published(since);
    }

    /// The Owner's own signed value of one of this machine's marks, with no tick in between.
    fn mark(&mut self, key: Name, value: i64) {
        self.asked += 1;
        let call = CallId(test_id(&format!("mark-{}", self.asked)));
        let slot = SlotValue {
            key,
            place: SettingPlace::Machine(self.env.machine_id),
            value: SettingValue::Int(value),
        };
        let place = self.env.place;
        let verb = Name::new("setting.set");
        let text = json!(slot).to_string();
        let args = self.host().forms().args(&verb, &text, None);
        let input = ActInput {
            args: args.expect("a known verb").expect("a slot"),
            ..ActInput::default()
        };
        let answer = self
            .host()
            .call_with_this_machines_key(call, verb, input.encode(), place);
        let answer = answer.expect("the Owner's key");
        assert!(matches!(answer, CallAnswer::Done { .. }), "{answer:?}");
    }
}

fn attempt_key(order: Id, n: u16) -> Id {
    let purpose = pack_gpu_jobs::purposes::ATTEMPT_KEY;
    Id::of(purpose, &[order.as_bytes(), &n.to_be_bytes()])
}

fn every(ms: u64) -> SettingValue {
    let first = None;
    Trigger::Every {
        period_ms: ms,
        first,
    }
    .to_value()
}

#[test]
fn normal_service_reports_real_units() {
    let mut rig = Rig::open();
    let machine = rig.env.machine_id;

    // The machine itself reports, and the pack's own job publishes what it read: the worst of the
    // three five-minute shares in thousandths rounded up, memory in MiB of one reading.
    let head = rig.published(0);
    let (reporter, told) = rig.row::<Sample>(fleet::PENDING).expect("the report");
    assert_eq!((reporter, &told.stamp), (machine, &head.stamp));
    assert_eq!(head.load.pressure, Some(168));
    assert_eq!(head.load.load_milli, Some(26_500));
    let ram = head.load.ram.as_ref().expect("a memory reading");
    assert_eq!((ram.total, ram.free, ram.leased), (128_895, 113_911, 0));
    assert!(head.load.running.is_empty());

    // The offer says that this scope measures, so the pack asks for a reading before every order.
    let (seen, offers): (Value, Vec<MachineSeen>) = rig.at_the_door(|env, door| {
        let place = Some(env.place);
        let page = json!((machine, 0, 8));
        (
            door.owner_done(fleet::INVENTORY.as_str(), place, page),
            door.owner_done(gpu_verbs::MACHINE_LIST.as_str(), place, Value::Null),
        )
    });
    assert_eq!(seen["load"]["pressure"], 168, "{seen}");
    let offer = offers.iter().find(|seen| seen.machine == machine);
    let bounds = &offer.expect("this machine's offer").offer.facts.bounds;
    assert!(bounds.contains(&READER_BOUND), "{bounds:?}");

    // Work passes on that reading, and the next one carries the live key beside what the kernel
    // says: the booked memory is told apart, not taken off a second time.
    let first = rig.order("first", 3_000_000);
    let live = rig.running(first, 1, 100, 60);
    let since = rig.env.machine.now();
    rig.env.kernel.available(116_000_000);
    let head = rig.published(since);
    let ram = head.load.ram.as_ref().expect("a memory reading");
    assert_eq!((ram.total, ram.free, ram.leased), (128_895, 113_281, 64));
    let running: Vec<Id> = head.load.running.iter().map(|(key, _)| *key).collect();
    assert_eq!(running, [live]);

    // At the pack's own cadence the two loops and the publishing job share every tick, and the
    // loops come first. Readings go on being published and work goes on passing.
    rig.at_the_door(|_, door| {
        for key in [
            gpu_keys::LOOP_PLACE_EVERY,
            gpu_keys::LOOP_SERVE_EVERY,
            fleet::EVERY,
        ] {
            door.set_setting(key.clone(), SettingPlace::Vault, every(31_000));
            door.set_setting(key, SettingPlace::Vault, every(30_000));
        }
    });
    for tag in ["second", "third"] {
        let order = rig.order(tag, 60_000);
        let key = rig.running(order, 1, 1_000, 100);
        assert_eq!(rig.env.backend.execs(key), 1);
        rig.env.backend.finish(key, 1_000);
        let since = rig.env.machine.now();
        rig.published(since);
    }

    // The program's own reader says what this kernel says. The closed host's last head may carry
    // this very moment, so the clock moves on: a head from here on is the reopened host's.
    rig.reopen(Node::proc());
    rig.env.machine.later(1);
    let since = rig.env.machine.now();
    let head = rig.published(since);
    match fs::read_to_string("/proc/meminfo") {
        Ok(kernel) => {
            let total = kernel
                .lines()
                .find_map(|line| line.strip_prefix("MemTotal:"));
            let total =
                total.and_then(|rest| rest.split_ascii_whitespace().next()?.parse::<u64>().ok());
            let ram = head.load.ram.expect("this kernel's memory");
            assert_eq!(Some(ram.total), total.map(|kib| kib / 1024));
            assert!(ram.free > 0 && ram.free <= ram.total);
        }
        Err(error)
            if !cfg!(target_os = "linux") && error.kind() == std::io::ErrorKind::NotFound =>
        {
            assert!(head.load.ram.is_none());
            assert!(head.load.unheld_mib.is_none());
        }
        Err(error) => panic!("kernel memory: {error}"),
    }
    let stalls = fs::read_to_string("/proc/pressure/io").is_ok();
    assert_eq!(head.load.pressure.is_some(), stalls);
    assert!(head.load.pressure.is_none_or(|share| share <= 1_000));
    rig.host.take().expect("an open host").close();
}

#[test]
fn late_pressure_bars_release() {
    let mut rig = Rig::open();
    // The Owner's marks: with none set, no reading bars a start.
    rig.mark(gpu_keys::MACHINE_PRESSURE_HIGH_PERMILLE, 900);
    rig.mark(gpu_keys::MACHINE_FREE_FLOOR_PERMILLE, 100);
    let kernel = rig.env.kernel.clone();
    rig.published(0);
    let first = rig.order("live", 3_000_000);
    let live = (first, rig.running(first, 1, 100, 60));

    // The pressure rises after the pack asked and before the host is told: nothing is prepared.
    let (order, key) = rig.asked_not_sent("late");
    let rose = rig.env.machine.now();
    kernel.stalled("90.01");
    rig.barred(order, key, &gpu_words::PRESSURE_HIGH, live);
    assert_eq!(rig.env.backend.steps_of(key), ["disarm"]);
    // The issuer hears of it at once, and the live key is still in the reading.
    let head = rig.published(rose);
    assert_eq!(head.load.pressure, Some(901));
    assert!(head.load.running.iter().any(|(of, _)| *of == live.1));
    // At the mark itself work passes.
    kernel.stalled("90.00");
    rig.runs_after_all(order);
    kernel.stalled("16.73");

    // It rises while the unit is prepared: armed, measured again, taken back.
    let (order, key) = rig.asked_not_sent("while-prepared");
    let rises = kernel.clone();
    let rise: Once = Box::new(move || rises.stalled("95.00"));
    *locked(&rig.env.backend.while_arming) = Some(rise);
    rig.barred(order, key, &gpu_words::PRESSURE_HIGH, live);
    assert_eq!(rig.env.backend.steps_of(key), ["isolate", "arm", "disarm"]);
    kernel.stalled("16.73");
    rig.runs_after_all(order);

    // The host cannot tell at first that the armed unit is gone: the key stays booked, never lost
    // and never run, until it can.
    let (order, key) = rig.asked_not_sent("cannot-tell");
    let falls = kernel.clone();
    let fall: Once = Box::new(move || falls.available(13_000_000));
    *locked(&rig.env.backend.while_arming) = Some(fall);
    *locked(&rig.env.backend.in_doubt) = true;
    rig.until(100, 10, "a unit in doubt", |rig| rig.journalled(key));
    for _ in 0..5 {
        let record = rig.journalled(key).expect("the job in doubt");
        let booked = (record.state, record.lease);
        assert_eq!(booked, (JournalState::Uncertain, Some(key)));
        rig.tick(200);
    }
    *locked(&rig.env.backend.in_doubt) = false;
    rig.barred(order, key, &gpu_words::FREE_MEMORY_LOW, live);
    let steps = rig.env.backend.steps_of(key);
    assert_eq!(steps[..2], ["isolate", "arm"]);
    assert!(steps[2..].iter().all(|step| *step == "disarm"), "{steps:?}");
    kernel.available(116_645_408);
    rig.runs_after_all(order);

    // A launch held over a stop of the host is measured for when it is taken up again.
    let (order, key) = rig.asked_not_sent("held");
    kernel.stalled("100.00");
    rig.reopen(kernel.node());
    rig.barred(order, key, &gpu_words::PRESSURE_HIGH, live);
    kernel.stalled("16.73");
    rig.runs_after_all(order);

    // A launch held for the Owner's go passed the pack's own check before it waited. It is measured
    // for when the go resumes it.
    rig.at_the_door(|env, door| door.launches_ask(env.owner_person, "AlwaysAsk"));
    let order = rig.order("resumed", 300_000);
    let key = attempt_key(order, 1);
    rig.until(100, 60, "a launch held for the Owner's go", |rig| {
        let asks = rig.at_the_door(|_, door| door.open_asks());
        (!asks.is_empty()).then_some(())
    });
    assert_eq!(rig.env.backend.steps_of(key), Vec::<&str>::new());
    kernel.stalled("100.00");
    rig.at_the_door(|env, door| {
        door.launches_ask(env.owner_person, "NeverAsk");
        door.approve_all_open_asks();
    });
    rig.barred(order, key, &gpu_words::PRESSURE_HIGH, live);
    kernel.stalled("16.73");
    rig.runs_after_all(order);

    // The mark is the one that stands on this machine at the release, not the one of the asking.
    let (order, key) = rig.asked_not_sent("stricter-mark");
    rig.mark(gpu_keys::MACHINE_PRESSURE_HIGH_PERMILLE, 167);
    rig.barred(order, key, &gpu_words::PRESSURE_HIGH, live);
    rig.mark(gpu_keys::MACHINE_PRESSURE_HIGH_PERMILLE, 168);
    rig.runs_after_all(order);

    // A share the kernel no longer tells is no reading, and none opens the machine.
    let (order, key) = rig.asked_not_sent("untold");
    fs::remove_file(kernel.root.join("pressure/cpu")).expect("the CPU's share");
    rig.barred(order, key, &gpu_words::PRESSURE_UNKNOWN, live);
    rig.host.take().expect("an open host").close();
}
