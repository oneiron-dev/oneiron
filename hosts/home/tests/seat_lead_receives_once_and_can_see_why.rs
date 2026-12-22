//! End-to-end integration tests for `seat-lead-receives-once-and-can-see-why`:
//! proves the complete one-home chain (K5, stand-in lead dispatch, A2 handoff, J4 detached CPU
//! fixture + H8 home metering, H7 terminal result + A3 return delivery, and the next real kit
//! opening with durable intake, keyed acknowledgement, descending report paging, handover, and
//! strict seat scoping) using the freshly built `oneiron` executable over the actual door.

use core_gate::types::{Clock, Times};
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder, powers, roles};
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::{SettingPlace, Value as SettingValue};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::{ContentHash, FormWalker, WorkTry};
use host_home as _;
use host_job_unit::{Backend, Cause, End as UnitEnd, Error as UnitError, Observation, Plan};
use host_node::detached::{Completion, Dispatch, Product};
use host_node::outside::local_scope::{self, LocalScope, UNIT, UnitSpec};
use host_node::program::Linked;
use host_node::{Host, Opening, door};
use pack_budget_presets::policy::{
    Change as PolicyChange, Class as PolicyClass, Kind as PolicyKind, Limit as PolicyLimit,
    LineKey, Scope as PolicyScope,
};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{keys as gpu_keys, verbs as gpu_verbs, words as gpu_words};
use pack_model_routing::forms::{
    CacheWindows, CallKind, Locality, LoginHandle, Model, OfferRow, PaidBy, Provider, RowsChanged,
};
use pack_model_routing::{keys as model_keys, verbs as model_verbs};
use pack_model_wire::Wire;
use pack_notes::forms as note_forms;
use pack_talk::forms::{
    Addressed, End as TalkEnd, PartArgs, PostArgs, ReadRoomArgs, RoomPage, TurnPlacing,
};
use pack_talk::verbs as talk_verbs;
use pack_tasks::forms as task_forms;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tempfile::TempDir;

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const WORKER_ACCOUNT: &str = "worker-acct";
const COMPANY: &str = "pine";
const POLL: Duration = Duration::from_millis(50);
const TIMEOUT: Duration = Duration::from_secs(45);

fn test_id(label: &str) -> Id {
    Id::of(Purpose::new("test.lead_receives_once"), &[label.as_bytes()])
}

fn chmod(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod");
}

fn make_protected_dir(path: &Path) {
    fs::create_dir_all(path).expect("create protected dir");
    chmod(path, 0o700);
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock")
        .as_millis() as u64
}

fn decode_hex_id(v: &Value) -> Id {
    let s = v.as_str().expect("hex id string");
    Id::from_stored(&hex::decode_vec(s).expect("valid hex")).expect("valid id")
}

/// Controllable clock for tests: normally tracks real wall time (matching `oneiron host clock`),
/// and can optionally be pinned to a fixed moment to produce simultaneous finishes or advance
/// query time without wall sleeps.
struct SharedClock {
    pinned: AtomicU64,
    offset: AtomicU64,
}

impl SharedClock {
    fn wall() -> Arc<Self> {
        Arc::new(Self {
            pinned: AtomicU64::new(0),
            offset: AtomicU64::new(0),
        })
    }

    fn pin(&self, ms: u64) {
        self.pinned.store(ms, Ordering::SeqCst);
    }

    fn unpin(&self) {
        self.pinned.store(0, Ordering::SeqCst);
    }

    fn add_offset(&self, delta_ms: u64) {
        self.offset.fetch_add(delta_ms, Ordering::SeqCst);
    }
}

impl Clock for SharedClock {
    fn now(&self) -> Times {
        let pinned = self.pinned.load(Ordering::SeqCst);
        let ms = if pinned != 0 {
            pinned
        } else {
            now_epoch_ms().saturating_add(self.offset.load(Ordering::SeqCst))
        };
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }
}

/// Deterministic CPU fixture backend standing in ONLY for systemd unit execution while exercising
/// the real `LocalScope`, `JobControl`, `Journal`, issuer ComputeSeconds metering, and loops.
struct FixtureBackend {
    plans: Mutex<BTreeMap<Id, Vec<Plan>>>,
    observations: Mutex<BTreeMap<Id, Observation>>,
    auto_complete: AtomicBool,
    hold_exit: AtomicBool,
    expected_tickets: Mutex<Vec<(Id, String, String)>>,
    clock: Arc<SharedClock>,
}

impl FixtureBackend {
    fn new(clock: Arc<SharedClock>) -> Arc<Self> {
        Arc::new(Self {
            plans: Mutex::new(BTreeMap::new()),
            observations: Mutex::new(BTreeMap::new()),
            auto_complete: AtomicBool::new(false),
            hold_exit: AtomicBool::new(false),
            expected_tickets: Mutex::new(Vec::new()),
            clock,
        })
    }

    fn queue_auto_ticket(&self, ticket: Id, payload: &str, verdict: &str) {
        self.expected_tickets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((ticket, payload.to_string(), verdict.to_string()));
        self.auto_complete.store(true, Ordering::SeqCst);
    }

    fn set_hold_exit(&self, hold: bool) {
        self.hold_exit.store(hold, Ordering::SeqCst);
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

    fn finish_exited(&self, key: Id, exit_code: i32, measured_ms: u64) -> UnitEnd {
        let plan = self.last_plan(key).expect("unit must have executed");
        let empty = Moment(plan.start.0.saturating_add(measured_ms));
        let end = UnitEnd {
            key,
            unit: plan.unit.clone(),
            cause: Cause::Exited,
            exit: Some(exit_code),
            start: plan.start,
            empty,
            release: Id::of(
                Purpose::new("test.lead_recv.unit_release"),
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

fn write_detached_outputs(
    scratch: &Path,
    ticket: Id,
    payload: &str,
    verdict: &str,
    reported_model: &str,
) {
    fs::create_dir_all(scratch).expect("scratch dir");
    fs::write(scratch.join("RESULT"), payload.as_bytes()).expect("write RESULT");
    fs::write(scratch.join("VERDICT"), format!("{verdict}\n")).expect("write VERDICT");
    let comp = Completion {
        ticket,
        product: Product::Result,
        digest: file_hash(payload.as_bytes()),
        reported_model: reported_model.to_string(),
    };
    fs::write(
        scratch.join("COMPLETE"),
        serde_json::to_vec(&comp).expect("encode COMPLETE"),
    )
    .expect("write COMPLETE");
}

impl Backend for FixtureBackend {
    fn isolate(&self, _plan: &Plan) -> Result<(), UnitError> {
        Ok(())
    }

    fn arm(&self, _plan: &Plan, _journal: &Path) -> Result<(), UnitError> {
        Ok(())
    }

    fn exec(&self, plan: &Plan) -> Result<(), UnitError> {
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
        if self.auto_complete.load(Ordering::SeqCst) {
            let queued = {
                let mut q = self
                    .expected_tickets
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                if q.is_empty() {
                    None
                } else {
                    Some(q.remove(0))
                }
            };
            if let Some((ticket, payload, verdict)) = queued {
                let key = plan.request.key;
                let scratch = plan.request.scratch.clone();
                let unit = plan.unit.clone();
                let start = plan.start;
                let measured_ms = 200u64;
                let empty = Moment(start.0.saturating_add(measured_ms));
                write_detached_outputs(&scratch, ticket, &payload, &verdict, "fam/alpha-1@rev-1");
                if !self.hold_exit.load(Ordering::SeqCst) {
                    // Wait until clock reaches empty so LocalScope sees empty <= now.authority.
                    let deadline = Instant::now() + Duration::from_secs(5);
                    while self.clock.now().authority < empty && Instant::now() < deadline {
                        thread::sleep(Duration::from_millis(25));
                    }
                    let end = UnitEnd {
                        key,
                        unit,
                        cause: Cause::Exited,
                        exit: Some(0),
                        start,
                        empty,
                        release: Id::of(
                            Purpose::new("test.lead_recv.unit_release"),
                            &[key.as_bytes(), &empty.0.to_be_bytes()],
                        ),
                    };
                    self.observations
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(key, Observation::Empty(end));
                }
            }
        }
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

    fn stop(&self, _plan: &Plan) -> Result<(), UnitError> {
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
            pack_model_routing::declaration(),
            pack_model_routing::body(),
            pack_model_routing::forms,
        )
        .pack(
            pack_model_wire::declaration(Wire::Chat),
            pack_model_wire::body(Wire::Chat),
            pack_model_wire::forms,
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
    fn create(root: &Path) -> Self {
        let mirror = root.join("mirror");
        let state = root.join("state");
        let scratch = root.join("scratch");
        make_protected_dir(&mirror);
        make_protected_dir(&state);
        make_protected_dir(&scratch);
        fs::create_dir_all(mirror.join("bin")).unwrap();
        fs::create_dir_all(mirror.join("data")).unwrap();
        let entry_bytes = b"#!/bin/sh\necho ok\n";
        let input_bytes = b"cpu fixture input\n";
        fs::write(mirror.join("bin/worker"), entry_bytes).unwrap();
        fs::write(mirror.join("data/in.txt"), input_bytes).unwrap();
        Self {
            mirror,
            state,
            scratch,
            entry_rel: "bin/worker".into(),
            entry_hash: ContentHash::of(entry_bytes),
            input_rel: "data/in.txt".into(),
            input_hash: ContentHash::of(input_bytes),
            input_file_hash: file_hash(input_bytes),
        }
    }

    fn workload_pin(&self, deliverable: &str, grace_ms: u64) -> WorkloadPin {
        let spec = UnitSpec {
            entry: self.entry_rel.clone(),
            pin: self.entry_hash,
            inputs: vec![(self.input_rel.clone(), self.input_hash)],
            tasks: 16,
            grace_ms,
        };
        WorkloadPin {
            scope_form: UNIT,
            spec: postcard::to_allocvec(&spec).unwrap(),
            args: vec![
                self.entry_rel.clone(),
                self.input_rel.clone(),
                hex::encode(&self.input_file_hash),
            ],
            outputs: vec![
                deliverable.to_string(),
                "VERDICT".to_string(),
                "COMPLETE".to_string(),
            ],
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

struct Seat {
    person: Id,
    holder: Value,
    folder: PathBuf,
    _key: door::OwnKey,
}

impl Seat {
    fn cli_call_raw(
        &self,
        door_sock: &Path,
        place: Place,
        verb: &str,
        args_bytes: &[u8],
        call_name: Option<&str>,
    ) -> Output {
        let mut cmd = Command::new(PROGRAM);
        cmd.env("ONEIRON_DOOR", door_sock)
            .arg("--as")
            .arg(&self.folder)
            .arg("call")
            .arg(verb)
            .arg("--place")
            .arg(serde_json::to_string(&place).unwrap())
            .arg("--args-raw")
            .arg(hex::encode(args_bytes));
        if let Some(name) = call_name {
            cmd.arg("--call").arg(name);
        }
        cmd.output().expect("run oneiron call")
    }

    fn cli_done_with_receipt<A: Serialize, O: DeserializeOwned>(
        &self,
        door_sock: &Path,
        place: Place,
        verb: &str,
        args: &A,
        call_name: Option<&str>,
    ) -> (O, Value) {
        let bytes = postcard::to_allocvec(args).unwrap();
        let out = self.cli_call_raw(door_sock, place, verb, &bytes, call_name);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success(),
            "oneiron call {verb} failed ({:?}): stdout={stdout} stderr={stderr}",
            out.status
        );
        let reply: Value = serde_json::from_str(&stdout).expect("JSON reply");
        assert_eq!(reply["answer"], "done", "{verb}: {reply}");
        let raw = hex::decode_vec(reply["output_raw"].as_str().expect("output_raw"))
            .expect("valid output_raw hex");
        let val = postcard::from_bytes(&raw).expect("decode output_raw");
        (val, reply["receipt"].clone())
    }

    fn cli_done<A: Serialize, O: DeserializeOwned>(
        &self,
        door_sock: &Path,
        place: Place,
        verb: &str,
        args: &A,
        call_name: Option<&str>,
    ) -> O {
        self.cli_done_with_receipt(door_sock, place, verb, args, call_name)
            .0
    }

    fn cli_refusal_word<A: Serialize>(
        &self,
        door_sock: &Path,
        place: Place,
        verb: &str,
        args: &A,
        call_name: Option<&str>,
    ) -> String {
        let bytes = postcard::to_allocvec(args).unwrap();
        let out = self.cli_call_raw(door_sock, place, verb, &bytes, call_name);
        assert_eq!(
            out.status.code(),
            Some(1),
            "expected refusal (exit 1) for {verb}, got {:?} stdout={} stderr={}",
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
        let text = if !out.stdout.is_empty() {
            String::from_utf8_lossy(&out.stdout).to_string()
        } else {
            String::from_utf8_lossy(&out.stderr).to_string()
        };
        let v: Value = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("refusal JSON parse error ({e}) for {verb}: {text}"));
        v.pointer("/data/word")
            .or_else(|| v.pointer("/error/data/word"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("missing refusal word in {v}"))
            .to_string()
    }

    fn job_authorize(&self, door_sock: &Path, place: Place, dispatch: &Dispatch) -> JobTicket {
        let mut child = Command::new(PROGRAM)
            .env("ONEIRON_DOOR", door_sock)
            .arg("--as")
            .arg(&self.folder)
            .arg("job")
            .arg("authorize")
            .arg("--place")
            .arg(serde_json::to_string(&place).unwrap())
            .arg("--args-stdin")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn oneiron job authorize");
        let payload = serde_json::to_vec(dispatch).unwrap();
        child.stdin.take().unwrap().write_all(&payload).unwrap();
        let out = child.wait_with_output().expect("wait job authorize");
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success(),
            "job authorize failed: stdout={stdout} stderr={stderr}"
        );
        serde_json::from_str(&stdout).expect("JobTicket JSON")
    }

    fn hook_start(&self, door_sock: &Path, place: Place, room: Id, query: Option<&str>) -> String {
        self.hook_start_with_session(door_sock, place, room, None, query)
    }

    fn hook_start_with_session(
        &self,
        door_sock: &Path,
        place: Place,
        room: Id,
        session: Option<&str>,
        query: Option<&str>,
    ) -> String {
        let mut cmd = Command::new(PROGRAM);
        cmd.env("ONEIRON_DOOR", door_sock)
            .env("ONEIRON_PLACE", serde_json::to_string(&place).unwrap())
            .env("ONEIRON_ROOM", room.to_hex())
            .env("ONEIRON_HARNESS", "claude-code")
            .env("ONEIRON_MODEL", "unknown")
            .arg("--as")
            .arg(&self.folder)
            .arg("hook")
            .arg("start");
        if let Some(s) = session {
            cmd.env("ONEIRON_SESSION", s);
        }
        if let Some(q) = query {
            cmd.arg("--query").arg(q);
        }
        let out = cmd.output().expect("run oneiron hook start");
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(
            out.status.success(),
            "hook start failed: stdout={stdout} stderr={stderr}"
        );
        if let Ok(v) = serde_json::from_str::<Value>(&stdout)
            && let Some(ctx) = v
                .pointer("/hookSpecificOutput/additionalContext")
                .and_then(Value::as_str)
        {
            return ctx.to_string();
        }
        stdout
    }
}

struct ServedDoor {
    owner: PathBuf,
    thread: Option<JoinHandle<()>>,
}

impl ServedDoor {
    fn start(mut host: Host, owner: PathBuf, seats: PathBuf) -> Self {
        let _ = fs::remove_file(&owner);
        let _ = fs::remove_file(&seats);
        let o = owner.clone();
        let s = seats.clone();
        let thread = thread::spawn(move || {
            host.serve_with_seats(&o, Some(&s)).expect("serve door");
        });
        let start = Instant::now();
        while UnixStream::connect(&owner).is_err() || UnixStream::connect(&seats).is_err() {
            assert!(start.elapsed() < TIMEOUT, "door did not start in time");
            thread::sleep(POLL);
        }
        Self {
            owner,
            thread: Some(thread),
        }
    }

    fn stop(mut self) {
        let _ = door::ask(&self.owner, "stop", &json!({}));
        if let Some(t) = self.thread.take() {
            t.join().expect("door thread join");
        }
    }
}

impl Drop for ServedDoor {
    fn drop(&mut self) {
        if self.thread.is_some() {
            let _ = door::ask(&self.owner, "stop", &json!({}));
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }
}

struct ClockProc(Option<Child>);

impl ClockProc {
    fn start(root: &Path, profile: &Path) -> Self {
        let child = Command::new(PROGRAM)
            .env("HOME", root.join("home"))
            .args(["host", "clock"])
            .arg(profile)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn oneiron host clock");
        Self(Some(child))
    }

    fn stop(mut self) {
        self.terminate();
    }

    fn terminate(&mut self) {
        if let Some(child) = self.0.take() {
            let pid = child.id() as i32;
            unsafe extern "C" {
                fn kill(pid: i32, sig: i32) -> i32;
            }
            unsafe {
                kill(pid, 15);
            }
            if let Ok(out) = child.wait_with_output()
                && std::thread::panicking()
                && !out.stderr.is_empty()
            {
                eprintln!("clock stderr:\n{}", String::from_utf8_lossy(&out.stderr));
            }
        }
    }
}

impl Drop for ClockProc {
    fn drop(&mut self) {
        self.terminate();
    }
}

struct Lab {
    door: Option<ServedDoor>,
    root: TempDir,
    data: PathBuf,
    keys: PathBuf,
    owner_sock: PathBuf,
    seats_sock: PathBuf,
    fixture: MirrorFixture,
    clock: Arc<SharedClock>,
    backend: Arc<FixtureBackend>,
    place: Place,
    vault_id: Id,
    machine_id: Id,
    owner_person: Id,
    room: Id,
    line: LineId,
    lead: Seat,
    carrier: Seat,
    successor: Seat,
    other: Seat,
    lead_grant: Id,
    carry_revision: Id,
}

impl Lab {
    fn new(execution_on: bool, cap_seconds: u64) -> Self {
        let root = tempfile::Builder::new()
            .prefix("lead-recv-")
            .tempdir_in("/tmp")
            .expect("tempdir");
        chmod(root.path(), 0o700);
        let data = root.path().join("data");
        let keys = root.path().join("keys");
        make_protected_dir(&root.path().join("home"));
        make_protected_dir(&root.path().join("new"));
        make_protected_dir(&data);
        make_protected_dir(&keys);

        let fixture = MirrorFixture::create(root.path());
        let clock = SharedClock::wall();
        let backend = FixtureBackend::new(clock.clone());
        let place = Place::whole_world(test_id("world-pine"));
        let owner_sock = door::door_in(&keys);
        let seats_sock = root.path().join("seats");

        // 1. Initialize vault on disk via `oneiron make` and capture machine identity + public key.
        let make_out = Command::new(PROGRAM)
            .arg("make")
            .arg(&data)
            .arg(&keys)
            .args(["--first-person", "Vera"])
            .output()
            .expect("run oneiron make");
        assert!(
            make_out.status.success(),
            "oneiron make failed: {}",
            String::from_utf8_lossy(&make_out.stderr)
        );

        let (machine_id, owner_person) = {
            let mut opening = Opening::on_this_machine(data.clone(), keys.clone());
            opening.clock = clock.clone();
            let packs = linked_home_packs();
            opening.compiled = packs.compiled;
            opening.bodies = packs.bodies;
            opening.forms = packs.forms;
            let host = Host::open(opening).expect("open fresh vault");
            let m = host.gate().machine();
            let p = host.gate().first_person().expect("first person").0;
            let pub_key = host.gate().peer_signer().expect("peer signer").public();
            host.close();
            fs::write(
                keys.join(door::OWN_KEY_FILE),
                serde_json::to_vec(&pub_key).unwrap(),
            )
            .unwrap();
            (m, p)
        };

        // 2. Start initial door (before LocalScope is bound) to install packs, create room, line, seats, grants.
        let initial_host = Self::open_host(&data, &keys, &clock, None, &backend);
        let served = ServedDoor::start(initial_host, owner_sock.clone(), seats_sock.clone());
        let status = door::ask(&owner_sock, "status", &json!({})).expect("door status");
        let vault_id = decode_hex_id(&status["result"]["vault"]);

        // Install all needed packs via shipping `oneiron install`.
        for pack in [
            "talk",
            "notes",
            "tasks",
            "model",
            "wire_chat",
            "budget",
            "linux-scope",
            "gpu",
        ] {
            let out = Command::new(PROGRAM)
                .env("ONEIRON_DOOR", &owner_sock)
                .args(["install", pack])
                .output()
                .expect("oneiron install");
            assert!(
                out.status.success(),
                "install {pack} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }

        // NeverAsk for reversible_work so seat/machine operations don't stall on manual check-ins.
        Self::owner_call_on(
            &owner_sock,
            "checkin.write_mode_row",
            json!({
                "Put": {
                    "id": test_id("mode-reversible"),
                    "about": {"Class": "checkin.class.reversible_work"},
                    "at": "Vault",
                    "whom": "Everyone",
                    "mode": "NeverAsk",
                    "author": {"PolicyHolder": owner_person}
                }
            }),
            Value::Null,
        );

        let room = decode_hex_id(
            &Self::owner_call_on(&owner_sock, "scope.make_room", Value::Null, json!(place))["output"],
        );

        // Create disposable seats: Nora (lead), Taro (carrier), Mina (successor), Bram (other seat).
        let lead = Self::make_seat(
            root.path(),
            &owner_sock,
            vault_id,
            machine_id,
            place,
            room,
            &format!("lead-{COMPANY}"),
            "Nora",
            true,
        );
        let carrier = Self::make_seat(
            root.path(),
            &owner_sock,
            vault_id,
            machine_id,
            place,
            room,
            &format!("carrier-{COMPANY}"),
            "Taro",
            true,
        );
        let successor = Self::make_seat(
            root.path(),
            &owner_sock,
            vault_id,
            machine_id,
            place,
            room,
            "successor",
            "Mina",
            false,
        );
        let other = Self::make_seat(
            root.path(),
            &owner_sock,
            vault_id,
            machine_id,
            place,
            room,
            "other",
            "Bram",
            true,
        );

        // Open ComputeSeconds line on the home machine and set line.cap.
        let line: LineId = serde_json::from_value(
            Self::owner_call_on(
                &owner_sock,
                "line.open",
                json!(LineSpec {
                    payer: owner_person,
                    unit: Unit {
                        class: UnitClass::ComputeSeconds,
                        name: Name::new("second"),
                    },
                    place,
                    issuer: None,
                }),
                Value::Null,
            )["output"]
                .take(),
        )
        .expect("LineId from line.open");
        Self::owner_set_setting_at(
            &owner_sock,
            &Name::new("line.cap"),
            SettingPlace::Item(line.0),
            SettingValue::Int(cap_seconds as i64),
        );

        // Write budget authority limits for linux-scope ComputeSeconds (whole place + lead).
        let mk_limit = |person: Option<Id>| PolicyLimit {
            scope: PolicyScope {
                line: LineKey {
                    provider: "linux-scope".into(),
                    payer: owner_person,
                    class: PolicyClass::ComputeSeconds,
                    unit: Name::new("second"),
                },
                place,
                account: None,
                person,
                tree: None,
                project: None,
                purpose: None,
            },
            aliases: vec![],
            owner: owner_person,
            kind: PolicyKind::Authority,
            from: Moment(0),
            until: Moment(u64::MAX / 2),
            zone: "UTC".into(),
            windows: vec![],
            cap: cap_seconds,
            max_price: None,
            slots: None,
            permission: test_id("limit-perm"),
        };
        let _: Value = Self::owner_call_on(
            &owner_sock,
            pack_budget_presets::verbs::LIMITS_CHANGE.as_str(),
            json!(PolicyChange {
                source: "home-policy".into(),
                place,
                revision: 1,
                replaces: None,
                words: "Signed local scope policy revision 1".into(),
                spoken_at: clock.now().authority,
                limits: vec![mk_limit(None), mk_limit(Some(lead.person))],
            }),
            json!(place),
        );

        // Configure model routing catalogue for J1 detached planning.
        let acct = test_id("acct-alpha");
        let _: RowsChanged = Self::owner_call_raw_on(
            &owner_sock,
            model_verbs::PROVIDER_PUT.as_str(),
            &Provider {
                name: "prov-alpha".into(),
                filler: Name::new("wire_chat"),
                locality: Locality::ThirdParty,
                host: Some("alpha.invalid".into()),
                base_path: "/v1".into(),
                login: Some(LoginHandle {
                    login: test_id("login-alpha"),
                    account: acct,
                }),
                codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".into())]),
                requests_a_minute: 0,
                cache: CacheWindows::default(),
                prepaid: false,
                sends_output_cap: false,
                max_output_tokens: 0,
            },
            Some(place),
        );
        let _: RowsChanged = Self::owner_call_raw_on(
            &owner_sock,
            model_verbs::MODEL_PUT.as_str(),
            &Model {
                id: "fam/alpha-1".into(),
                kinds: vec![CallKind::Generate],
                takes_images: false,
                takes_audio: false,
                context_tokens: 32_768,
                max_output_tokens: 4_096,
                prices: Default::default(),
                descriptions: [
                    "fam/alpha-1".into(),
                    String::new(),
                    String::new(),
                    String::new(),
                ],
                scores: vec![],
                retires_at: None,
                abilities: vec![],
            },
            Some(place),
        );
        let _: RowsChanged = Self::owner_call_raw_on(
            &owner_sock,
            model_verbs::OFFER_PUT.as_str(),
            &OfferRow {
                name: "offer-alpha".into(),
                model: "fam/alpha-1".into(),
                provider: "prov-alpha".into(),
                wire_model: "offer-alpha".into(),
                kinds: vec![CallKind::Generate],
                paid: PaidBy::Plan,
                outside_agent: false,
            },
            Some(place),
        );
        Self::owner_set_setting(
            &owner_sock,
            &model_keys::ROLES,
            SettingValue::Map(BTreeMap::from([(
                "build.hard".into(),
                SettingValue::List(vec![SettingValue::Text("offer-alpha".into())]),
            )])),
        );

        // Grants for lead (Nora): member role + scoped ordinary lead grant (NO explicit gpu.machine.list!).
        Self::owner_call_on(
            &owner_sock,
            "grant.give_role",
            json!({"holder": lead.holder, "role": roles::MEMBER.as_str(), "reach": {"At": place}}),
            json!(place),
        );
        let lead_grant = Self::give_grant(
            &owner_sock,
            lead.holder.clone(),
            place,
            &[
                powers::READ.as_str(),
                model_verbs::OFFERS.as_str(),
                pack_tasks::verbs::GET.as_str(),
                pack_tasks::verbs::BRIEF.as_str(),
                pack_tasks::verbs::DISPATCH.as_str(),
                pack_notes::verbs::CREATE.as_str(),
                gpu_verbs::WORKLOAD_PIN.as_str(),
                gpu_verbs::ORDER_AUTHORIZE.as_str(),
                gpu_verbs::ORDER_READ.as_str(),
                gpu_verbs::ORDER_BY_KEY.as_str(),
                gpu_verbs::ORDER_BOUND.as_str(),
                gpu_verbs::ORDER_FOR_TICKET.as_str(),
                gpu_verbs::ORDER_CANCEL.as_str(),
                gpu_verbs::OUTPUT_READ.as_str(),
                gpu_verbs::ORDER_STATUS.as_str(),
                gpu_verbs::RESULT_READ.as_str(),
                gpu_verbs::REPORT_PAGE.as_str(),
                gpu_verbs::REPORT_ACK.as_str(),
                talk_verbs::TURN_POST.as_str(),
                talk_verbs::READ_ROOM.as_str(),
                talk_verbs::READ_TURN.as_str(),
                "setting.read",
            ],
            json!({line.0.to_hex(): cap_seconds}),
        );

        // Grants for carrier (Taro).
        Self::give_grant(
            &owner_sock,
            carrier.holder.clone(),
            place,
            &[
                powers::READ.as_str(),
                pack_tasks::verbs::GET.as_str(),
                pack_tasks::verbs::BRIEF.as_str(),
                gpu_verbs::ORDER_BY_KEY.as_str(),
                gpu_verbs::ORDER_PLACE_BOUND.as_str(),
                gpu_verbs::RESULT_DELIVERY.as_str(),
                gpu_verbs::RESULT_RECONCILE.as_str(),
                talk_verbs::TURN_JOB_END.as_str(),
                talk_verbs::WAKE_READ.as_str(),
                talk_verbs::WAKE_TAKE.as_str(),
                talk_verbs::READ_PLACE_ASKS.as_str(),
                talk_verbs::TURN_CARRY_ANSWER.as_str(),
            ],
            json!({}),
        );

        // Grants for other seat (Bram): member role + read/status/page/ack/result.read (NO explicit gpu.machine.list!).
        Self::owner_call_on(
            &owner_sock,
            "grant.give_role",
            json!({"holder": other.holder, "role": roles::MEMBER.as_str(), "reach": {"At": place}}),
            json!(place),
        );
        Self::give_grant(
            &owner_sock,
            other.holder.clone(),
            place,
            &[
                powers::READ.as_str(),
                gpu_verbs::WORKLOAD_PIN.as_str(),
                gpu_verbs::ORDER_PLACE.as_str(),
                gpu_verbs::ORDER_LIST.as_str(),
                gpu_verbs::ORDER_BY_KEY.as_str(),
                gpu_verbs::ORDER_READ.as_str(),
                gpu_verbs::OUTPUT_READ.as_str(),
                gpu_verbs::ORDER_STATUS.as_str(),
                gpu_verbs::RESULT_READ.as_str(),
                gpu_verbs::REPORT_PAGE.as_str(),
                gpu_verbs::REPORT_ACK.as_str(),
                talk_verbs::READ_ROOM.as_str(),
                talk_verbs::READ_TURN.as_str(),
            ],
            json!({}),
        );

        // Pack grant for gpu pack itself.
        Self::give_grant(
            &owner_sock,
            json!(pack_holder(&pack_gpu_jobs::PACK)),
            place,
            &[
                pack_tasks::verbs::GET.as_str(),
                pack_tasks::verbs::BRIEF.as_str(),
                powers::READ.as_str(),
                model_verbs::OFFERS.as_str(),
            ],
            json!({}),
        );
        // Home machine narrow grants: observe, finish, intake!
        let machine_holder = json!(Holder::machine(machine_id));
        Self::give_grant(
            &owner_sock,
            machine_holder,
            place,
            &[
                gpu_verbs::RESULT_OBSERVE.as_str(),
                gpu_verbs::RESULT_FINISH.as_str(),
                gpu_verbs::REPORT_INTAKE.as_str(),
            ],
            json!({}),
        );

        // Configure GPU settings: scope filler, fast 200ms loop cadences, execution switch.
        Self::owner_set_setting_at(
            &owner_sock,
            &gpu_keys::SCOPE_FILLED_BY,
            SettingPlace::Machine(machine_id),
            SettingValue::Text("linux-scope".into()),
        );
        Self::owner_set_setting_at(
            &owner_sock,
            &gpu_keys::MACHINE_EXECUTION,
            SettingPlace::Machine(machine_id),
            SettingValue::Name(Name::new(if execution_on { "on" } else { "off" })),
        );
        let fast = Trigger::Every {
            period_ms: 200,
            first: None,
        }
        .to_value();
        Self::owner_set_setting(&owner_sock, &gpu_keys::LOOP_PLACE_EVERY, fast.clone());
        Self::owner_set_setting(&owner_sock, &gpu_keys::LOOP_SERVE_EVERY, fast);
        Self::owner_set_setting(
            &owner_sock,
            &gpu_keys::OFFER_STALE_AFTER_MS,
            SettingValue::Int(6_000),
        );

        // Configure `talk.carry` and `talk.wake.clock` for Nora in room at place.
        let carry_revision = Self::set_carry_on(&owner_sock, place, room, lead.person);
        let world_hex = place.world.to_hex();
        Self::owner_call_on(
            &owner_sock,
            "setting.set",
            json!({
                "key": "talk.wake.clock",
                "place": "Vault",
                "value": {"Map": { (world_hex): {"Map": {
                    "gap_s": {"Int": 1},
                    "per_hour": {"Int": 16},
                    "deadline_s": {"Int": 120}
                }}}}
            }),
            json!(place),
        );
        // Set wake-pause = resumed so clock is armed.
        Self::owner_call_on(
            &owner_sock,
            "notes.create",
            json!(note_forms::CreateArgs {
                kind: "observation".into(),
                title: "resumed".into(),
                text: "resumed".into(),
                tags: vec!["wake-pause".into()],
                about: vec![],
                overrides: Default::default(),
                source: Source::UserStated,
                written_from: vec![],
                origin: None,
            }),
            json!(place),
        );

        // Stop initial door and reopen with LocalScope bound!
        served.stop();
        let mut lab = Self {
            root,
            data,
            keys,
            owner_sock,
            seats_sock,
            fixture,
            clock,
            backend,
            place,
            vault_id,
            machine_id,
            owner_person,
            room,
            line,
            lead,
            carrier,
            successor,
            other,
            lead_grant,
            carry_revision,
            door: None,
        };
        lab.start_door();
        lab
    }

    fn scope(&self) -> LocalScope {
        LocalScope {
            machine: self.machine_id,
            place: self.place,
            room: self.room,
            lead: self.lead.person,
            mirror: self.fixture.mirror.clone(),
            state: self.fixture.state.clone(),
            scratch: self.fixture.scratch.clone(),
            account: WORKER_ACCOUNT.into(),
            line: self.line.0,
            unit: Name::new("second"),
        }
    }

    fn open_host(
        data: &Path,
        keys: &Path,
        clock: &Arc<SharedClock>,
        scope: Option<LocalScope>,
        backend: &Arc<FixtureBackend>,
    ) -> Host {
        let mut opening = Opening::on_this_machine(data.to_path_buf(), keys.to_path_buf());
        opening.clock = clock.clone();
        let packs = linked_home_packs();
        opening.compiled = packs.compiled;
        opening.bodies = packs.bodies;
        opening.forms = packs.forms;
        if let Some(s) = scope {
            local_scope::install(&mut opening, s, backend.clone()).expect("local_scope::install");
        }
        Host::open(opening).expect("open host")
    }

    fn start_door(&mut self) {
        assert!(self.door.is_none());
        let host = Self::open_host(
            &self.data,
            &self.keys,
            &self.clock,
            Some(self.scope()),
            &self.backend,
        );
        self.door = Some(ServedDoor::start(
            host,
            self.owner_sock.clone(),
            self.seats_sock.clone(),
        ));
    }

    fn stop_door(&mut self) {
        if let Some(d) = self.door.take() {
            d.stop();
        }
    }

    fn reopen(&mut self) {
        self.stop_door();
        self.start_door();
    }

    fn owner_call_on(owner_sock: &Path, verb: &str, args: Value, place: Value) -> Value {
        let params =
            json!({"verb": verb, "args": args, "place": place, "call": door::fresh_name()});
        let call = || door::ask(owner_sock, "call", &params).expect("owner call");
        let mut reply = call();
        if reply["result"]["answer"] == "held" {
            let asks = door::ask(
                owner_sock,
                "call",
                &json!({"verb": "checkin.open_asks", "args": null, "place": null, "call": door::fresh_name()}),
            )
            .unwrap()["result"]["output"]
                .take();
            for ask in asks.as_array().into_iter().flatten() {
                let _ = door::ask(
                    owner_sock,
                    "call",
                    &json!({
                        "verb": "checkin.answer",
                        "args": {"ask": ask["ask"], "effect": ask["effect"], "reply": "ApproveOnce", "proof": "ConfirmByHand"},
                        "place": null,
                        "call": door::fresh_name()
                    }),
                );
            }
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(
                    start.elapsed() < TIMEOUT,
                    "held timeout for {verb}: {reply}"
                );
                thread::sleep(POLL);
                reply = call();
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"].take()
    }

    fn owner_call_raw_on<A: Serialize, O: DeserializeOwned>(
        owner_sock: &Path,
        verb: &str,
        args: &A,
        place: Option<Place>,
    ) -> O {
        let raw = postcard::to_allocvec(args).unwrap();
        let params = json!({
            "verb": verb,
            "args_raw": hex::encode(&raw),
            "place": place,
            "call": door::fresh_name(),
        });
        let mut reply = door::ask(owner_sock, "call", &params).expect("owner raw call");
        if reply["result"]["answer"] == "held" {
            let asks = Self::owner_call_on(
                owner_sock,
                "checkin.open_asks",
                Value::Null,
                Value::Null,
            )["output"]
                .take();
            for ask in asks.as_array().into_iter().flatten() {
                Self::owner_call_on(
                    owner_sock,
                    "checkin.answer",
                    json!({"ask": ask["ask"], "effect": ask["effect"], "reply": "ApproveOnce", "proof": "ConfirmByHand"}),
                    Value::Null,
                );
            }
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(start.elapsed() < TIMEOUT, "held timeout for {verb}");
                thread::sleep(POLL);
                reply = door::ask(owner_sock, "call", &params).expect("owner raw call retry");
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        let out_raw = hex::decode_vec(reply["result"]["output_raw"].as_str().unwrap()).unwrap();
        postcard::from_bytes(&out_raw).expect("decode owner output_raw")
    }

    fn owner_set_setting_at(
        owner_sock: &Path,
        key: &Name,
        at: SettingPlace,
        value: SettingValue,
    ) -> Value {
        Self::owner_call_on(
            owner_sock,
            "setting.set",
            json!({"key": key.as_str(), "place": at, "value": value}),
            Value::Null,
        )
    }

    fn owner_set_setting(owner_sock: &Path, key: &Name, value: SettingValue) -> Value {
        Self::owner_set_setting_at(owner_sock, key, SettingPlace::Vault, value)
    }

    fn give_grant(
        owner_sock: &Path,
        holder: Value,
        place: Place,
        grant_powers: &[&str],
        line_maxima: Value,
    ) -> Id {
        let r = Self::owner_call_on(
            owner_sock,
            "grant.give",
            json!({
                "holder": holder,
                "powers": grant_powers,
                "role": null,
                "reach": {"At": place},
                "kind": "Ordinary",
                "line_maxima": line_maxima,
                "widens": null,
            }),
            Value::Null,
        );
        let row = r["receipt"]["changed"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["table"] == "grant.grant")
            .unwrap();
        Id::from_stored(&serde_json::from_value::<Vec<u8>>(row["key"].clone()).unwrap()).unwrap()
    }

    fn set_carry_on(owner_sock: &Path, place: Place, room: Id, lead: Id) -> Id {
        let key = format!("{}:*:*:*", place.world.to_hex());
        let entry = json!({
            "room": {"Text": room.to_hex()},
            "lead": {"Text": lead.to_hex()},
            "handlers": {"Map": {
                "ask": {"Map": {"via": {"Text": "relay"}, "accepts": {"List": [{"Text": "ask"}]}}},
                "job": {"Map": {"via": {"Text": "ticket"}, "accepts": {"List": [{"Text": "job"}]}}},
            }}
        });
        let res = Self::owner_call_on(
            owner_sock,
            "setting.set",
            json!({"key": "talk.carry", "place": "Vault", "value": {"Map": {(key): {"Map": entry}}}}),
            json!(place),
        );
        assert_eq!(res["output"]["signed"], true);
        let acts = res["receipt"]["acts"].as_array().expect("signed acts");
        assert_eq!(acts.len(), 1);
        decode_hex_id(&acts[0])
    }

    #[allow(clippy::too_many_arguments)]
    fn make_seat(
        root: &Path,
        owner_sock: &Path,
        vault_id: Id,
        machine_id: Id,
        place: Place,
        room: Id,
        folder_name: &str,
        label: &str,
        add_to_room: bool,
    ) -> Seat {
        let invite = Self::owner_call_on(
            owner_sock,
            "people.invite",
            json!({"kind": "Agent", "label": label, "lasts": 86_400_000, "by_link": false, "asks_account": false}),
            json!(place),
        )["output"]
            .take();
        let person = decode_hex_id(&invite["person"]);
        Self::owner_call_on(
            owner_sock,
            "people.accept",
            json!({"invitation": invite["invitation"]}),
            json!(place),
        );
        if add_to_room {
            Self::owner_call_on(
                owner_sock,
                "scope.add_to_room",
                json!({"room": room.to_hex(), "who": person.to_hex(), "history": "Full", "role": null}),
                json!(place),
            );
        }
        Self::owner_call_on(
            owner_sock,
            "machine.name_agent",
            json!({"agent": person.to_hex(), "machine": machine_id.to_hex(), "moved_from": null}),
            json!(place),
        );
        let folder = root.join(folder_name);
        let key = door::OwnKey::make(&folder).expect("make seat key");
        Self::owner_call_on(
            owner_sock,
            "people.enrol_key",
            json!(key.enrol_args(
                serde_json::from_value(json!(vault_id)).unwrap(),
                serde_json::from_value(json!(person)).unwrap()
            )),
            json!(place),
        );
        let made = folder.with_added_extension("made");
        let record = format!(
            "company={COMPANY}\nperson={}\nroom={}\nplace={}\nkey={}\n",
            person.to_hex(),
            room.to_hex(),
            serde_json::to_string(&place).unwrap(),
            json!(key.public()),
        );
        fs::write(&made, record).unwrap();
        chmod(&made, 0o600);
        Seat {
            person,
            holder: json!(Holder::person(person)),
            folder,
            _key: key,
        }
    }

    fn owner_cli_done<A: Serialize, O: DeserializeOwned>(&self, verb: &str, args: &A) -> O {
        Self::owner_call_raw_on(&self.owner_sock, verb, args, Some(self.place))
    }

    fn owner_cli_refusal_word<A: Serialize>(&self, verb: &str, args: &A) -> String {
        let raw = postcard::to_allocvec(args).unwrap();
        let out = Command::new(PROGRAM)
            .env("ONEIRON_DOOR", &self.owner_sock)
            .arg("call")
            .arg(verb)
            .arg("--place")
            .arg(serde_json::to_string(&self.place).unwrap())
            .arg("--args-raw")
            .arg(hex::encode(&raw))
            .output()
            .expect("owner cli call");
        assert_eq!(out.status.code(), Some(1), "expected refusal for {verb}");
        let text = if !out.stdout.is_empty() {
            String::from_utf8_lossy(&out.stdout).to_string()
        } else {
            String::from_utf8_lossy(&out.stderr).to_string()
        };
        let v: Value = serde_json::from_str(&text).unwrap();
        v.pointer("/data/word")
            .or_else(|| v.pointer("/error/data/word"))
            .and_then(Value::as_str)
            .unwrap()
            .to_string()
    }

    fn machine_cli_done<A: Serialize, O: DeserializeOwned>(
        &self,
        verb: &str,
        args: &A,
        call_name: Option<&str>,
    ) -> (O, Value) {
        let raw = postcard::to_allocvec(args).unwrap();
        let mut cmd = Command::new(PROGRAM);
        cmd.env("ONEIRON_DOOR", &self.seats_sock)
            .arg("--as")
            .arg(&self.keys)
            .arg("call")
            .arg(verb)
            .arg("--place")
            .arg(serde_json::to_string(&self.place).unwrap())
            .arg("--args-raw")
            .arg(hex::encode(&raw));
        if let Some(name) = call_name {
            cmd.arg("--call").arg(name);
        }
        let out = cmd.output().expect("machine call");
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success(),
            "machine call {verb} failed: stdout={stdout} stderr={stderr}"
        );
        let reply: Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(reply["answer"], "done", "{verb}: {reply}");
        let bytes = hex::decode_vec(reply["output_raw"].as_str().unwrap()).unwrap();
        (
            postcard::from_bytes(&bytes).unwrap(),
            reply["receipt"].clone(),
        )
    }

    fn machine_cli_refusal_word<A: Serialize>(&self, verb: &str, args: &A) -> String {
        let raw = postcard::to_allocvec(args).unwrap();
        let out = Command::new(PROGRAM)
            .env("ONEIRON_DOOR", &self.seats_sock)
            .arg("--as")
            .arg(&self.keys)
            .arg("call")
            .arg(verb)
            .arg("--place")
            .arg(serde_json::to_string(&self.place).unwrap())
            .arg("--args-raw")
            .arg(hex::encode(&raw))
            .output()
            .expect("machine refusal call");
        assert_eq!(out.status.code(), Some(1), "expected refusal for {verb}");
        let text = if !out.stdout.is_empty() {
            String::from_utf8_lossy(&out.stdout).to_string()
        } else {
            String::from_utf8_lossy(&out.stderr).to_string()
        };
        let v: Value = serde_json::from_str(&text).unwrap();
        v.pointer("/data/word")
            .or_else(|| v.pointer("/error/data/word"))
            .and_then(Value::as_str)
            .unwrap()
            .to_string()
    }

    fn build_dispatch_with_request(
        &self,
        label: &str,
        cutoff_ms: u64,
        create_note_now: bool,
    ) -> (Dispatch, Id, note_forms::CreateArgs) {
        let ticket_id = test_id(&format!("ticket-{label}"));
        let title = format!("job {label}");
        let mut create = task_forms::CreateArgs::line(&title);
        create.brief.objective = format!("Run CPU fixture {label}");
        let task_out = Self::owner_call_on(
            &self.owner_sock,
            "tasks.create",
            json!(create),
            json!(self.place),
        )["output"]
            .take();
        let task = decode_hex_id(&task_out["task"]);

        // Lead dispatches the task to carrier.
        let _: Value = {
            let key = door::OwnKey::open(&self.lead.folder).unwrap();
            let params = json!({
                "verb": "tasks.dispatch",
                "place": self.place,
                "args": {"gives": [{"task": task, "to": self.carrier.person}]}
            });
            let (reply, _) = door::call_as(&self.seats_sock, &key, &params.to_string()).unwrap();
            assert_eq!(reply["result"]["answer"], "done", "tasks.dispatch: {reply}");
            reply["result"]["output"].clone()
        };
        let get_out = self.lead.cli_call_raw(
            &self.seats_sock,
            self.place,
            "tasks.get",
            &postcard::to_allocvec(&DispatchQuery {
                task,
                dispatch_view: true,
            })
            .unwrap(),
            None,
        );
        assert!(get_out.status.success());
        let get_reply: Value = serde_json::from_slice(&get_out.stdout).unwrap();
        let raw = hex::decode_vec(get_reply["output_raw"].as_str().unwrap()).unwrap();
        let (body, len) = raw.split_last_chunk::<4>().unwrap();
        let tail = &body[body.len() - u32::from_le_bytes(*len) as usize..];
        let assignment: DispatchSeen = postcard::from_bytes::<Option<DispatchSeen>>(tail)
            .unwrap()
            .expect("DispatchSeen");

        // Lead pins the CPU fixture workload.
        let pin = self.fixture.workload_pin("RESULT", 1_000);
        let pinned: WorkloadRef = self.lead.cli_done(
            &self.seats_sock,
            self.place,
            gpu_verbs::WORKLOAD_PIN.as_str(),
            &pin,
            None,
        );

        let ref_text = format!("ticket:{}", ticket_id.to_hex());
        let note_args = note_forms::CreateArgs {
            kind: "observation".into(),
            title: format!("request job: {ref_text}"),
            text: ref_text,
            tags: vec!["request".into(), "request-job".into()],
            about: vec![],
            overrides: Default::default(),
            source: Source::Generated,
            written_from: vec![],
            origin: None,
        };
        let request = if create_note_now {
            let note_res: Value = {
                let key = door::OwnKey::open(&self.lead.folder).unwrap();
                let params = json!({
                    "verb": "notes.create",
                    "place": self.place,
                    "args": note_args,
                });
                let (reply, _) =
                    door::call_as(&self.seats_sock, &key, &params.to_string()).unwrap();
                assert_eq!(reply["result"]["answer"], "done", "notes.create: {reply}");
                reply["result"]["output"].clone()
            };
            decode_hex_id(&note_res["note"])
        } else {
            test_id(&format!("placeholder-request-{label}"))
        };
        let deadline = Moment(self.clock.now().authority.0.saturating_add(600_000));

        let dispatch = Dispatch {
            ticket: ticket_id,
            target: ReturnPath {
                place: self.place,
                room: self.room,
                request,
                task: assignment.task,
                dispatch: assignment.given,
                lead: self.lead.person,
                carrier: self.carrier.person,
                grant: self.lead_grant,
                attempt: assignment.attempt,
            },
            assignment,
            order: PlaceArgs {
                workload: pinned.workload,
                request: None,
                cutoff_ms: Some(cutoff_ms),
                limits: Limits {
                    machines: vec![self.machine_id],
                    ..Limits::default()
                },
                wishes: Wishes::default(),
                class: OrderClass::Normal,
                wait: Wait::Until(Moment(self.clock.now().authority.0.saturating_add(120_000))),
                retry_on: vec![],
                rent_from: None,
                after: None,
                output_to: Some(request),
            },
            role: "build".into(),
            difficulty: Difficulty::Hard,
            need: format!("Compute CPU result for {label}"),
            prompt: format!("Produce verified RESULT, VERDICT, and COMPLETE for {label}"),
            product: Product::Result,
            unit: "second".into(),
            entry: self.fixture.entry_rel.clone(),
            inputs: vec![(self.fixture.input_rel.clone(), self.fixture.input_file_hash)],
            deadline,
            effort: None,
            offer: None,
        };
        (dispatch, request, note_args)
    }

    fn build_dispatch(&self, label: &str, cutoff_ms: u64) -> (Dispatch, Id) {
        let (dispatch, request, _) = self.build_dispatch_with_request(label, cutoff_ms, true);
        (dispatch, request)
    }

    fn write_profile(&self, harness_script: &str) -> PathBuf {
        let harness = self.root.path().join("stand-in-harness");
        fs::write(&harness, harness_script).unwrap();
        chmod(&harness, 0o700);
        let mcp = json!({
            "mcpServers": {
                "oneiron": {
                    "command": PROGRAM,
                    "args": ["--as", &self.lead.folder, "mcp"],
                    "env": {
                        "ONEIRON_DOOR": &self.seats_sock,
                        "ONEIRON_PLACE": serde_json::to_string(&self.place).unwrap(),
                        "ONEIRON_ROOM": self.room.to_hex(),
                        "ONEIRON_HARNESS": "claude-code",
                        "ONEIRON_MODEL": "unknown"
                    }
                }
            }
        });
        fs::write(self.root.path().join("new/.mcp.json"), mcp.to_string()).unwrap();
        let profile = json!({
            "vault": self.vault_id.to_hex(),
            "place": self.place,
            "room": self.room.to_hex(),
            "lead": self.lead.person.to_hex(),
            "carrier": self.carrier.person.to_hex(),
            "seats": &self.seats_sock,
            "carrier_key": &self.carrier.folder,
            "lead_key": &self.lead.folder,
            "new": self.root.path().join("new"),
            "program": PROGRAM,
            "harness": &harness,
            "resume": "fixed-session",
            "receivers": []
        });
        let file = self.root.path().join("profile.json");
        fs::write(&file, profile.to_string()).unwrap();
        chmod(&file, 0o600);
        host_node::clock::read_profile(&file).expect("valid K5 profile");
        file
    }

    fn set_execution(&self, on: bool) {
        Self::owner_set_setting_at(
            &self.owner_sock,
            &gpu_keys::MACHINE_EXECUTION,
            SettingPlace::Machine(self.machine_id),
            SettingValue::Name(Name::new(if on { "on" } else { "off" })),
        );
    }

    fn set_line_cap(&self, cap: i64) {
        Self::owner_set_setting_at(
            &self.owner_sock,
            &Name::new("line.cap"),
            SettingPlace::Item(self.line.0),
            SettingValue::Int(cap),
        );
    }

    fn wake_state(&self) -> Value {
        Self::owner_call_on(
            &self.owner_sock,
            "talk.wake.read",
            json!({"room": self.room.to_hex(), "lead": self.lead.person.to_hex(), "page": 64}),
            json!(self.place),
        )["output"]
            .take()
    }

    fn room_page(&self) -> RoomPage {
        Self::owner_call_raw_on(
            &self.owner_sock,
            talk_verbs::READ_ROOM.as_str(),
            &ReadRoomArgs {
                room: self.room,
                after: None,
                rows: Some(64),
                order: Default::default(),
                limit: None,
            },
            Some(self.place),
        )
    }

    fn wait_until<F: FnMut() -> bool>(&self, what: &str, mut cond: F) {
        let start = Instant::now();
        while !cond() {
            assert!(start.elapsed() < TIMEOUT, "timed out waiting for: {what}");
            thread::sleep(POLL);
        }
    }

    fn publish_cancelled_report(&self, label: &str) -> (Id, ResultRecord) {
        let (dispatch, request) = self.build_dispatch(label, 8_000);
        let ticket = self
            .lead
            .job_authorize(&self.seats_sock, self.place, &dispatch);
        let placed: OrderOutcome = self.carrier.cli_done(
            &self.seats_sock,
            self.place,
            gpu_verbs::ORDER_PLACE_BOUND.as_str(),
            &Redemption {
                ticket: ticket.ticket,
                request,
                expected: Some(ticket),
            },
            None,
        );
        let order = placed.order;
        let _: OrderOutcome = self.lead.cli_done(
            &self.seats_sock,
            self.place,
            gpu_verbs::ORDER_CANCEL.as_str(),
            &CancelArgs {
                order,
                why: gpu_words::CANCELLED,
                key: None,
            },
            None,
        );
        let (record, _): (ResultRecord, _) = self.machine_cli_done(
            gpu_verbs::RESULT_FINISH.as_str(),
            &Finish {
                order,
                last: None,
                verdict: gpu_words::CANCELLED.as_str().into(),
            },
            None,
        );
        (order, record)
    }

    fn door_done_raw<A: Serialize, O: DeserializeOwned>(
        &self,
        sock: &Path,
        key: &door::OwnKey,
        verb: &str,
        args: &A,
        call_name: Option<&str>,
    ) -> O {
        let raw = postcard::to_allocvec(args).unwrap();
        let mut params = json!({
            "verb": verb,
            "place": self.place,
            "args_raw": hex::encode(&raw),
        });
        if let Some(name) = call_name {
            params["call"] = json!(name);
        }
        let (reply, _) = door::call_as(sock, key, &params.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        let bytes = hex::decode_vec(reply["result"]["output_raw"].as_str().unwrap()).unwrap();
        postcard::from_bytes(&bytes).unwrap()
    }

    /// Publishes a real bound cancelled report through the live door using direct signed
    /// `door::call_as` calls plus shipping `oneiron job authorize`, reusing a pinned workload.
    fn publish_cancelled_report_fast(&self, label: &str, workload: Id) -> (Id, ResultRecord) {
        let lead_key = door::OwnKey::open(&self.lead.folder).unwrap();
        let carrier_key = door::OwnKey::open(&self.carrier.folder).unwrap();
        let machine_key = door::OwnKey::open(&self.keys).unwrap();

        let ticket_id = test_id(&format!("ticket-{label}"));
        let title = format!("job {label}");
        let mut create = task_forms::CreateArgs::line(&title);
        create.brief.objective = format!("Run CPU fixture {label}");
        let task_out = Self::owner_call_on(
            &self.owner_sock,
            "tasks.create",
            json!(create),
            json!(self.place),
        )["output"]
            .take();
        let task = decode_hex_id(&task_out["task"]);

        let dispatch_params = json!({
            "verb": "tasks.dispatch",
            "place": self.place,
            "args": {"gives": [{"task": task, "to": self.carrier.person}]}
        });
        let (disp_reply, _) =
            door::call_as(&self.seats_sock, &lead_key, &dispatch_params.to_string()).unwrap();
        assert_eq!(disp_reply["result"]["answer"], "done", "tasks.dispatch");

        let get_raw = postcard::to_allocvec(&DispatchQuery {
            task,
            dispatch_view: true,
        })
        .unwrap();
        let get_params = json!({
            "verb": "tasks.get",
            "place": self.place,
            "args_raw": hex::encode(&get_raw),
        });
        let (get_reply, _) =
            door::call_as(&self.seats_sock, &lead_key, &get_params.to_string()).unwrap();
        assert_eq!(get_reply["result"]["answer"], "done", "tasks.get");
        let raw = hex::decode_vec(get_reply["result"]["output_raw"].as_str().unwrap()).unwrap();
        let (body, len) = raw.split_last_chunk::<4>().unwrap();
        let tail = &body[body.len() - u32::from_le_bytes(*len) as usize..];
        let assignment: DispatchSeen = postcard::from_bytes::<Option<DispatchSeen>>(tail)
            .unwrap()
            .expect("DispatchSeen");

        let ref_text = format!("ticket:{}", ticket_id.to_hex());
        let note_args = note_forms::CreateArgs {
            kind: "observation".into(),
            title: format!("request job: {ref_text}"),
            text: ref_text,
            tags: vec!["request".into(), "request-job".into()],
            about: vec![],
            overrides: Default::default(),
            source: Source::Generated,
            written_from: vec![],
            origin: None,
        };
        let note_params = json!({
            "verb": "notes.create",
            "place": self.place,
            "args": note_args,
        });
        let (note_reply, _) =
            door::call_as(&self.seats_sock, &lead_key, &note_params.to_string()).unwrap();
        assert_eq!(note_reply["result"]["answer"], "done", "notes.create");
        let request = decode_hex_id(&note_reply["result"]["output"]["note"]);

        let deadline = Moment(self.clock.now().authority.0.saturating_add(600_000));
        let dispatch = Dispatch {
            ticket: ticket_id,
            target: ReturnPath {
                place: self.place,
                room: self.room,
                request,
                task: assignment.task,
                dispatch: assignment.given,
                lead: self.lead.person,
                carrier: self.carrier.person,
                grant: self.lead_grant,
                attempt: assignment.attempt,
            },
            assignment,
            order: PlaceArgs {
                workload,
                request: None,
                cutoff_ms: Some(8_000),
                limits: Limits {
                    machines: vec![self.machine_id],
                    ..Limits::default()
                },
                wishes: Wishes::default(),
                class: OrderClass::Normal,
                wait: Wait::Until(Moment(self.clock.now().authority.0.saturating_add(120_000))),
                retry_on: vec![],
                rent_from: None,
                after: None,
                output_to: Some(request),
            },
            role: "build".into(),
            difficulty: Difficulty::Hard,
            need: format!("Compute CPU result for {label}"),
            prompt: format!("Produce verified RESULT, VERDICT, and COMPLETE for {label}"),
            product: Product::Result,
            unit: "second".into(),
            entry: self.fixture.entry_rel.clone(),
            inputs: vec![(self.fixture.input_rel.clone(), self.fixture.input_file_hash)],
            deadline,
            effort: None,
            offer: None,
        };
        let ticket = self
            .lead
            .job_authorize(&self.seats_sock, self.place, &dispatch);
        let placed: OrderOutcome = self.door_done_raw(
            &self.seats_sock,
            &carrier_key,
            gpu_verbs::ORDER_PLACE_BOUND.as_str(),
            &Redemption {
                ticket: ticket.ticket,
                request,
                expected: Some(ticket),
            },
            None,
        );
        let order = placed.order;
        let _: OrderOutcome = self.door_done_raw(
            &self.seats_sock,
            &lead_key,
            gpu_verbs::ORDER_CANCEL.as_str(),
            &CancelArgs {
                order,
                why: gpu_words::CANCELLED,
                key: None,
            },
            None,
        );
        let record: ResultRecord = self.door_done_raw(
            &self.seats_sock,
            &machine_key,
            gpu_verbs::RESULT_FINISH.as_str(),
            &Finish {
                order,
                last: None,
                verdict: gpu_words::CANCELLED.as_str().into(),
            },
            None,
        );
        (order, record)
    }

    fn post_lead_turn(&self, text: &str, continues: Option<Id>, end: TalkEnd) -> (Id, Id) {
        let head = if continues.is_some() {
            None
        } else {
            self.room_page().head
        };
        let args = PostArgs {
            placing: TurnPlacing {
                room: self.room,
                thread: None,
                head,
                answers: None,
                addressed: vec![],
                once_for: None,
                continues,
                regenerates: None,
                started_session: None,
            },
            parts: vec![PartArgs {
                text: text.to_string(),
                quote: None,
            }],
            end,
            level: None,
        };
        let (posted, receipt): (pack_talk::forms::Posted, Value) = self.lead.cli_done_with_receipt(
            &self.seats_sock,
            self.place,
            talk_verbs::TURN_POST.as_str(),
            &args,
            None,
        );
        let receipt_id = decode_hex_id(&receipt["id"]);
        (posted.turn, receipt_id)
    }
}

#[test]
fn waiting_reads_show_machine_reason_time_and_reservation() {
    // Boot with execution OFF and plenty of ComputeSeconds cap.
    let lab = Lab::new(false, 60);
    let (dispatch, request) = lab.build_dispatch("wait-and-run", 8_000);
    let ticket = lab
        .lead
        .job_authorize(&lab.seats_sock, lab.place, &dispatch);
    let placed: OrderOutcome = lab.carrier.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_PLACE_BOUND.as_str(),
        &Redemption {
            ticket: ticket.ticket,
            request,
            expected: Some(ticket.clone()),
        },
        None,
    );
    let order = placed.order;

    // Wait for placing loop to observe execution=off blocker.
    lab.wait_until("execution_off blocker", || {
        let st: OrderStatusSeen = lab.lead.cli_done(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::ORDER_STATUS.as_str(),
            &OrderRef { order },
            None,
        );
        st.reason.as_ref() == Some(&gpu_words::EXECUTION_OFF)
    });

    // 1. Lead reads via gpu.order.by_key -> gpu.order.read -> gpu.order.status.
    let found: OrderFound = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_BY_KEY.as_str(),
        &request.to_stored().to_vec(),
        None,
    );
    assert_eq!(found.as_ref().map(|o| o.order), Some(order));
    let lead_read: OrderSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_READ.as_str(),
        &OrderRef { order },
        None,
    );
    assert_eq!(lead_read.order, order);
    let lead_wait: OrderStatusSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order },
        None,
    );
    assert_eq!(lead_wait.phase, StatusPhase::Waiting);
    assert_eq!(
        lead_wait.blocker.as_ref().map(|b| &b.word),
        Some(&gpu_words::EXECUTION_OFF)
    );
    assert_eq!(
        lead_wait.blocker.as_ref().and_then(|b| b.machine),
        Some(lab.machine_id)
    );
    assert_eq!(lead_wait.reason, Some(gpu_words::EXECUTION_OFF));
    assert!(lead_wait.remaining_ms.is_some_and(|ms| ms > 0));
    assert_eq!(lead_wait.reservation, None);
    assert_eq!(lead_wait.maximum, None);
    assert_eq!(lead_wait.result, None);
    assert_eq!(lead_wait.delivery, None);
    assert_eq!(lead_wait.report, ReportState::None);

    // 2. Owner reads via gpu.order.list -> gpu.order.read -> gpu.order.status (NOT lead's key).
    let listed: Vec<OrderListed> = lab.owner_cli_done(gpu_verbs::ORDER_LIST.as_str(), &());
    assert!(listed.iter().any(|o| o.order == order));
    let owner_wait: OrderStatusSeen =
        lab.owner_cli_done(gpu_verbs::ORDER_STATUS.as_str(), &OrderRef { order });
    assert_eq!(owner_wait.phase, StatusPhase::Waiting);
    assert_eq!(owner_wait.reason, Some(gpu_words::EXECUTION_OFF));
    assert_eq!(owner_wait.reservation, None);
    assert_eq!(owner_wait.maximum, None);
    assert_eq!(owner_wait.observed, lead_wait.observed);
    // Owner still cannot call gpu.result.read (no widening!).
    assert_eq!(
        lab.owner_cli_refusal_word(gpu_verbs::RESULT_READ.as_str(), &OrderRef { order }),
        gpu_words::RESULT_DENIED.as_str()
    );
    // Lead with member role defaults (no explicit gpu.machine.list grant) is refused; Owner succeeds.
    assert_eq!(
        lab.lead.cli_refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::MACHINE_LIST.as_str(),
            &(),
            None
        ),
        gpu_words::REPORT_DENIED.as_str()
    );
    let machines: Vec<MachineSeen> = lab.owner_cli_done(gpu_verbs::MACHINE_LIST.as_str(), &());
    assert!(machines.iter().any(|m| m.machine == lab.machine_id));

    // 3. H8 shortage (`PlacedNoAttempt` with CAP_FULL, NO inferred reservation!).
    // Poll ONLY for PlacedNoAttempt (without gating on reason/blocker) to prove CAP_FULL is
    // visible immediately on the first PlacedNoAttempt status read, even before serve runs.
    lab.set_line_cap(1);
    lab.set_execution(true);
    let mut first_placed: Option<OrderStatusSeen> = None;
    lab.wait_until("PlacedNoAttempt cap_full", || {
        let st: OrderStatusSeen = lab.lead.cli_done(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::ORDER_STATUS.as_str(),
            &OrderRef { order },
            None,
        );
        if st.phase == StatusPhase::PlacedNoAttempt {
            first_placed = Some(st);
            true
        } else {
            false
        }
    });
    let shortage = first_placed.expect("captured first PlacedNoAttempt status");
    assert_eq!(shortage.reason, Some(gpu_words::CAP_FULL));
    assert_eq!(shortage.machine, Some(lab.machine_id));
    assert_eq!(shortage.latest, None);
    assert_eq!(shortage.reservation, None);
    assert_eq!(shortage.maximum, None);
    assert_eq!(
        shortage.blocker.as_ref().map(|b| &b.word),
        Some(&gpu_words::CAP_FULL)
    );

    // 4. Raise cap and hold the CPU fixture live to observe Running + verified ComputeSeconds reservation!
    lab.backend.set_hold_exit(true);
    lab.backend
        .queue_auto_ticket(ticket.ticket, "wait-and-run payload\n", "built ok");
    lab.set_line_cap(60);
    let attempt_key = Id::of(
        pack_gpu_jobs::purposes::ATTEMPT_KEY,
        &[order.as_bytes(), &1u16.to_be_bytes()],
    );
    lab.wait_until("Running with reservation", || {
        let st: OrderStatusSeen = lab.lead.cli_done(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::ORDER_STATUS.as_str(),
            &OrderRef { order },
            None,
        );
        st.phase == StatusPhase::Running && st.reservation.is_some()
    });
    let running: OrderStatusSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order },
        None,
    );
    let owner_running: OrderStatusSeen =
        lab.owner_cli_done(gpu_verbs::ORDER_STATUS.as_str(), &OrderRef { order });
    assert_eq!(running.phase, StatusPhase::Running);
    assert_eq!(running.machine, Some(lab.machine_id));
    assert_eq!(
        running.latest.as_ref().map(|a| a.phase),
        Some(AttemptPhase::Running)
    );
    assert_eq!(running.reason, None);
    assert!(running.remaining_ms.is_some_and(|ms| ms > 0 && ms <= 8_000));
    let res_hold = running.reservation.expect("verified home hold id");
    assert_eq!(running.maximum, Some(8));
    assert_eq!(owner_running.reservation, Some(res_hold));
    assert_eq!(owner_running.maximum, Some(8));
    assert_eq!(owner_running.phase, StatusPhase::Running);

    // 5. Verify `observed` is a committed row timestamp, never query clock time when newer.
    let before_obs = running.observed;
    lab.clock.add_offset(200);
    let after_obs: OrderStatusSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order },
        None,
    );
    assert!(
        after_obs.observed <= lab.clock.now().authority,
        "observed must never exceed clock"
    );
    // Pin clock ahead by 1s with no new writes (still fresh offer < 6s): observed must NOT jump to query time.
    let pinned_now = lab.clock.now().authority.0 + 1_000;
    lab.clock.pin(pinned_now);
    let queried_later: OrderStatusSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order },
        None,
    );
    assert!(
        queried_later.observed.0 < pinned_now,
        "observed ({:?}) must be committed row stamp, not query clock ({pinned_now})",
        queried_later.observed
    );
    assert!(queried_later.observed >= before_obs);
    // Pin clock past OFFER_STALE_AFTER_MS (6_000ms) with no new offer write -> gpu.machine_not_ready!
    let stale_now = queried_later.observed.0 + 7_000;
    lab.clock.pin(stale_now);
    let stale_status: OrderStatusSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order },
        None,
    );
    assert_eq!(stale_status.reason, Some(gpu_words::MACHINE_NOT_READY));
    assert!(
        stale_status.observed.0 < stale_now,
        "observed must remain committed row stamp even when offer is stale"
    );
    lab.clock.unpin();

    // 6. Finish CPU fixture -> verify Ended retains reservation & maximum after settlement, remaining_ms == Some(0).
    lab.backend.finish_exited(attempt_key, 0, 200);
    lab.wait_until("Ended + published ResultRecord", || {
        let st: OrderStatusSeen = lab.lead.cli_done(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::ORDER_STATUS.as_str(),
            &OrderRef { order },
            None,
        );
        st.phase == StatusPhase::Ended && st.result.is_some()
    });
    let ended: OrderStatusSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order },
        None,
    );
    assert_eq!(ended.phase, StatusPhase::Ended);
    assert_eq!(ended.remaining_ms, Some(0));
    assert_eq!(ended.reservation, Some(res_hold));
    assert_eq!(ended.maximum, Some(8));
    assert!(ended.result.is_some());
    assert_eq!(ended.delivery, Some(Delivery::Due));
    assert!(matches!(ended.report, ReportState::Unread(_)));
}

#[test]
fn result_readable_by_order_after_reopen() {
    let mut lab = Lab::new(true, 60);
    let (dispatch, request) = lab.build_dispatch("reopen-read", 8_000);
    let ticket = lab
        .lead
        .job_authorize(&lab.seats_sock, lab.place, &dispatch);
    lab.backend
        .queue_auto_ticket(ticket.ticket, "reopen payload\n", "reopen ok");
    let placed: OrderOutcome = lab.carrier.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_PLACE_BOUND.as_str(),
        &Redemption {
            ticket: ticket.ticket,
            request,
            expected: Some(ticket),
        },
        None,
    );
    let order = placed.order;

    lab.wait_until("result published before reopen", || {
        let st: OrderStatusSeen = lab.lead.cli_done(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::ORDER_STATUS.as_str(),
            &OrderRef { order },
            None,
        );
        st.result.is_some()
    });
    let before_status: OrderStatusSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order },
        None,
    );
    let before_result: ResultSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::RESULT_READ.as_str(),
        &OrderRef { order },
        None,
    );
    let rec = before_result.result.clone().expect("published result");
    assert!(before_result.unread);
    assert_eq!(before_status.report, ReportState::Unread(rec.report));
    assert!(before_status.reservation.is_some());
    assert_eq!(before_status.maximum, Some(8));

    // Cleanly close and reopen the home host from disk!
    lab.reopen();

    // Read by key, by order id, status, result, and report page after reopen.
    let by_key: OrderFound = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_BY_KEY.as_str(),
        &request.to_stored().to_vec(),
        None,
    );
    assert_eq!(by_key.as_ref().map(|o| o.order), Some(order));

    let after_result: ResultSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::RESULT_READ.as_str(),
        &OrderRef { order },
        None,
    );
    assert_eq!(after_result.result, Some(rec.clone()));
    assert!(after_result.unread);

    let after_status: OrderStatusSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order },
        None,
    );
    assert_eq!(after_status.phase, StatusPhase::Ended);
    assert_eq!(after_status.result, Some(rec.handle));
    assert_eq!(after_status.report, ReportState::Unread(rec.report));
    assert_eq!(after_status.reservation, before_status.reservation);
    assert_eq!(after_status.maximum, Some(8));
    assert_eq!(after_status.remaining_ms, Some(0));

    // Hook start displays the report without mutating unread state.
    let ctx = lab
        .lead
        .hook_start(&lab.seats_sock, lab.place, lab.room, None);
    let expected_line = format!(
        "job report {} order {} result {}",
        rec.report.to_hex(),
        order.to_hex(),
        rec.handle.to_hex()
    );
    assert!(
        ctx.contains(&expected_line),
        "missing line in hook start:\n{ctx}"
    );
    let after_hook: ResultSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::RESULT_READ.as_str(),
        &OrderRef { order },
        None,
    );
    assert!(after_hook.unread, "hook start must never mutate unread");
}

#[test]
fn one_counted_wake_and_one_unread_until_intake() {
    let lab = Lab::new(true, 60);

    // Prepare dispatch template before boot (WITHOUT creating the request-job note yet!)
    // so the stand-in lead harness creates the request note AND authorizes the ticket inside Turn 1!
    let (dispatch, placeholder_req, note_args) =
        lab.build_dispatch_with_request("full-chain", 8_000, false);
    let dispatch_tpl_path = lab.root.path().join("dispatch-tpl.json");
    let dispatch_live_path = lab.root.path().join("dispatch-live.json");
    let request_id_path = lab.root.path().join("request-id.txt");
    let note_args_raw = hex::encode(&postcard::to_allocvec(&note_args).unwrap());
    fs::write(&dispatch_tpl_path, serde_json::to_vec(&dispatch).unwrap()).unwrap();
    lab.backend
        .queue_auto_ticket(dispatch.ticket, "chain payload\n", "chain green");

    // Pre-existing Owner answer to Lead's ask to verify outside asks -> answers -> recall order
    // and that Owner's words stay whole!
    let owner_phrase = "Owner instruction: verify every artifact carefully.";
    let lead_ask_turn = {
        let head = lab.room_page().head;
        let args = PostArgs {
            placing: TurnPlacing {
                room: lab.room,
                thread: None,
                head,
                answers: None,
                addressed: vec![Addressed::Person(lab.owner_person)],
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            parts: vec![PartArgs {
                text: "Should we run the CPU fixture?".to_string(),
                quote: None,
            }],
            end: TalkEnd::Complete,
            level: None,
        };
        let posted: pack_talk::forms::Posted = lab.lead.cli_done(
            &lab.seats_sock,
            lab.place,
            talk_verbs::TURN_POST.as_str(),
            &args,
            None,
        );
        posted.messages[0]
    };
    let _owner_turn = {
        let head = lab.room_page().head;
        let args = PostArgs {
            placing: TurnPlacing {
                room: lab.room,
                thread: None,
                head,
                answers: Some(lead_ask_turn),
                addressed: vec![Addressed::Person(lab.lead.person)],
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            parts: vec![PartArgs {
                text: owner_phrase.to_string(),
                quote: None,
            }],
            end: TalkEnd::Complete,
            level: None,
        };
        let _: pack_talk::forms::Posted = lab.owner_cli_done(talk_verbs::TURN_POST.as_str(), &args);
    };

    let turn_counter = lab.root.path().join("turn-count");
    let turn1_prompt = lab.root.path().join("turn1-prompt");
    let turn2_prompt = lab.root.path().join("turn2-prompt");
    let turn2_ready = lab.root.path().join("turn2-ready");
    let turn2_release = lab.root.path().join("turn2-release");
    let harness_log = lab.root.path().join("harness.log");
    let place_json = serde_json::to_string(&lab.place).unwrap();

    // Stand-in lead harness:
    // - Turn 1: saves opening prompt, dispatches the bound job via `oneiron --as <lead> job authorize` and leaves.
    // - Turn 2 (woken by job return): saves the opening prompt, signals ready, waits for release,
    //   then exits 0 so `oneiron hook end` completes intake durably.
    let harness_script = format!(
        r#"#!/bin/sh
set -eu
PROMPT=$(cat)
if [ ! -f "{turn_counter}" ]; then
  echo 1 > "{turn_counter}"
  printf '%s' "$PROMPT" > "{turn1_prompt}"
  NOTE_JSON=$(ONEIRON_DOOR="{seats}" "{program}" --as "{lead_dir}" call notes.create --place '{place_json}' --args-raw '{note_args_raw}' 2>> "{harness_log}")
  REQ=$(printf '%s' "$NOTE_JSON" | sed -n 's/.*"note":"\([0-9a-f]\{{66\}}\)".*/\1/p')
  printf '%s' "$REQ" > "{request_id_path}"
  sed "s/{placeholder_hex}/$REQ/g" "{dispatch_tpl}" > "{dispatch_live}"
  ONEIRON_DOOR="{seats}" "{program}" --as "{lead_dir}" job authorize --place '{place_json}' --args-stdin < "{dispatch_live}" > /dev/null 2>> "{harness_log}"
  echo "Dispatched bound job and exiting."
  exit 0
fi
printf '%s' "$PROMPT" > "{turn2_prompt}"
touch "{turn2_ready}"
while [ ! -f "{turn2_release}" ]; do
  sleep 0.05
done
echo "Received job report."
"#,
        turn_counter = turn_counter.display(),
        turn1_prompt = turn1_prompt.display(),
        seats = lab.seats_sock.display(),
        program = PROGRAM,
        lead_dir = lab.lead.folder.display(),
        place_json = place_json,
        note_args_raw = note_args_raw,
        harness_log = harness_log.display(),
        request_id_path = request_id_path.display(),
        placeholder_hex = placeholder_req.to_hex(),
        dispatch_tpl = dispatch_tpl_path.display(),
        dispatch_live = dispatch_live_path.display(),
        turn2_prompt = turn2_prompt.display(),
        turn2_ready = turn2_ready.display(),
        turn2_release = turn2_release.display(),
    );
    let profile = lab.write_profile(&harness_script);

    // Boot `oneiron host clock PROFILE`: after boot, the test ONLY observes (and releases Turn 2's observation latch)!
    let mut clock = ClockProc::start(lab.root.path(), &profile);

    // Wait for the whole chain (Turn 1 dispatch -> A2 place -> J4 CPU fixture -> H7 finish -> A3 delivery -> K5 Turn 2 opening)!
    let wait_start = Instant::now();
    while !turn2_ready.exists() {
        if wait_start.elapsed() >= TIMEOUT {
            let wake = lab.wake_state();
            let turns = lab.room_page().turns.len();
            let req_hex = fs::read_to_string(&request_id_path).unwrap_or_default();
            let found: Option<OrderFound> = hex::decode_vec(req_hex.trim())
                .and_then(|b| Id::from_stored(&b))
                .map(|r| {
                    lab.lead.cli_done(
                        &lab.seats_sock,
                        lab.place,
                        gpu_verbs::ORDER_BY_KEY.as_str(),
                        &r.to_stored().to_vec(),
                        None,
                    )
                });
            let hlog = fs::read_to_string(&harness_log).unwrap_or_default();
            let c_status = clock.0.as_mut().and_then(|c| c.try_wait().ok().flatten());
            panic!(
                "timed out waiting for Turn 2: turn1={} req={} turns={} wake={} order={:?} execs={} clock={:?} hlog={}",
                turn_counter.exists(),
                req_hex,
                turns,
                wake,
                found,
                lab.backend.total_execs(),
                c_status,
                hlog,
            );
        }
        thread::sleep(POLL);
    }

    let request = Id::from_stored(
        &hex::decode_vec(fs::read_to_string(&request_id_path).unwrap().trim()).unwrap(),
    )
    .expect("request id created by Turn 1");

    // Turn 1 showed Owner's answer words whole inside answers block before recall!
    let t1_text = fs::read_to_string(&turn1_prompt).unwrap();
    assert!(
        t1_text.contains(owner_phrase),
        "Turn 1 prompt must show Owner's answer words whole:\n{t1_text}"
    );

    // While Turn 2 is STILL OPEN (before durable intake completes!):
    let found: OrderFound = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_BY_KEY.as_str(),
        &request.to_stored().to_vec(),
        None,
    );
    let order = found.expect("order placed by A2").order;
    let res_before: ResultSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::RESULT_READ.as_str(),
        &OrderRef { order },
        None,
    );
    let rec = res_before.result.expect("H7 ResultRecord");
    let report = rec.report;

    // 1. One addressed JobEnd mark from carrier.
    let job_end_turns: Vec<_> = lab
        .room_page()
        .turns
        .into_iter()
        .filter(|t| {
            t.row.author == lab.carrier.person
                && t.row.mark == Some(pack_talk::forms::TurnMark::JobEnd)
        })
        .collect();
    assert_eq!(job_end_turns.len(), 1, "exactly one addressed JobEnd turn");
    assert_eq!(job_end_turns[0].row.addressed_to, vec![lab.lead.person]);

    // 2. Exactly one counted wake for the job return (1 for boot ask + 1 for job return = 2 total takes).
    assert_eq!(lab.wake_state()["takes"], 2);

    // 3. Report stays Unread until durable intake; reads/page/status/hook start do not mutate it.
    assert!(res_before.unread);
    let page_before: ReportPageSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: None,
            limit: 16,
        },
        None,
    );
    assert_eq!(page_before.unread_total, 1);
    assert_eq!(page_before.items.len(), 1);
    assert_eq!(page_before.items[0].report, report);
    assert_eq!(page_before.items[0].state, ReportState::Unread(report));

    // 4. Turn 2 prompt shows `job report <report-hex> order <order-hex> result <handle-hex>` in answers block, before recall!
    let prompt_text = fs::read_to_string(&turn2_prompt).unwrap();
    let expected_report_line = format!(
        "job report {} order {} result {}",
        report.to_hex(),
        order.to_hex(),
        rec.handle.to_hex()
    );
    assert!(
        prompt_text.contains(&expected_report_line),
        "Turn 2 prompt missing report line:\n{prompt_text}"
    );
    if let (Some(ans_pos), Some(rec_pos)) = (
        prompt_text.find("the answers to your asks and requests"),
        prompt_text.find("the vault recalls"),
    ) {
        assert!(
            ans_pos < rec_pos,
            "answers must precede recall:\n{prompt_text}"
        );
    }

    // 5. Ack BEFORE durable intake is refused with `gpu.report_not_ready`.
    assert_eq!(
        lab.lead.cli_refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::REPORT_ACK.as_str(),
            &ReportAck {
                report,
                intake: test_id("not-yet-intaked"),
                key: report.to_stored().to_vec(),
            },
            Some(&format!(
                "job-ack/{}/{}",
                lab.vault_id.to_hex(),
                report.to_hex()
            )),
        ),
        gpu_words::REPORT_NOT_READY.as_str()
    );

    // Release Turn 2 so `oneiron hook end` completes durably -> home host records intake -> clock calls keyed ack!
    fs::write(&turn2_release, b"go").unwrap();

    lab.wait_until("durable intake + keyed ack clears unread to zero", || {
        let page: ReportPageSeen = lab.lead.cli_done(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::REPORT_PAGE.as_str(),
            &ReportPageAsk {
                after: None,
                limit: 16,
            },
            None,
        );
        page.unread_total == 0
            && page.items.len() == 1
            && page.items[0].state == ReportState::Acked(report)
    });

    let res_after: ResultSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::RESULT_READ.as_str(),
        &OrderRef { order },
        None,
    );
    assert!(!res_after.unread);
    let st_after: OrderStatusSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order },
        None,
    );
    assert_eq!(st_after.report, ReportState::Acked(report));

    // Restart clock and confirm NO second wake, delivery, launch, or finish.
    clock.stop();
    let restart = ClockProc::start(lab.root.path(), &profile);
    thread::sleep(Duration::from_secs(5));
    restart.stop();
    assert_eq!(lab.wake_state()["takes"], 2, "no second wake on restart");
    assert_eq!(lab.backend.total_execs(), 1, "no second launch on restart");
    let job_end_after = lab
        .room_page()
        .turns
        .into_iter()
        .filter(|t| {
            t.row.author == lab.carrier.person
                && t.row.mark == Some(pack_talk::forms::TurnMark::JobEnd)
        })
        .count();
    assert_eq!(job_end_after, 1, "no second delivery on restart");
}

#[test]
fn keyed_ack_clears_unread_to_zero() {
    let lab = Lab::new(false, 60);
    let (order, rec) = lab.publish_cancelled_report("ack-flow");
    let report = rec.report;

    // 1. Non-machine caller refused on gpu.report.intake (Gate power refusal preserved; Owner/seat with power gets gpu.report_denied).
    assert_eq!(
        lab.lead.cli_refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::REPORT_INTAKE.as_str(),
            &ReportIntake {
                report,
                lead: lab.lead.person,
                opening: test_id("fake-open"),
                receipt: test_id("fake-rcpt"),
            },
            None,
        ),
        "grant.missing_power"
    );
    assert_eq!(
        lab.owner_cli_refusal_word(
            gpu_verbs::REPORT_INTAKE.as_str(),
            &ReportIntake {
                report,
                lead: lab.lead.person,
                opening: test_id("fake-open"),
                receipt: test_id("fake-rcpt"),
            },
        ),
        gpu_words::REPORT_DENIED.as_str()
    );

    // 2. Lead ack before durable intake -> gpu.report_not_ready.
    let ack_call = format!("job-ack/{}/{}", lab.vault_id.to_hex(), report.to_hex());
    assert_eq!(
        lab.lead.cli_refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::REPORT_ACK.as_str(),
            &ReportAck {
                report,
                intake: test_id("missing-intake"),
                key: report.to_stored().to_vec(),
            },
            Some(&ack_call),
        ),
        gpu_words::REPORT_NOT_READY.as_str()
    );

    // 3. Incomplete opening turn -> home machine gpu.report.intake refused gpu.report_not_ready.
    let (opening, open_rcpt) =
        lab.post_lead_turn("opened turn incomplete", None, TalkEnd::Incomplete);
    assert_eq!(
        lab.machine_cli_refusal_word(
            gpu_verbs::REPORT_INTAKE.as_str(),
            &ReportIntake {
                report,
                lead: lab.lead.person,
                opening,
                receipt: open_rcpt,
            },
        ),
        gpu_words::REPORT_NOT_READY.as_str()
    );

    // 4. Durably complete the opening turn -> home machine gpu.report.intake succeeds, returning intake_act!
    let (_, complete_rcpt) =
        lab.post_lead_turn("completed intake", Some(opening), TalkEnd::Complete);
    let intake_req = ReportIntake {
        report,
        lead: lab.lead.person,
        opening,
        receipt: complete_rcpt,
    };
    let (intake_act, _): (Id, _) =
        lab.machine_cli_done(gpu_verbs::REPORT_INTAKE.as_str(), &intake_req, None);

    // Exact replay returns original intake act id with zero changed rows; conflicting binding -> gpu.report_conflict.
    let (replay_act, replay_rcpt): (Id, Value) = lab.machine_cli_done(
        gpu_verbs::REPORT_INTAKE.as_str(),
        &intake_req,
        Some("intake-replay-2"),
    );
    assert_eq!(replay_act, intake_act);
    assert!(replay_rcpt["changed"].as_array().unwrap().is_empty());
    assert_eq!(
        lab.machine_cli_refusal_word(
            gpu_verbs::REPORT_INTAKE.as_str(),
            &ReportIntake {
                opening: test_id("other-opening"),
                ..intake_req.clone()
            },
        ),
        gpu_words::REPORT_CONFLICT.as_str()
    );

    // After intake (before ack): Received(report), ResultSeen.unread STILL true, unread_total STILL 1!
    let mid_status: OrderStatusSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order },
        None,
    );
    assert_eq!(mid_status.report, ReportState::Received(report));
    let mid_res: ResultSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::RESULT_READ.as_str(),
        &OrderRef { order },
        None,
    );
    assert!(mid_res.unread);
    let mid_page: ReportPageSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: None,
            limit: 16,
        },
        None,
    );
    assert_eq!(mid_page.unread_total, 1);

    // 5. Wrong intake or wrong key -> gpu.report_conflict.
    assert_eq!(
        lab.lead.cli_refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::REPORT_ACK.as_str(),
            &ReportAck {
                report,
                intake: test_id("wrong-intake"),
                key: report.to_stored().to_vec(),
            },
            None,
        ),
        gpu_words::REPORT_CONFLICT.as_str()
    );
    assert_eq!(
        lab.lead.cli_refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::REPORT_ACK.as_str(),
            &ReportAck {
                report,
                intake: intake_act,
                key: b"wrong-key".to_vec(),
            },
            None,
        ),
        gpu_words::REPORT_CONFLICT.as_str()
    );

    // 6. Keyed ack under named call `job-ack/<vault>/<report>` clears unread to zero!
    let ack_args = ReportAck {
        report,
        intake: intake_act,
        key: report.to_stored().to_vec(),
    };
    let acked_id: Id = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_ACK.as_str(),
        &ack_args,
        Some(&ack_call),
    );
    assert_eq!(acked_id, report);

    let after_page: ReportPageSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: None,
            limit: 16,
        },
        None,
    );
    assert_eq!(after_page.unread_total, 0);
    assert_eq!(after_page.items[0].state, ReportState::Acked(report));
    let after_res: ResultSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::RESULT_READ.as_str(),
        &OrderRef { order },
        None,
    );
    assert!(!after_res.unread);

    // 7. Duplicate ack with same binding under a FRESH door call succeeds without writing pack rows again!
    let (dup_id, dup_rcpt): (Id, Value) = lab.lead.cli_done_with_receipt(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_ACK.as_str(),
        &ack_args,
        Some("fresh-transport-ack-replay"),
    );
    assert_eq!(dup_id, report);
    assert!(
        dup_rcpt["changed"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| !c["table"].as_str().unwrap_or("").starts_with("gpu.")),
        "duplicate ack must not write pack rows again: {dup_rcpt}"
    );

    // 8. Handover after consumption/ack -> gpu.report_conflict!
    assert_eq!(
        lab.owner_cli_refusal_word(
            gpu_verbs::REPORT_HANDOVER.as_str(),
            &ReportHandover {
                report,
                from: lab.lead.person,
                to: lab.successor.person,
                revision: lab.carry_revision,
            },
        ),
        gpu_words::REPORT_CONFLICT.as_str()
    );

    // 9. Handover on a second unread report: single handover to qualified successor, seals stale lead!
    let (order2, rec2) = lab.publish_cancelled_report("handover-flow");
    let report2 = rec2.report;
    // Non-Owner denied (Gate refusal preserved when power absent; gpu.report_denied even with grant).
    assert_eq!(
        lab.lead.cli_refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::REPORT_HANDOVER.as_str(),
            &ReportHandover {
                report: report2,
                from: lab.lead.person,
                to: lab.successor.person,
                revision: lab.carry_revision,
            },
            None,
        ),
        "grant.missing_power"
    );
    Lab::give_grant(
        &lab.owner_sock,
        lab.other.holder.clone(),
        lab.place,
        &[gpu_verbs::REPORT_HANDOVER.as_str()],
        json!({}),
    );
    assert_eq!(
        lab.other.cli_refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::REPORT_HANDOVER.as_str(),
            &ReportHandover {
                report: report2,
                from: lab.lead.person,
                to: lab.successor.person,
                revision: lab.carry_revision,
            },
            None,
        ),
        gpu_words::REPORT_DENIED.as_str()
    );
    // Unqualified successor (not in room / no powers / old carry revision) denied.
    assert_eq!(
        lab.owner_cli_refusal_word(
            gpu_verbs::REPORT_HANDOVER.as_str(),
            &ReportHandover {
                report: report2,
                from: lab.lead.person,
                to: lab.successor.person,
                revision: test_id("bogus-rev"),
            },
        ),
        gpu_words::REPORT_DENIED.as_str()
    );

    // Enroll successor Mina into room, grant consuming-lead powers, update talk.carry -> new Owner revision!
    Lab::owner_call_on(
        &lab.owner_sock,
        "scope.add_to_room",
        json!({"room": lab.room.to_hex(), "who": lab.successor.person.to_hex(), "history": "Full", "role": null}),
        json!(lab.place),
    );
    Lab::give_grant(
        &lab.owner_sock,
        lab.successor.holder.clone(),
        lab.place,
        &[
            gpu_verbs::ORDER_STATUS.as_str(),
            gpu_verbs::REPORT_PAGE.as_str(),
            gpu_verbs::REPORT_ACK.as_str(),
        ],
        json!({}),
    );
    let rev2 = Lab::set_carry_on(&lab.owner_sock, lab.place, lab.room, lab.successor.person);

    // Before handover: changing talk.carry without handover seals BOTH former lead and successor!
    let sealed_former: ReportPageSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: None,
            limit: 16,
        },
        None,
    );
    assert!(sealed_former.items.is_empty());
    let sealed_succ: ReportPageSeen = lab.successor.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: None,
            limit: 16,
        },
        None,
    );
    assert!(sealed_succ.items.is_empty());

    // Direct Owner executes handover under verified rev2!
    let ho_args = ReportHandover {
        report: report2,
        from: lab.lead.person,
        to: lab.successor.person,
        revision: rev2,
    };
    let ho_out: Id = lab.owner_cli_done(gpu_verbs::REPORT_HANDOVER.as_str(), &ho_args);
    assert_eq!(ho_out, report2);
    // Exact replay returns report2; second handover fails with gpu.report_conflict!
    let ho_replay: Id = lab.owner_cli_done(gpu_verbs::REPORT_HANDOVER.as_str(), &ho_args);
    assert_eq!(ho_replay, report2);
    assert_eq!(
        lab.owner_cli_refusal_word(
            gpu_verbs::REPORT_HANDOVER.as_str(),
            &ReportHandover {
                report: report2,
                from: lab.successor.person,
                to: lab.other.person,
                revision: rev2,
            },
        ),
        gpu_words::REPORT_CONFLICT.as_str()
    );

    // Successor Mina now sees report2 on REPORT_PAGE and ORDER_STATUS; stale former lead Nora is rejected!
    let succ_page: ReportPageSeen = lab.successor.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: None,
            limit: 16,
        },
        None,
    );
    assert_eq!(succ_page.items.len(), 1);
    assert_eq!(succ_page.items[0].report, report2);
    assert_eq!(succ_page.unread_total, 1);
    let succ_status: OrderStatusSeen = lab.successor.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order: order2 },
        None,
    );
    assert_eq!(succ_status.report, ReportState::Unread(report2));
    assert_eq!(
        lab.lead.cli_refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::ORDER_STATUS.as_str(),
            &OrderRef { order: order2 },
            None,
        ),
        gpu_words::REPORT_DENIED.as_str()
    );
    assert_eq!(
        lab.lead.cli_refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::RESULT_READ.as_str(),
            &OrderRef { order: order2 },
            None,
        ),
        gpu_words::RESULT_DENIED.as_str()
    );

    // Removing successor from room seals access without retargeting!
    Lab::owner_call_on(
        &lab.owner_sock,
        "scope.remove_from_room",
        json!({"room": lab.room.to_hex(), "who": lab.successor.person.to_hex()}),
        json!(lab.place),
    );
    let after_rm: ReportPageSeen = lab.successor.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: None,
            limit: 16,
        },
        None,
    );
    assert!(after_rm.items.is_empty());
    assert_eq!(
        lab.successor.cli_refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::ORDER_STATUS.as_str(),
            &OrderRef { order: order2 },
            None,
        ),
        gpu_words::REPORT_DENIED.as_str()
    );
}

#[test]
fn pages_newest_first_with_id_tiebreak() {
    let lab = Lab::new(false, 60);
    let base = now_epoch_ms();

    // Publish 4 reports: one at base+1000, TWO simultaneous at base+2000, and one at base+3000!
    lab.clock.pin(base + 1_000);
    let (o_old, r_old) = lab.publish_cancelled_report("page-old");

    lab.clock.pin(base + 2_000);
    let (o_sim_a, r_sim_a) = lab.publish_cancelled_report("page-sim-a");
    let (o_sim_b, r_sim_b) = lab.publish_cancelled_report("page-sim-b");

    lab.clock.pin(base + 3_000);
    let (o_new, r_new) = lab.publish_cancelled_report("page-new");

    // Ack the oldest report to verify acked history stays in page while unread_total excludes it!
    lab.clock.pin(base + 4_000);
    let (open_turn, open_rcpt) = lab.post_lead_turn("done old", None, TalkEnd::Complete);
    let (intake_act, _): (Id, _) = lab.machine_cli_done(
        gpu_verbs::REPORT_INTAKE.as_str(),
        &ReportIntake {
            report: r_old.report,
            lead: lab.lead.person,
            opening: open_turn,
            receipt: open_rcpt,
        },
        None,
    );
    let _: Id = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_ACK.as_str(),
        &ReportAck {
            report: r_old.report,
            intake: intake_act,
            key: r_old.report.to_stored().to_vec(),
        },
        Some(&format!(
            "job-ack/{}/{}",
            lab.vault_id.to_hex(),
            r_old.report.to_hex()
        )),
    );
    lab.clock.unpin();

    // Expected order: r_new (3000), max(r_sim_a, r_sim_b) (2000), min(r_sim_a, r_sim_b) (2000), r_old (1000).
    let (sim_hi, sim_lo) = if r_sim_a.report > r_sim_b.report {
        (r_sim_a.clone(), r_sim_b.clone())
    } else {
        (r_sim_b.clone(), r_sim_a.clone())
    };
    let expected_ids = vec![r_new.report, sim_hi.report, sim_lo.report, r_old.report];

    // Page with limit=2 and follow `next`.
    let p1: ReportPageSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: None,
            limit: 2,
        },
        None,
    );
    assert_eq!(p1.unread_total, 3);
    assert_eq!(p1.items.len(), 2);
    assert_eq!(p1.items[0].report, r_new.report);
    assert_eq!(p1.items[0].at, Moment(base + 3_000));
    assert_eq!(p1.items[1].report, sim_hi.report);
    assert_eq!(p1.items[1].at, Moment(base + 2_000));
    assert_eq!(p1.next, Some((Moment(base + 2_000), sim_hi.report)));

    let p2: ReportPageSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: p1.next,
            limit: 2,
        },
        None,
    );
    assert_eq!(p2.unread_total, 3);
    assert_eq!(p2.items.len(), 2);
    assert_eq!(p2.items[0].report, sim_lo.report);
    assert_eq!(p2.items[0].at, Moment(base + 2_000));
    assert_eq!(p2.items[1].report, r_old.report);
    assert_eq!(p2.items[1].at, Moment(base + 1_000));
    assert_eq!(p2.items[1].state, ReportState::Acked(r_old.report));
    assert_eq!(p2.next, None);

    // Full page with limit=64 matches exact order.
    let all: ReportPageSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: None,
            limit: 64,
        },
        None,
    );
    let got_ids: Vec<Id> = all.items.iter().map(|i| i.report).collect();
    assert_eq!(got_ids, expected_ids);
    assert_eq!(all.next, None);
    assert_eq!(all.unread_total, 3);

    // Invalid limits 0 and 65 -> gpu.input_unreadable.
    for bad_limit in [0, 65] {
        assert_eq!(
            lab.lead.cli_refusal_word(
                &lab.seats_sock,
                lab.place,
                gpu_verbs::REPORT_PAGE.as_str(),
                &ReportPageAsk {
                    after: None,
                    limit: bad_limit,
                },
                None,
            ),
            gpu_words::INPUT_UNREADABLE.as_str()
        );
    }

    // Invalid cursor -> gpu.report_denied.
    assert_eq!(
        lab.lead.cli_refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::REPORT_PAGE.as_str(),
            &ReportPageAsk {
                after: Some((Moment(base + 2_000), test_id("fabricated-cursor"))),
                limit: 10,
            },
            None,
        ),
        gpu_words::REPORT_DENIED.as_str()
    );

    // Hook start lists the 3 owed Unread reports in exact descending page order (excluding acked r_old)!
    let ctx = lab
        .lead
        .hook_start(&lab.seats_sock, lab.place, lab.room, None);
    let l1 = format!(
        "job report {} order {} result {}",
        r_new.report.to_hex(),
        o_new.to_hex(),
        r_new.handle.to_hex()
    );
    let sim_hi_order = if sim_hi.report == r_sim_a.report {
        o_sim_a
    } else {
        o_sim_b
    };
    let sim_lo_order = if sim_lo.report == r_sim_a.report {
        o_sim_a
    } else {
        o_sim_b
    };
    let l2 = format!(
        "job report {} order {} result {}",
        sim_hi.report.to_hex(),
        sim_hi_order.to_hex(),
        sim_hi.handle.to_hex()
    );
    let l3 = format!(
        "job report {} order {} result {}",
        sim_lo.report.to_hex(),
        sim_lo_order.to_hex(),
        sim_lo.handle.to_hex()
    );
    let l_acked = format!(
        "job report {} order {} result {}",
        r_old.report.to_hex(),
        o_old.to_hex(),
        r_old.handle.to_hex()
    );
    let p_1 = ctx
        .find(&l1)
        .unwrap_or_else(|| panic!("missing l1 in:\n{ctx}"));
    let p_2 = ctx
        .find(&l2)
        .unwrap_or_else(|| panic!("missing l2 in:\n{ctx}"));
    let p_3 = ctx
        .find(&l3)
        .unwrap_or_else(|| panic!("missing l3 in:\n{ctx}"));
    assert!(p_1 < p_2 && p_2 < p_3, "wrong order in hook start:\n{ctx}");
    assert!(
        !ctx.contains(&l_acked),
        "acked report must not appear as owed:\n{ctx}"
    );
}

#[test]
fn other_seat_sees_no_ids_amounts_or_handles() {
    let lab = Lab::new(true, 60);
    let (dispatch, request) = lab.build_dispatch("secret-job", 8_000);
    let ticket = lab
        .lead
        .job_authorize(&lab.seats_sock, lab.place, &dispatch);
    lab.backend
        .queue_auto_ticket(ticket.ticket, "private deliverable\n", "private ok");
    let placed: OrderOutcome = lab.carrier.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_PLACE_BOUND.as_str(),
        &Redemption {
            ticket: ticket.ticket,
            request,
            expected: Some(ticket),
        },
        None,
    );
    let order = placed.order;

    lab.wait_until("secret job published", || {
        let st: OrderStatusSeen = lab.lead.cli_done(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::ORDER_STATUS.as_str(),
            &OrderRef { order },
            None,
        );
        st.result.is_some()
    });
    let lead_status: OrderStatusSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order },
        None,
    );
    let lead_page: ReportPageSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: None,
            limit: 16,
        },
        None,
    );
    let item = &lead_page.items[0];
    let unknown_order = test_id("nonexistent-order");
    let unknown_report = test_id("nonexistent-report");

    // 1. Other seat (Bram) sees empty order list and None on order.by_key (even knowing Nora's request key!).
    let bram_list: Vec<OrderListed> = lab.other.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_LIST.as_str(),
        &(),
        None,
    );
    assert!(bram_list.is_empty(), "foreign bound order leaked in list");
    let bram_keyed: OrderFound = lab.other.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_BY_KEY.as_str(),
        &request.to_stored().to_vec(),
        None,
    );
    assert_eq!(bram_keyed, None);

    // 2. Identical refusal word for foreign vs unknown order id on order.read, order.status, output.read (no oracle!).
    let w_read_foreign = lab.other.cli_refusal_word(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_READ.as_str(),
        &OrderRef { order },
        None,
    );
    let w_read_unknown = lab.other.cli_refusal_word(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_READ.as_str(),
        &OrderRef {
            order: unknown_order,
        },
        None,
    );
    assert_eq!(w_read_foreign, w_read_unknown);
    assert_eq!(w_read_foreign, gpu_words::NO_SUCH_ORDER.as_str());

    let w_status_foreign = lab.other.cli_refusal_word(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order },
        None,
    );
    let w_status_unknown = lab.other.cli_refusal_word(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef {
            order: unknown_order,
        },
        None,
    );
    assert_eq!(w_status_foreign, w_status_unknown);
    assert_eq!(w_status_foreign, gpu_words::REPORT_DENIED.as_str());

    let w_out_foreign = lab.other.cli_refusal_word(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::OUTPUT_READ.as_str(),
        &OutputAsk {
            order,
            n: 1,
            name: None,
            from: 0,
            len: 0,
        },
        None,
    );
    let w_out_unknown = lab.other.cli_refusal_word(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::OUTPUT_READ.as_str(),
        &OutputAsk {
            order: unknown_order,
            n: 1,
            name: None,
            from: 0,
            len: 0,
        },
        None,
    );
    assert_eq!(w_out_foreign, w_out_unknown);

    // 3. Result read, report page, foreign vs invalid cursor, report ack, and machine list all denied / empty!
    assert_eq!(
        lab.other.cli_refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::RESULT_READ.as_str(),
            &OrderRef { order },
            None,
        ),
        gpu_words::RESULT_DENIED.as_str()
    );
    let bram_page: ReportPageSeen = lab.other.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: None,
            limit: 16,
        },
        None,
    );
    assert!(bram_page.items.is_empty());
    assert_eq!(bram_page.next, None);
    assert_eq!(bram_page.unread_total, 0);

    let w_cur_foreign = lab.other.cli_refusal_word(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: Some((item.at, item.report)),
            limit: 16,
        },
        None,
    );
    let w_cur_invalid = lab.other.cli_refusal_word(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: Some((item.at, unknown_report)),
            limit: 16,
        },
        None,
    );
    assert_eq!(w_cur_foreign, w_cur_invalid);
    assert_eq!(w_cur_foreign, gpu_words::REPORT_DENIED.as_str());

    assert_eq!(
        lab.other.cli_refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::REPORT_ACK.as_str(),
            &ReportAck {
                report: item.report,
                intake: test_id("any"),
                key: item.report.to_stored().to_vec(),
            },
            None,
        ),
        gpu_words::REPORT_DENIED.as_str()
    );
    assert_eq!(
        lab.other.cli_refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::MACHINE_LIST.as_str(),
            &(),
            None,
        ),
        gpu_words::REPORT_DENIED.as_str()
    );

    // 4. Hook start as Bram reveals NONE of Nora's ids, handles, reservation id, or amounts.
    let bram_ctx = lab
        .other
        .hook_start(&lab.seats_sock, lab.place, lab.room, None);
    for forbidden in [
        order.to_hex(),
        item.report.to_hex(),
        item.handle.to_hex(),
        request.to_hex(),
        lead_status.reservation.unwrap().to_hex(),
    ] {
        assert!(
            !bram_ctx.contains(&forbidden),
            "other seat hook start leaked {forbidden}:\n{bram_ctx}"
        );
    }

    // 5. Legacy unbound order remains visible on order.list / order.read, while order.status rejects unbound orders.
    let unbound_pin = WorkloadPin {
        scope_form: Name::new("local"),
        spec: b"legacy-unbound".to_vec(),
        args: vec!["run".into()],
        outputs: vec!["out.txt".into()],
        network: NETWORK_NONE,
        require: vec![],
        request: Request::default(),
        retry_safe: false,
        resumable: false,
    };
    let wref: WorkloadRef = lab.other.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::WORKLOAD_PIN.as_str(),
        &unbound_pin,
        None,
    );
    let unbound: OrderOutcome = lab.other.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_PLACE.as_str(),
        &PlaceArgs {
            workload: wref.workload,
            request: None,
            cutoff_ms: Some(5_000),
            limits: Limits::default(),
            wishes: Wishes::default(),
            class: OrderClass::Normal,
            wait: Wait::Open,
            retry_on: vec![],
            rent_from: None,
            after: None,
            output_to: None,
        },
        None,
    );
    let seen_unbound: OrderSeen = lab.other.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_READ.as_str(),
        &OrderRef {
            order: unbound.order,
        },
        None,
    );
    assert_eq!(seen_unbound.order, unbound.order);
    assert_eq!(
        lab.owner_cli_refusal_word(
            gpu_verbs::ORDER_STATUS.as_str(),
            &OrderRef {
                order: unbound.order
            },
        ),
        gpu_words::REPORT_DENIED.as_str()
    );
}

#[test]
fn received_report_not_redelivered_on_reopen_while_unread_until_ack() {
    let lab = Lab::new(false, 60);
    let base = now_epoch_ms();
    lab.clock.pin(base);

    let (order1, rec1) = lab.publish_cancelled_report("reopen-r1");
    let report1 = rec1.report;
    let line1 = format!(
        "job report {} order {} result {}",
        report1.to_hex(),
        order1.to_hex(),
        rec1.handle.to_hex()
    );

    // 1. First real kit opening presents Unread report1 and opens an Incomplete turn naming it.
    lab.clock.pin(base + 1_000);
    let ctx1 = lab.lead.hook_start_with_session(
        &lab.seats_sock,
        lab.place,
        lab.room,
        Some("reopen-sess-1"),
        Some("check job report"),
    );
    assert!(
        ctx1.contains(&line1),
        "first opening must present Unread report1:\n{ctx1}"
    );
    let open_turn = lab
        .room_page()
        .turns
        .into_iter()
        .rev()
        .find(|t| t.row.author == lab.lead.person && t.end == TalkEnd::Incomplete)
        .expect("hook start opened an Incomplete turn")
        .turn;

    // 2. While the opening turn is still Incomplete, reopening MUST still present identical report1.
    let ctx_incomplete = lab
        .lead
        .hook_start(&lab.seats_sock, lab.place, lab.room, None);
    assert!(
        ctx_incomplete.contains(&line1),
        "incomplete intake must keep identical report1 presented on next opening:\n{ctx_incomplete}"
    );
    let page_unread: ReportPageSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: None,
            limit: 16,
        },
        None,
    );
    assert_eq!(page_unread.unread_total, 1);
    assert_eq!(page_unread.items[0].state, ReportState::Unread(report1));

    // 3. Durably complete the opening turn -> home host reconciles intake to Received WITHOUT acking yet.
    lab.clock.pin(base + 2_000);
    let _ = lab.post_lead_turn(
        "completed opening intake",
        Some(open_turn),
        TalkEnd::Complete,
    );
    let page_received: ReportPageSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: None,
            limit: 16,
        },
        None,
    );
    assert_eq!(
        page_received.unread_total, 1,
        "Received stays counted in unread_total"
    );
    assert_eq!(page_received.items.len(), 1);
    assert_eq!(page_received.items[0].state, ReportState::Received(report1));
    let st_received: OrderStatusSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order: order1 },
        None,
    );
    assert_eq!(st_received.report, ReportState::Received(report1));
    let res_received: ResultSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::RESULT_READ.as_str(),
        &OrderRef { order: order1 },
        None,
    );
    assert!(
        res_received.unread,
        "ResultSeen.unread stays true while Received"
    );

    // 4. Reopening while report1 is Received MUST NOT deliver/present report1 a second time,
    //    while unread_total stays non-zero until keyed ack!
    lab.clock.pin(base + 3_000);
    let ctx_reopen = lab.lead.hook_start_with_session(
        &lab.seats_sock,
        lab.place,
        lab.room,
        Some("reopen-sess-2"),
        Some("reopen while received"),
    );
    assert!(
        !ctx_reopen.contains(&line1) && !ctx_reopen.contains(&report1.to_hex()),
        "already-Received report1 must NOT be presented a second time on reopen:\n{ctx_reopen}"
    );
    let page_still_received: ReportPageSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: None,
            limit: 16,
        },
        None,
    );
    assert_eq!(page_still_received.unread_total, 1);
    assert_eq!(
        page_still_received.items[0].state,
        ReportState::Received(report1)
    );

    // 5. Publish a second Unread report2 while report1 is still Received:
    //    hook start presents ONLY Unread report2, never re-presenting Received report1.
    lab.clock.pin(base + 4_000);
    let (order2, rec2) = lab.publish_cancelled_report("reopen-r2");
    let report2 = rec2.report;
    let line2 = format!(
        "job report {} order {} result {}",
        report2.to_hex(),
        order2.to_hex(),
        rec2.handle.to_hex()
    );
    let page_both: ReportPageSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: None,
            limit: 16,
        },
        None,
    );
    assert_eq!(page_both.unread_total, 2);
    assert_eq!(page_both.items[0].state, ReportState::Unread(report2));
    assert_eq!(page_both.items[1].state, ReportState::Received(report1));

    let ctx_mixed = lab
        .lead
        .hook_start(&lab.seats_sock, lab.place, lab.room, None);
    assert!(
        ctx_mixed.contains(&line2),
        "new Unread report2 must be presented:\n{ctx_mixed}"
    );
    assert!(
        !ctx_mixed.contains(&line1),
        "already-Received report1 must NOT be re-presented alongside report2:\n{ctx_mixed}"
    );

    // 6. Keyed ack clears report1 to Acked and drops unread_total from 2 to 1.
    let lead_key = door::OwnKey::open(&lab.lead.folder).unwrap();
    let proofs = host_node::door::fresh_proofs_as(&lab.seats_sock, &lead_key, 1).unwrap();
    let calls_json: Vec<Value> = proofs
        .into_iter()
        .map(|(call, as_)| json!({"call": call, "as": as_}))
        .collect();
    let intake_reply = host_node::door::ask_raw(
        &lab.seats_sock,
        "report_intake_for",
        &json!({"place": lab.place, "calls": calls_json}).to_string(),
    )
    .unwrap();
    assert_eq!(intake_reply["result"]["status"], "ok");
    let intake_items = intake_reply["result"]["items"].as_array().unwrap();
    assert_eq!(intake_items.len(), 1);
    assert_eq!(intake_items[0]["report"], report1.to_hex());
    let intake1 = decode_hex_id(&intake_items[0]["intake"]);

    let ack_call = format!("job-ack/{}/{}", lab.vault_id.to_hex(), report1.to_hex());
    let acked_id: Id = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_ACK.as_str(),
        &ReportAck {
            report: report1,
            intake: intake1,
            key: report1.to_stored().to_vec(),
        },
        Some(&ack_call),
    );
    assert_eq!(acked_id, report1);
    let page_after_ack: ReportPageSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: None,
            limit: 16,
        },
        None,
    );
    assert_eq!(page_after_ack.unread_total, 1);
    assert_eq!(page_after_ack.items[0].state, ReportState::Unread(report2));
    assert_eq!(page_after_ack.items[1].state, ReportState::Acked(report1));
    let res1_after: ResultSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::RESULT_READ.as_str(),
        &OrderRef { order: order1 },
        None,
    );
    assert!(!res1_after.unread);
}

#[test]
fn reconciles_pending_ack_past_first_64_item_page() {
    let lab = Lab::new(false, 60);
    let base = now_epoch_ms();
    let pin = lab.fixture.workload_pin("RESULT", 1_000);
    let pinned: WorkloadRef = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::WORKLOAD_PIN.as_str(),
        &pin,
        None,
    );
    let lead_key = door::OwnKey::open(&lab.lead.folder).unwrap();
    let machine_key = door::OwnKey::open(&lab.keys).unwrap();

    // Publish 66 bound reports with strictly increasing timestamps:
    // - i = 0 (oldest): r_page2_received -> will sit on page 2 (index 65, past the 64-item page 1)
    // - i = 1: r_page2_unread -> sits on page 2 (index 64) as Unread
    // - i = 2..66: 64 newer reports filling page 1 completely (all Acked so page 1 has ZERO Received items!)
    let mut all = Vec::with_capacity(66);
    for i in 0..66usize {
        lab.clock.pin(base + (i as u64) * 10);
        let (order, rec) = lab.publish_cancelled_report_fast(&format!("p66-{i}"), pinned.workload);
        all.push((order, rec));
    }
    let (order_old, rec_old) = all[0].clone();
    let report_old = rec_old.report;
    let (order_p2_unread, rec_p2_unread) = all[1].clone();
    let report_p2_unread = rec_p2_unread.report;

    // One complete lead turn after all 66 publications serves as verified durable opening evidence.
    lab.clock.pin(base + 1_000);
    let (complete_turn, complete_rcpt) =
        lab.post_lead_turn("batch durable intake", None, TalkEnd::Complete);

    // Intake r_page2_received (index 0) and leave it Received (pending ack on page 2!).
    let intake_old: Id = lab.door_done_raw(
        &lab.seats_sock,
        &machine_key,
        gpu_verbs::REPORT_INTAKE.as_str(),
        &ReportIntake {
            report: report_old,
            lead: lab.lead.person,
            opening: complete_turn,
            receipt: complete_rcpt,
        },
        None,
    );

    // Intake AND ack all 64 page-1 reports (i = 2..66) so page 1 has 64 Acked items and 0 Received items!
    for (_, rec) in &all[2..] {
        let intake: Id = lab.door_done_raw(
            &lab.seats_sock,
            &machine_key,
            gpu_verbs::REPORT_INTAKE.as_str(),
            &ReportIntake {
                report: rec.report,
                lead: lab.lead.person,
                opening: complete_turn,
                receipt: complete_rcpt,
            },
            None,
        );
        let ack_call = format!("job-ack/{}/{}", lab.vault_id.to_hex(), rec.report.to_hex());
        let acked: Id = lab.door_done_raw(
            &lab.seats_sock,
            &lead_key,
            gpu_verbs::REPORT_ACK.as_str(),
            &ReportAck {
                report: rec.report,
                intake,
                key: rec.report.to_stored().to_vec(),
            },
            Some(&ack_call),
        );
        assert_eq!(acked, rec.report);
    }

    // Verify page 1 (64 items) does NOT contain report_old, and page 2 holds both report_p2_unread and report_old.
    let page1: ReportPageSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: None,
            limit: 64,
        },
        None,
    );
    assert_eq!(page1.items.len(), 64);
    assert_eq!(page1.unread_total, 2);
    assert!(
        page1
            .items
            .iter()
            .all(|i| i.report != report_old && matches!(i.state, ReportState::Acked(_))),
        "page 1 must hold only the 64 newer Acked reports"
    );
    let next_cursor = page1
        .next
        .expect("page 1 must return next cursor to page 2");
    let page2: ReportPageSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: Some(next_cursor),
            limit: 64,
        },
        None,
    );
    assert_eq!(page2.items.len(), 2);
    assert_eq!(page2.next, None);
    assert_eq!(page2.unread_total, 2);
    assert_eq!(page2.items[0].report, report_p2_unread);
    assert_eq!(page2.items[0].state, ReportState::Unread(report_p2_unread));
    assert_eq!(page2.items[1].report, report_old);
    assert_eq!(page2.items[1].state, ReportState::Received(report_old));

    // Verify `hook start` paginates past page 1 to show Unread report_p2_unread while NOT redelivering Received report_old.
    let hook_ctx = lab
        .lead
        .hook_start(&lab.seats_sock, lab.place, lab.room, None);
    let expected_unread_line = format!(
        "job report {} order {} result {}",
        report_p2_unread.to_hex(),
        order_p2_unread.to_hex(),
        rec_p2_unread.handle.to_hex()
    );
    assert!(
        hook_ctx.contains(&expected_unread_line),
        "hook start must paginate past page 1 for Unread report_p2_unread:\n{hook_ctx}"
    );
    assert!(
        !hook_ctx.contains(&report_old.to_hex()),
        "hook start must NOT re-present already-Received report_old on page 2:\n{hook_ctx}"
    );

    // Temporarily revoke lead's gpu.report.ack (keeping gpu.report.page & room reads intact!)
    // so `send_report_ack` fails while `reconcile_reports` runs in the real shipping clock.
    // The clock MUST paginate past page 1, persist the pending ack for report_old, AND NOT
    // discard it when `send_report_ack` fails even though report_old is absent from page 1!
    Lab::owner_call_on(
        &lab.owner_sock,
        "grant.take_back",
        json!({"grant": lab.lead_grant}),
        json!(lab.place),
    );
    Lab::give_grant(
        &lab.owner_sock,
        lab.lead.holder.clone(),
        lab.place,
        &[
            powers::READ.as_str(),
            gpu_verbs::ORDER_STATUS.as_str(),
            gpu_verbs::RESULT_READ.as_str(),
            gpu_verbs::REPORT_PAGE.as_str(),
            talk_verbs::READ_ROOM.as_str(),
            talk_verbs::READ_TURN.as_str(),
            "setting.read",
        ],
        json!({}),
    );

    let profile = lab.write_profile("#!/bin/sh\necho quiet\n");
    let pending_file = lab
        .root
        .path()
        .join("home/.oneiron/clock")
        .join(lab.vault_id.to_hex())
        .join(lab.place.world.to_hex())
        .join("report-acks")
        .join(lab.vault_id.to_hex())
        .join(report_old.to_hex());

    let clock = ClockProc::start(lab.root.path(), &profile);
    lab.wait_until(
        "clock discovers page-2 Received report and persists pending ack",
        || pending_file.exists(),
    );
    // Allow multiple clock sweeps while ack is failing; pending ack MUST remain persisted!
    thread::sleep(Duration::from_secs(2));
    assert!(
        pending_file.exists(),
        "pending ack file for page-2 Received report must NOT be discarded when absent from page 1"
    );
    let saved_json: Value = serde_json::from_slice(&fs::read(&pending_file).unwrap()).unwrap();
    assert_eq!(saved_json["report"], report_old.to_hex());
    assert_eq!(saved_json["intake"], intake_old.to_hex());

    let p2_still: ReportPageSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: Some(next_cursor),
            limit: 64,
        },
        None,
    );
    assert_eq!(p2_still.items[1].state, ReportState::Received(report_old));
    assert_eq!(p2_still.unread_total, 2);

    // Restore gpu.report.ack -> next clock sweep reconciles page-2 pending ack to Acked and clears the file!
    Lab::give_grant(
        &lab.owner_sock,
        lab.lead.holder.clone(),
        lab.place,
        &[gpu_verbs::REPORT_ACK.as_str()],
        json!({}),
    );

    lab.wait_until(
        "clock reconciles page-2 pending ack once gpu.report.ack is restored",
        || {
            let p2: ReportPageSeen = lab.lead.cli_done(
                &lab.seats_sock,
                lab.place,
                gpu_verbs::REPORT_PAGE.as_str(),
                &ReportPageAsk {
                    after: Some(next_cursor),
                    limit: 64,
                },
                None,
            );
            p2.unread_total == 1
                && p2.items[1].state == ReportState::Acked(report_old)
                && !pending_file.exists()
        },
    );
    clock.stop();

    let res_old_after: ResultSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::RESULT_READ.as_str(),
        &OrderRef { order: order_old },
        None,
    );
    assert!(
        !res_old_after.unread,
        "page-2 report unread must clear after reconciled ack"
    );
    let st_old_after: OrderStatusSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order: order_old },
        None,
    );
    assert_eq!(st_old_after.report, ReportState::Acked(report_old));
}

#[test]
fn placed_shortage_blocker_visible_before_serve_and_clear_when_ample() {
    let lab = Lab::new(true, 60);

    // Wait for initial machine offer with execution=on to be published.
    lab.wait_until("machine offer online", || {
        let machines: Vec<MachineSeen> = lab.owner_cli_done(gpu_verbs::MACHINE_LIST.as_str(), &());
        machines
            .iter()
            .any(|m| m.machine == lab.machine_id && m.offer.execution.as_str() == "on")
    });

    // Keep the offer fresh and pause serving for 60s so gpu.loop.place commits Placed { n: 1 }
    // while gpu.loop.serve has NOT yet run on the placement.
    Lab::owner_set_setting(
        &lab.owner_sock,
        &gpu_keys::OFFER_STALE_AFTER_MS,
        SettingValue::Int(120_000),
    );
    let slow_serve = Trigger::Every {
        period_ms: 60_000,
        first: None,
    }
    .to_value();
    Lab::owner_set_setting(&lab.owner_sock, &gpu_keys::LOOP_SERVE_EVERY, slow_serve);

    // Trigger a short line cap (1s < 8s) before placing.
    lab.set_line_cap(1);
    let (dispatch, request) = lab.build_dispatch("pre-serve-shortage", 8_000);
    let ticket = lab
        .lead
        .job_authorize(&lab.seats_sock, lab.place, &dispatch);
    let placed: OrderOutcome = lab.carrier.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_PLACE_BOUND.as_str(),
        &Redemption {
            ticket: ticket.ticket,
            request,
            expected: Some(ticket.clone()),
        },
        None,
    );
    let order = placed.order;

    let mut first_placed: Option<OrderStatusSeen> = None;
    lab.wait_until("first PlacedNoAttempt before serve", || {
        let st: OrderStatusSeen = lab.lead.cli_done(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::ORDER_STATUS.as_str(),
            &OrderRef { order },
            None,
        );
        if st.phase == StatusPhase::PlacedNoAttempt {
            first_placed = Some(st);
            true
        } else {
            false
        }
    });
    let st_short_line = first_placed.expect("first PlacedNoAttempt status");
    assert_eq!(st_short_line.phase, StatusPhase::PlacedNoAttempt);
    assert_eq!(st_short_line.machine, Some(lab.machine_id));
    assert_eq!(st_short_line.latest, None);
    assert_eq!(
        st_short_line.blocker.as_ref().map(|b| &b.word),
        Some(&gpu_words::CAP_FULL),
        "short line.cap must project CAP_FULL immediately on PlacedNoAttempt"
    );
    assert_eq!(st_short_line.reason, Some(gpu_words::CAP_FULL));
    assert_eq!(st_short_line.reservation, None);
    assert_eq!(st_short_line.maximum, None);
    assert_eq!(lab.backend.total_execs(), 0);

    // Raising line.cap back to ample (60s) before serve runs clears the projected blocker.
    lab.set_line_cap(60);
    let st_ample: OrderStatusSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order },
        None,
    );
    assert_eq!(st_ample.phase, StatusPhase::PlacedNoAttempt);
    assert_eq!(st_ample.blocker, None);
    assert_eq!(st_ample.reason, None);
    assert_eq!(st_ample.reservation, None);
    assert_eq!(st_ample.maximum, None);
    assert_eq!(lab.backend.total_execs(), 0);

    // Short signed budget.limits person cap (3s < 8s) with ample line.cap (60s) also projects CAP_FULL!
    let mk_limit = |person: Option<Id>, cap: u64| PolicyLimit {
        scope: PolicyScope {
            line: LineKey {
                provider: "linux-scope".into(),
                payer: lab.owner_person,
                class: PolicyClass::ComputeSeconds,
                unit: Name::new("second"),
            },
            place: lab.place,
            account: None,
            person,
            tree: None,
            project: None,
            purpose: None,
        },
        aliases: vec![],
        owner: lab.owner_person,
        kind: PolicyKind::Authority,
        from: Moment(0),
        until: Moment(u64::MAX / 2),
        zone: "UTC".into(),
        windows: vec![],
        cap,
        max_price: None,
        slots: None,
        permission: test_id("limit-perm-short"),
    };
    let _: Value = Lab::owner_call_on(
        &lab.owner_sock,
        pack_budget_presets::verbs::LIMITS_CHANGE.as_str(),
        json!(PolicyChange {
            source: "person-policy".into(),
            place: lab.place,
            revision: 1,
            replaces: None,
            words: "Signed short person policy revision 1".into(),
            spoken_at: lab.clock.now().authority,
            limits: vec![mk_limit(Some(lab.lead.person), 3)],
        }),
        json!(lab.place),
    );
    let st_short_policy: OrderStatusSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order },
        None,
    );
    assert_eq!(st_short_policy.phase, StatusPhase::PlacedNoAttempt);
    assert_eq!(
        st_short_policy.blocker.as_ref().map(|b| &b.word),
        Some(&gpu_words::CAP_FULL),
        "short signed budget.limits person cap must project CAP_FULL immediately on PlacedNoAttempt"
    );
    assert_eq!(st_short_policy.reason, Some(gpu_words::CAP_FULL));
    assert_eq!(st_short_policy.reservation, None);
    assert_eq!(st_short_policy.maximum, None);
    assert_eq!(lab.backend.total_execs(), 0);
}

#[test]
fn handover_after_completed_intake_before_tick_refuses_conflict() {
    let mut lab = Lab::new(false, 60);
    let base = now_epoch_ms();
    lab.clock.pin(base);

    // Enroll qualified successor into room with consuming-lead and talk powers before the race.
    Lab::owner_call_on(
        &lab.owner_sock,
        "scope.add_to_room",
        json!({"room": lab.room.to_hex(), "who": lab.successor.person.to_hex(), "history": "Full", "role": null}),
        json!(lab.place),
    );
    Lab::owner_call_on(
        &lab.owner_sock,
        "grant.give_role",
        json!({"holder": lab.successor.holder, "role": roles::MEMBER.as_str(), "reach": {"At": lab.place}}),
        json!(lab.place),
    );
    Lab::give_grant(
        &lab.owner_sock,
        lab.successor.holder.clone(),
        lab.place,
        &[
            powers::READ.as_str(),
            gpu_verbs::ORDER_STATUS.as_str(),
            gpu_verbs::RESULT_READ.as_str(),
            gpu_verbs::REPORT_PAGE.as_str(),
            gpu_verbs::REPORT_ACK.as_str(),
            talk_verbs::TURN_POST.as_str(),
            talk_verbs::READ_ROOM.as_str(),
            talk_verbs::READ_TURN.as_str(),
            "setting.read",
        ],
        json!({}),
    );

    let (order1, rec1) = lab.publish_cancelled_report("handover-before-tick");
    let report1 = rec1.report;
    let line1 = format!(
        "job report {} order {} result {}",
        report1.to_hex(),
        order1.to_hex(),
        rec1.handle.to_hex()
    );

    // 1. Lead opens a real kit session presenting unread report1 and opens an Incomplete turn.
    lab.clock.pin(base + 1_000);
    let ctx1 = lab.lead.hook_start_with_session(
        &lab.seats_sock,
        lab.place,
        lab.room,
        Some("handover-race-sess-1"),
        Some("review unread job report"),
    );
    assert!(
        ctx1.contains(&line1),
        "first opening must present unread report1:\n{ctx1}"
    );
    let open_turn = lab
        .room_page()
        .turns
        .into_iter()
        .rev()
        .find(|t| t.row.author == lab.lead.person && t.end == TalkEnd::Incomplete)
        .expect("hook start opened an Incomplete turn")
        .turn;

    // 2. Immediately (inside ONE batched `calls` RPC so NO Host::tick() can run in between):
    //    - lead completes the opening turn (`talk.turn.post(..., end: Complete)`),
    //    - Owner rotates `talk.carry` to successor (`setting.set`),
    //    - Owner removes former lead from room (`scope.remove_from_room`).
    lab.clock.pin(base + 2_000);
    let lead_key = door::OwnKey::open(&lab.lead.folder).unwrap();
    let (post_call, post_proof) = door::fresh_proofs_as(&lab.owner_sock, &lead_key, 1)
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    let post_args = PostArgs {
        placing: TurnPlacing {
            room: lab.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![],
            once_for: None,
            continues: Some(open_turn),
            regenerates: None,
            started_session: None,
        },
        parts: vec![PartArgs {
            text: "completed opening intake".to_string(),
            quote: None,
        }],
        end: TalkEnd::Complete,
        level: None,
    };
    let post_raw = postcard::to_allocvec(&post_args).unwrap();
    let carry_key = format!("{}:*:*:*", lab.place.world.to_hex());
    let carry_entry = json!({
        "room": {"Text": lab.room.to_hex()},
        "lead": {"Text": lab.successor.person.to_hex()},
        "handlers": {"Map": {
            "ask": {"Map": {"via": {"Text": "relay"}, "accepts": {"List": [{"Text": "ask"}]}}},
            "job": {"Map": {"via": {"Text": "ticket"}, "accepts": {"List": [{"Text": "job"}]}}},
        }}
    });
    let batch_reply = door::ask(
        &lab.owner_sock,
        "calls",
        &json!({
            "calls": [
                {
                    "verb": talk_verbs::TURN_POST.as_str(),
                    "place": lab.place,
                    "args_raw": hex::encode(&post_raw),
                    "call": post_call,
                    "as": post_proof,
                },
                {
                    "verb": "setting.set",
                    "place": lab.place,
                    "args": {
                        "key": "talk.carry",
                        "place": "Vault",
                        "value": {"Map": {(carry_key): {"Map": carry_entry}}},
                    },
                    "call": door::fresh_name(),
                },
                {
                    "verb": "scope.remove_from_room",
                    "place": lab.place,
                    "args": {
                        "room": lab.room.to_hex(),
                        "who": lab.lead.person.to_hex(),
                    },
                    "call": door::fresh_name(),
                },
            ]
        }),
    )
    .expect("batched post + carry rotation + room removal");
    let answers = batch_reply["result"]["answers"]
        .as_array()
        .expect("batched answers array");
    assert_eq!(
        answers.len(),
        3,
        "expected 3 batched answers: {batch_reply}"
    );
    for (idx, ans) in answers.iter().enumerate() {
        assert_eq!(
            ans["result"]["answer"], "done",
            "batched call {idx} did not finish done: {ans}"
        );
    }
    assert_eq!(answers[1]["result"]["output"]["signed"], true);
    let rev2 = decode_hex_id(
        &answers[1]["result"]["receipt"]["acts"]
            .as_array()
            .expect("carry acts")[0],
    );

    // 3. Handover MUST refuse with gpu.report_conflict because durable intake won before rotation.
    assert_eq!(
        lab.owner_cli_refusal_word(
            gpu_verbs::REPORT_HANDOVER.as_str(),
            &ReportHandover {
                report: report1,
                from: lab.lead.person,
                to: lab.successor.person,
                revision: rev2,
            },
        ),
        gpu_words::REPORT_CONFLICT.as_str(),
        "durable intake must win over post-completion rotation/handover"
    );
    let owner_status: OrderStatusSeen = lab.owner_cli_done(
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order: order1 },
    );
    assert_eq!(
        owner_status.report,
        ReportState::Received(report1),
        "gpu.report.intake must be recorded in gpu.report_progress before rotation"
    );

    // Verify durable intake journal recorded intake_act for report1.
    let journal_path = lab.keys.join("report-intake.json");
    let journal_val: Value =
        serde_json::from_slice(&fs::read(&journal_path).expect("read report-intake.json"))
            .expect("parse report-intake.json");
    assert!(
        journal_val["entries"][report1.to_hex()]["intake_act"]
            .as_str()
            .is_some(),
        "report-intake.json must record intake_act for report1: {journal_val}"
    );

    // 4. Successor sees zero unread reports and never receives report1 a second time on open.
    let succ_page: ReportPageSeen = lab.successor.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: None,
            limit: 16,
        },
        None,
    );
    assert!(
        succ_page.items.is_empty(),
        "successor must not inherit already-intaked report1: {succ_page:?}"
    );
    assert_eq!(succ_page.unread_total, 0);

    lab.clock.pin(base + 3_000);
    let ctx_succ = lab.successor.hook_start_with_session(
        &lab.seats_sock,
        lab.place,
        lab.room,
        Some("handover-race-succ-1"),
        Some("check reports as successor"),
    );
    assert!(
        !ctx_succ.contains(&line1) && !ctx_succ.contains(&report1.to_hex()),
        "successor opening must never receive report1 a second time:\n{ctx_succ}"
    );

    // 5. Superseded pending entry in report-intake.json after a real handover is pruned on replay.
    Lab::owner_call_on(
        &lab.owner_sock,
        "scope.add_to_room",
        json!({"room": lab.room.to_hex(), "who": lab.lead.person.to_hex(), "history": "Full", "role": null}),
        json!(lab.place),
    );
    let _ = Lab::set_carry_on(&lab.owner_sock, lab.place, lab.room, lab.lead.person);
    let (order2, rec2) = lab.publish_cancelled_report("handover-prune-stale");
    let report2 = rec2.report;
    let rev3 = Lab::set_carry_on(&lab.owner_sock, lab.place, lab.room, lab.successor.person);
    let ho_out: Id = lab.owner_cli_done(
        gpu_verbs::REPORT_HANDOVER.as_str(),
        &ReportHandover {
            report: report2,
            from: lab.lead.person,
            to: lab.successor.person,
            revision: rev3,
        },
    );
    assert_eq!(ho_out, report2);

    lab.stop_door();
    let mut injected: Value =
        serde_json::from_slice(&fs::read(&journal_path).expect("read journal before inject"))
            .expect("parse journal before inject");
    injected["entries"]
        .as_object_mut()
        .expect("entries object")
        .insert(
            report2.to_hex(),
            json!({
                "report": report2,
                "order": order2,
                "place": lab.place,
                "lead": lab.lead.person,
                "opening": open_turn,
                "receipt": test_id("stale-superseded-receipt"),
                "intake_act": null,
            }),
        );
    fs::write(&journal_path, serde_json::to_vec(&injected).unwrap())
        .expect("write injected journal");
    lab.start_door();

    let succ_page2: ReportPageSeen = lab.successor.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::REPORT_PAGE.as_str(),
        &ReportPageAsk {
            after: None,
            limit: 16,
        },
        None,
    );
    assert_eq!(succ_page2.unread_total, 1);
    assert_eq!(succ_page2.items.len(), 1);
    assert_eq!(succ_page2.items[0].state, ReportState::Unread(report2));

    let after_prune: Value =
        serde_json::from_slice(&fs::read(&journal_path).expect("read pruned journal"))
            .expect("parse pruned journal");
    assert!(
        after_prune["entries"].get(report2.to_hex()).is_none(),
        "superseded pending entry for handed-over report2 must be pruned from report-intake.json: {after_prune}"
    );
    assert!(
        after_prune["entries"][report1.to_hex()]["intake_act"]
            .as_str()
            .is_some(),
        "completed entry for report1 must remain intact: {after_prune}"
    );
}

#[test]
fn retry_placement_reports_cap_full_despite_prior_settled_booking() {
    let lab = Lab::new(true, 60);

    // Wait for initial machine offer with execution=on to be published.
    lab.wait_until("machine offer online", || {
        let machines: Vec<MachineSeen> = lab.owner_cli_done(gpu_verbs::MACHINE_LIST.as_str(), &());
        machines
            .iter()
            .any(|m| m.machine == lab.machine_id && m.offer.execution.as_str() == "on")
    });

    // Build a retryable bound order (retry_safe=true, retry_on=[gpu.exited]) with cutoff 8s.
    let label = "retry-cap-shortage";
    let ticket_id = test_id(&format!("ticket-{label}"));
    let mut create = task_forms::CreateArgs::line(&format!("job {label}"));
    create.brief.objective = format!("Run retryable CPU fixture {label}");
    let task_out = Lab::owner_call_on(
        &lab.owner_sock,
        "tasks.create",
        json!(create),
        json!(lab.place),
    )["output"]
        .take();
    let task = decode_hex_id(&task_out["task"]);

    let lead_key = door::OwnKey::open(&lab.lead.folder).unwrap();
    let (disp_reply, _) = door::call_as(
        &lab.seats_sock,
        &lead_key,
        &json!({
            "verb": "tasks.dispatch",
            "place": lab.place,
            "args": {"gives": [{"task": task, "to": lab.carrier.person}]},
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(disp_reply["result"]["answer"], "done", "tasks.dispatch");

    let get_out = lab.lead.cli_call_raw(
        &lab.seats_sock,
        lab.place,
        "tasks.get",
        &postcard::to_allocvec(&DispatchQuery {
            task,
            dispatch_view: true,
        })
        .unwrap(),
        None,
    );
    assert!(get_out.status.success());
    let get_reply: Value = serde_json::from_slice(&get_out.stdout).unwrap();
    let raw = hex::decode_vec(get_reply["output_raw"].as_str().unwrap()).unwrap();
    let (body, len) = raw.split_last_chunk::<4>().unwrap();
    let tail = &body[body.len() - u32::from_le_bytes(*len) as usize..];
    let assignment: DispatchSeen = postcard::from_bytes::<Option<DispatchSeen>>(tail)
        .unwrap()
        .expect("DispatchSeen");

    let model = "local-cpu".to_string();
    let revision = "rev-1".to_string();
    let rule = "retry-rule-v1".to_string();
    let mut pin = lab.fixture.workload_pin("RESULT", 1_000);
    pin.retry_safe = true;
    pin.args.push(model.clone());
    pin.args.push(revision.clone());
    pin.args.push(rule.clone());
    let pinned: WorkloadRef = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::WORKLOAD_PIN.as_str(),
        &pin,
        None,
    );

    let ref_text = format!("ticket:{}", ticket_id.to_hex());
    let note_args = note_forms::CreateArgs {
        kind: "observation".into(),
        title: format!("request job: {ref_text}"),
        text: ref_text,
        tags: vec!["request".into(), "request-job".into()],
        about: vec![],
        overrides: Default::default(),
        source: Source::Generated,
        written_from: vec![],
        origin: None,
    };
    let (note_reply, _) = door::call_as(
        &lab.seats_sock,
        &lead_key,
        &json!({
            "verb": "notes.create",
            "place": lab.place,
            "args": note_args,
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(note_reply["result"]["answer"], "done", "notes.create");
    let request = decode_hex_id(&note_reply["result"]["output"]["note"]);

    let now_ms = lab.clock.now().authority.0;
    let ticket = JobTicket {
        ticket: ticket_id,
        target: ReturnPath {
            place: lab.place,
            room: lab.room,
            request,
            task: assignment.task,
            dispatch: assignment.given,
            lead: lab.lead.person,
            carrier: lab.carrier.person,
            grant: lab.lead_grant,
            attempt: assignment.attempt,
        },
        assignment,
        need: format!("Compute retryable CPU result for {label}"),
        prompt: format!("Run retryable CPU fixture for {label} with retry on exit"),
        difficulty: Difficulty::Hard,
        deliverable: "RESULT".into(),
        budget: 60,
        unit: "second".into(),
        deadline: Moment(now_ms.saturating_add(600_000)),
        entry: lab.fixture.entry_rel.clone(),
        inputs: vec![(lab.fixture.input_rel.clone(), lab.fixture.input_file_hash)],
        model,
        revision,
        rule,
        verdict_file: "VERDICT".into(),
        recipient: lab.lead.person,
        order: PlaceArgs {
            workload: pinned.workload,
            request: None,
            cutoff_ms: Some(8_000),
            limits: Limits {
                machines: vec![lab.machine_id],
                ..Limits::default()
            },
            wishes: Wishes::default(),
            class: OrderClass::Normal,
            wait: Wait::Until(Moment(now_ms.saturating_add(120_000))),
            retry_on: vec![gpu_words::EXITED],
            rent_from: None,
            after: None,
            output_to: Some(request),
        },
    };

    lab.backend.set_hold_exit(true);
    let auth_id: Id = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_AUTHORIZE.as_str(),
        &ticket,
        None,
    );
    assert_eq!(auth_id, ticket.ticket);
    let placed: OrderOutcome = lab.carrier.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_PLACE_BOUND.as_str(),
        &Redemption {
            ticket: ticket.ticket,
            request,
            expected: Some(ticket),
        },
        None,
    );
    let order = placed.order;
    let attempt1_key = Id::of(
        pack_gpu_jobs::purposes::ATTEMPT_KEY,
        &[order.as_bytes(), &1u16.to_be_bytes()],
    );

    // 1. Wait for attempt 1 to obtain a home ComputeSeconds booking and start Running.
    lab.wait_until("attempt 1 running with ComputeSeconds booking", || {
        let st: OrderStatusSeen = lab.lead.cli_done(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::ORDER_STATUS.as_str(),
            &OrderRef { order },
            None,
        );
        st.phase == StatusPhase::Running && st.reservation.is_some()
    });
    let running: OrderStatusSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order },
        None,
    );
    let hold_1 = running.reservation.expect("attempt 1 meter booking hold");
    assert_eq!(running.maximum, Some(8));
    assert_eq!(lab.backend.total_execs(), 1);

    // 2. Fail attempt 1 retryably (non-zero exit) and settle its meter hold (200ms -> 1s).
    lab.backend.finish_exited(attempt1_key, 1, 200);
    lab.clock.add_offset(500);
    lab.wait_until("retry backoff Waiting after attempt 1 exit", || {
        let st: OrderStatusSeen = lab.lead.cli_done(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::ORDER_STATUS.as_str(),
            &OrderRef { order },
            None,
        );
        st.phase == StatusPhase::Waiting && st.reason == Some(gpu_words::RETRY_NOT_BEFORE)
    });

    // 3. Keep offer fresh and pause gpu.loop.serve so retry placement n=2 commits BEFORE serve runs.
    Lab::owner_set_setting(
        &lab.owner_sock,
        &gpu_keys::OFFER_STALE_AFTER_MS,
        SettingValue::Int(600_000),
    );
    let slow_serve = Trigger::Every {
        period_ms: 300_000,
        first: None,
    }
    .to_value();
    Lab::owner_set_setting(&lab.owner_sock, &gpu_keys::LOOP_SERVE_EVERY, slow_serve);
    // Drain any already-due 200ms serve firing while order is still in retry backoff.
    thread::sleep(Duration::from_millis(300));

    // Lower line.cap below the 8s job quote and advance past the 30s retry_not_before backoff.
    lab.set_line_cap(1);
    lab.clock.add_offset(35_000);

    let mut second_placed: Option<OrderStatusSeen> = None;
    lab.wait_until("retry PlacedNoAttempt n=2 before serve", || {
        let st: OrderStatusSeen = lab.lead.cli_done(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::ORDER_STATUS.as_str(),
            &OrderRef { order },
            None,
        );
        if st.phase == StatusPhase::PlacedNoAttempt {
            second_placed = Some(st);
            true
        } else {
            false
        }
    });
    let st_short_line = second_placed.expect("captured retry PlacedNoAttempt status");
    assert_eq!(st_short_line.phase, StatusPhase::PlacedNoAttempt);
    assert_eq!(st_short_line.machine, Some(lab.machine_id));
    assert_eq!(st_short_line.latest, None);
    assert_eq!(
        st_short_line.blocker,
        Some(Blocker {
            word: gpu_words::CAP_FULL,
            machine: Some(lab.machine_id),
            key: None,
            clears_at: None,
        }),
        "unbooked retry placement n=2 must project CAP_FULL despite attempt 1 settled booking"
    );
    assert_eq!(st_short_line.reason, Some(gpu_words::CAP_FULL));
    assert_eq!(
        st_short_line.reservation,
        Some(hold_1),
        "attempt 1 settled reservation must be preserved"
    );
    assert_eq!(
        st_short_line.maximum,
        Some(8),
        "attempt 1 settled maximum must be preserved"
    );
    assert_eq!(lab.backend.total_execs(), 1);

    // 4. Raising line.cap to 9s (1s settled + 8s quote <= 9s; proves attempt 1 hold settled)
    //    clears the projected CAP_FULL blocker while retaining attempt 1's settled booking.
    lab.set_line_cap(9);
    let st_ample: OrderStatusSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order },
        None,
    );
    assert_eq!(st_ample.phase, StatusPhase::PlacedNoAttempt);
    assert_eq!(st_ample.blocker, None);
    assert_eq!(st_ample.reason, None);
    assert_eq!(st_ample.reservation, Some(hold_1));
    assert_eq!(st_ample.maximum, Some(8));
    assert_eq!(lab.backend.total_execs(), 1);

    // 5. Short signed budget.limits person policy cap (3s < 8s) with ample line.cap (60s)
    //    also projects CAP_FULL on retry placement n=2 while retaining attempt 1's settled booking.
    lab.set_line_cap(60);
    let short_person_limit = PolicyLimit {
        scope: PolicyScope {
            line: LineKey {
                provider: "linux-scope".into(),
                payer: lab.owner_person,
                class: PolicyClass::ComputeSeconds,
                unit: Name::new("second"),
            },
            place: lab.place,
            account: None,
            person: Some(lab.lead.person),
            tree: None,
            project: None,
            purpose: None,
        },
        aliases: vec![],
        owner: lab.owner_person,
        kind: PolicyKind::Authority,
        from: Moment(0),
        until: Moment(u64::MAX / 2),
        zone: "UTC".into(),
        windows: vec![],
        cap: 3,
        max_price: None,
        slots: None,
        permission: test_id("retry-limit-perm-short"),
    };
    let _: Value = Lab::owner_call_on(
        &lab.owner_sock,
        pack_budget_presets::verbs::LIMITS_CHANGE.as_str(),
        json!(PolicyChange {
            source: "retry-person-policy".into(),
            place: lab.place,
            revision: 1,
            replaces: None,
            words: "Signed short person policy on retry placement".into(),
            spoken_at: lab.clock.now().authority,
            limits: vec![short_person_limit],
        }),
        json!(lab.place),
    );
    let st_short_policy: OrderStatusSeen = lab.lead.cli_done(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_STATUS.as_str(),
        &OrderRef { order },
        None,
    );
    assert_eq!(st_short_policy.phase, StatusPhase::PlacedNoAttempt);
    assert_eq!(
        st_short_policy.blocker,
        Some(Blocker {
            word: gpu_words::CAP_FULL,
            machine: Some(lab.machine_id),
            key: None,
            clears_at: None,
        }),
        "short signed person cap must project CAP_FULL on retry placement n=2"
    );
    assert_eq!(st_short_policy.reason, Some(gpu_words::CAP_FULL));
    assert_eq!(st_short_policy.reservation, Some(hold_1));
    assert_eq!(st_short_policy.maximum, Some(8));
    assert_eq!(lab.backend.total_execs(), 1);
}
