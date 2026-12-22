//! End-to-end integration tests for `m3-lead-orders-work-inside`:
//! exercises `lead_orders::submit` for both helper reviews (`Product::Review`) and detached
//! builder work (`Product::Result`) over real disposable vaults, seats sockets, `LocalScope`
//! with an inert local payload backend, and `oneiron host clock`.

#[path = "../src/native/lead_orders.rs"]
mod lead_orders;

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
use lead_orders::Status;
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
    End as TalkEnd, PartArgs, PostArgs, ReadRoomArgs, ReadTurnArgs, RoomPage, TurnPlacing, TurnRead,
};
use pack_talk::verbs as talk_verbs;
use pack_tasks::forms as task_forms;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tempfile::TempDir;

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const WORKER_ACCOUNT: &str = "worker-acct";
const WORKSPACE_LABEL: &str = "cedar";
const POLL: Duration = Duration::from_millis(250);
const TIMEOUT: Duration = Duration::from_secs(45);

fn test_id(label: &str) -> Id {
    Id::of(Purpose::new("test.lead_orders"), &[label.as_bytes()])
}

fn chmod(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod");
}

fn make_protected_dir(path: &Path) {
    fs::create_dir_all(path).expect("create dir");
    chmod(path, 0o700);
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_millis() as u64
}

fn decode_hex_id(v: &Value) -> Id {
    let s = v
        .as_str()
        .unwrap_or_else(|| panic!("expected hex id string, got {v}"));
    let bytes = hex::decode_vec(s).expect("valid hex id");
    Id::from_stored(&bytes).expect("valid Id bytes")
}

struct SharedClock;

impl SharedClock {
    fn wall() -> Arc<Self> {
        Arc::new(Self)
    }

    fn now(&self) -> Times {
        let ms = Moment(now_epoch_ms());
        Times {
            recording: ms,
            authority: ms,
        }
    }
}

impl Clock for SharedClock {
    fn now(&self) -> Times {
        SharedClock::now(self)
    }
}

struct QueuedPayload {
    ticket: Id,
    product: Product,
    payload: String,
    verdict: String,
}

struct FixtureBackend {
    plans: Mutex<BTreeMap<Id, Vec<Plan>>>,
    observations: Mutex<BTreeMap<Id, Observation>>,
    queued: Mutex<Vec<QueuedPayload>>,
    clock: Arc<SharedClock>,
}

impl FixtureBackend {
    fn new(clock: Arc<SharedClock>) -> Arc<Self> {
        Arc::new(Self {
            plans: Mutex::new(BTreeMap::new()),
            observations: Mutex::new(BTreeMap::new()),
            queued: Mutex::new(Vec::new()),
            clock,
        })
    }

    fn queue_payload(&self, ticket: Id, product: Product, payload: &str, verdict: &str) {
        self.queued
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(QueuedPayload {
                ticket,
                product,
                payload: payload.to_string(),
                verdict: verdict.to_string(),
            });
    }

    fn total_execs(&self) -> usize {
        self.plans
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .map(Vec::len)
            .sum()
    }
}

fn product_file(product: &Product) -> &'static str {
    match product {
        Product::Result => "RESULT",
        Product::Review => "REVIEW",
        Product::Ideas => "IDEAS",
    }
}

fn write_detached_outputs(
    scratch: &Path,
    ticket: Id,
    product: Product,
    payload: &str,
    verdict: &str,
    reported_model: &str,
) {
    fs::create_dir_all(scratch).expect("scratch dir");
    fs::write(scratch.join(product_file(&product)), payload.as_bytes()).expect("write product");
    fs::write(scratch.join("VERDICT"), format!("{verdict}\n")).expect("write VERDICT");
    let comp = Completion {
        ticket,
        product,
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

        let matched = {
            let mut q = self.queued.lock().unwrap_or_else(PoisonError::into_inner);
            let pos = q.iter().position(|item| {
                let wanted = Path::new(product_file(&item.product));
                plan.request.outputs.iter().any(|out| out == wanted)
            });
            pos.map(|idx| q.remove(idx))
        };

        if let Some(item) = matched {
            let key = plan.request.key;
            let scratch = plan.request.scratch.clone();
            let unit = plan.unit.clone();
            let start = plan.start;
            let measured_ms = 200u64;
            let empty = Moment(start.0.saturating_add(measured_ms));
            write_detached_outputs(
                &scratch,
                item.ticket,
                item.product,
                &item.payload,
                &item.verdict,
                "fam/cedar-1@rev-1",
            );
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
                    Purpose::new("test.lead_orders.unit_release"),
                    &[key.as_bytes(), &empty.0.to_be_bytes()],
                ),
            };
            self.observations
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key, Observation::Empty(end));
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
        let state = root.join("scope-state");
        let scratch = root.join("scratch");
        make_protected_dir(&mirror);
        make_protected_dir(&state);
        make_protected_dir(&scratch);
        fs::create_dir_all(mirror.join("bin")).unwrap();
        fs::create_dir_all(mirror.join("data")).unwrap();
        let entry_bytes = b"#!/bin/sh\necho inert-fixture\n";
        let input_bytes = b"inert local payload input\n";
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
    key: door::OwnKey,
}

impl Seat {
    fn call_raw(&self, seats: &Path, place: Place, verb: &str, raw: &[u8]) -> Value {
        let req = json!({
            "verb": verb,
            "place": place,
            "args_raw": hex::encode(raw),
            "call": door::fresh_name(),
        })
        .to_string();
        let (reply, _) = door::call_as(seats, &self.key, &req).expect("door::call_as");
        reply
    }

    fn done_raw<A: Serialize, O: DeserializeOwned>(
        &self,
        seats: &Path,
        place: Place,
        verb: &str,
        args: &A,
    ) -> O {
        let raw = postcard::to_allocvec(args).expect("encode args");
        let reply = self.call_raw(seats, place, verb, &raw);
        assert_eq!(
            reply["result"]["answer"], "done",
            "expected done for {verb}, got {reply}"
        );
        let out_raw = reply["result"]["output_raw"]
            .as_str()
            .and_then(hex::decode_vec)
            .unwrap_or_else(|| panic!("missing output_raw for {verb}: {reply}"));
        postcard::from_bytes(&out_raw)
            .unwrap_or_else(|e| panic!("decode output_raw for {verb}: {e}"))
    }

    fn done_json<A: Serialize>(&self, seats: &Path, place: Place, verb: &str, args: &A) -> Value {
        let raw = postcard::to_allocvec(args).expect("encode args");
        let reply = self.call_raw(seats, place, verb, &raw);
        assert_eq!(
            reply["result"]["answer"], "done",
            "expected done for {verb}, got {reply}"
        );
        reply["result"]["output"].clone()
    }

    fn done_bytes<A: Serialize>(
        &self,
        seats: &Path,
        place: Place,
        verb: &str,
        args: &A,
    ) -> Vec<u8> {
        let raw = postcard::to_allocvec(args).expect("encode args");
        let reply = self.call_raw(seats, place, verb, &raw);
        assert_eq!(
            reply["result"]["answer"], "done",
            "expected done for {verb}, got {reply}"
        );
        reply["result"]["output_raw"]
            .as_str()
            .and_then(hex::decode_vec)
            .unwrap_or_else(|| panic!("missing output_raw for {verb}: {reply}"))
    }

    fn refusal_word<A: Serialize>(
        &self,
        seats: &Path,
        place: Place,
        verb: &str,
        args: &A,
    ) -> String {
        let raw = postcard::to_allocvec(args).expect("encode args");
        let reply = self.call_raw(seats, place, verb, &raw);
        reply
            .pointer("/error/data/word")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("expected refusal word for {verb}, got {reply}"))
            .to_string()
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
                println!("clock stderr:\n{}", String::from_utf8_lossy(&out.stderr));
            }
        }
    }
}

impl Drop for ClockProc {
    fn drop(&mut self) {
        self.terminate();
    }
}

/// Local AF_UNIX proxy that forwards requests to the real seats door, waits for the vault to
/// commit one named verb, and then drops the reply line to simulate a lost acknowledgement.
struct LossySeatProxy {
    sock: PathBuf,
    stop: Arc<AtomicBool>,
    dropped: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl LossySeatProxy {
    fn start(proxy_sock: PathBuf, target_sock: PathBuf, drop_verb: &str) -> Self {
        let _ = fs::remove_file(&proxy_sock);
        let listener = UnixListener::bind(&proxy_sock).expect("bind lossy proxy");
        listener.set_nonblocking(true).expect("set nonblocking");
        let stop = Arc::new(AtomicBool::new(false));
        let dropped = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        let dropped_bg = dropped.clone();
        let verb = drop_verb.to_string();
        let handle = thread::spawn(move || {
            let mut armed = true;
            while !stop_bg.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut client, _)) => {
                        let _ = client.set_nonblocking(false);
                        let mut reader = BufReader::new(client.try_clone().expect("clone client"));
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            continue;
                        }
                        let mut upstream =
                            UnixStream::connect(&target_sock).expect("connect real seats");
                        upstream.write_all(line.as_bytes()).expect("forward line");
                        upstream.flush().expect("flush upstream");
                        let mut up_reader = BufReader::new(upstream);
                        let mut reply_line = String::new();
                        if up_reader.read_line(&mut reply_line).unwrap_or(0) == 0 {
                            continue;
                        }
                        let req_val: Option<Value> = serde_json::from_str(&line).ok();
                        let rep_val: Option<Value> = serde_json::from_str(&reply_line).ok();
                        let is_target_commit = req_val
                            .as_ref()
                            .is_some_and(|v| v["method"] == "call" && v["params"]["verb"] == verb)
                            && rep_val
                                .as_ref()
                                .is_some_and(|v| v["result"]["answer"] == "done");
                        if armed && is_target_commit {
                            armed = false;
                            dropped_bg.store(true, Ordering::SeqCst);
                            drop(client);
                            continue;
                        }
                        let _ = client.write_all(reply_line.as_bytes());
                        let _ = client.flush();
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            sock: proxy_sock,
            stop,
            dropped,
            handle: Some(handle),
        }
    }

    fn dropped(&self) -> bool {
        self.dropped.load(Ordering::SeqCst)
    }
}

impl Drop for LossySeatProxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        let _ = fs::remove_file(&self.sock);
    }
}

struct Lab {
    door: Option<ServedDoor>,
    root: TempDir,
    data: PathBuf,
    keys: PathBuf,
    owner_sock: PathBuf,
    seats_sock: PathBuf,
    lead_state: PathBuf,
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
    resident: Seat,
    peer: Seat,
    lead_grant: Id,
}

impl Lab {
    fn new(execution_on: bool, cap_seconds: u64) -> Self {
        let root = tempfile::Builder::new()
            .prefix("lead-orders-")
            .tempdir_in("/tmp")
            .expect("tempdir");
        chmod(root.path(), 0o700);
        let data = root.path().join("data");
        let keys = root.path().join("keys");
        let lead_state = root.path().join("lead-orders-state");
        make_protected_dir(&root.path().join("home"));
        make_protected_dir(&root.path().join("new"));
        make_protected_dir(&data);
        make_protected_dir(&keys);
        make_protected_dir(&lead_state);

        let fixture = MirrorFixture::create(root.path());
        let clock = SharedClock::wall();
        let backend = FixtureBackend::new(clock.clone());
        let place = Place::whole_world(test_id("world-cedar"));
        let owner_sock = door::door_in(&keys);
        let seats_sock = root.path().join("seats");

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

        let initial_host = Self::open_host(&data, &keys, &clock, None, &backend);
        let served = ServedDoor::start(initial_host, owner_sock.clone(), seats_sock.clone());
        let status = door::ask(&owner_sock, "status", &json!({})).expect("door status");
        let vault_id = decode_hex_id(&status["result"]["vault"]);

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

        // Distinct proved personas: ordering lead (Nora), carrier (Taro), resident (Mina),
        // and unentitled peer (Bram).
        let lead = Self::make_seat(
            root.path(),
            &owner_sock,
            vault_id,
            machine_id,
            place,
            room,
            &format!("lead-{WORKSPACE_LABEL}"),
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
            &format!("carrier-{WORKSPACE_LABEL}"),
            "Taro",
            true,
        );
        let resident = Self::make_seat(
            root.path(),
            &owner_sock,
            vault_id,
            machine_id,
            place,
            room,
            "seat-resident",
            "Mina",
            false,
        );
        let peer = Self::make_seat(
            root.path(),
            &owner_sock,
            vault_id,
            machine_id,
            place,
            room,
            "seat-peer",
            "Bram",
            false,
        );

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

        let acct = test_id("acct-cedar");
        let _: RowsChanged = Self::owner_call_raw_on(
            &owner_sock,
            model_verbs::PROVIDER_PUT.as_str(),
            &Provider {
                name: "prov-cedar".into(),
                filler: Name::new("wire_chat"),
                locality: Locality::ThirdParty,
                host: Some("cedar.invalid".into()),
                base_path: "/v1".into(),
                login: Some(LoginHandle {
                    login: test_id("login-cedar"),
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
                id: "fam/cedar-1".into(),
                kinds: vec![CallKind::Generate],
                takes_images: false,
                takes_audio: false,
                context_tokens: 32_768,
                max_output_tokens: 4_096,
                prices: Default::default(),
                descriptions: [
                    "fam/cedar-1".into(),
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
                name: "offer-cedar".into(),
                model: "fam/cedar-1".into(),
                provider: "prov-cedar".into(),
                wire_model: "offer-cedar".into(),
                kinds: vec![CallKind::Generate],
                paid: PaidBy::Plan,
                outside_agent: false,
            },
            Some(place),
        );
        Self::owner_set_setting(
            &owner_sock,
            &model_keys::ROLES,
            SettingValue::Map(BTreeMap::from([
                (
                    "build.hard".into(),
                    SettingValue::List(vec![SettingValue::Text("offer-cedar".into())]),
                ),
                (
                    "review.medium".into(),
                    SettingValue::List(vec![SettingValue::Text("offer-cedar".into())]),
                ),
            ])),
        );

        // Lead grant: scoped ordinary grant with ComputeSeconds line maximum.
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

        // Narrow carrier grant: redeems and delivers, never authorizes or pins.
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

        // Distinct resident and unentitled peer: read-only, no authorize/place authority.
        for seat in [&resident, &peer] {
            Self::give_grant(
                &owner_sock,
                seat.holder.clone(),
                place,
                &[
                    powers::READ.as_str(),
                    gpu_verbs::ORDER_READ.as_str(),
                    gpu_verbs::ORDER_BOUND.as_str(),
                    gpu_verbs::ORDER_FOR_TICKET.as_str(),
                    gpu_verbs::RESULT_READ.as_str(),
                ],
                json!({}),
            );
        }

        // Pack grant for gpu pack.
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

        // Home machine narrow grants for result observation, publication, and intake.
        Self::give_grant(
            &owner_sock,
            json!(Holder::machine(machine_id)),
            place,
            &[
                gpu_verbs::RESULT_OBSERVE.as_str(),
                gpu_verbs::RESULT_FINISH.as_str(),
                gpu_verbs::REPORT_INTAKE.as_str(),
            ],
            json!({}),
        );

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

        Self::set_carry_on(&owner_sock, place, room, lead.person);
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

        served.stop();
        let mut lab = Self {
            door: None,
            root,
            data,
            keys,
            owner_sock,
            seats_sock,
            lead_state,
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
            resident,
            peer,
            lead_grant,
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

    fn owner_call_on(owner_sock: &Path, verb: &str, args: Value, place: Value) -> Value {
        let mut params = json!({"verb": verb, "args": args, "call": door::fresh_name()});
        if !place.is_null() {
            params["place"] = place;
        }
        let reply = door::ask(owner_sock, "call", &params).expect("owner call");
        assert!(
            reply.get("error").is_none(),
            "owner call {verb} failed: {reply}"
        );
        if reply["result"]["answer"] == "held" {
            let asks = door::ask(
                owner_sock,
                "call",
                &json!({"verb": "checkin.open_asks", "args": Value::Null, "call": door::fresh_name()}),
            )
            .expect("open asks");
            let ask = asks["result"]["output"]
                .as_array()
                .and_then(|a| a.last())
                .cloned()
                .expect("held ask present");
            let ans = door::ask(
                owner_sock,
                "call",
                &json!({
                    "verb": "checkin.answer",
                    "args": {
                        "ask": ask["ask"],
                        "effect": ask["effect"],
                        "reply": "ApproveOnce",
                        "proof": "ConfirmByHand"
                    },
                    "call": door::fresh_name()
                }),
            )
            .expect("checkin.answer");
            assert_eq!(ans["result"]["answer"], "done", "checkin.answer: {ans}");
            return ans["result"].clone();
        }
        assert_eq!(
            reply["result"]["answer"], "done",
            "owner call {verb} not done: {reply}"
        );
        reply["result"].clone()
    }

    fn owner_call_raw_on<A: Serialize, O: DeserializeOwned>(
        owner_sock: &Path,
        verb: &str,
        args: &A,
        place: Option<Place>,
    ) -> O {
        let raw = hex::encode(&postcard::to_allocvec(args).expect("encode owner args"));
        let mut params = json!({"verb": verb, "args_raw": raw, "call": door::fresh_name()});
        if let Some(p) = place {
            params["place"] = json!(p);
        }
        let reply = door::ask(owner_sock, "call", &params).expect("owner raw call");
        assert_eq!(
            reply["result"]["answer"], "done",
            "owner raw call {verb} failed: {reply}"
        );
        let out_raw = reply["result"]["output_raw"]
            .as_str()
            .and_then(hex::decode_vec)
            .expect("output_raw hex");
        postcard::from_bytes(&out_raw).expect("decode owner output_raw")
    }

    fn owner_set_setting_at(
        owner_sock: &Path,
        key: &Name,
        place: SettingPlace,
        value: SettingValue,
    ) -> Value {
        Self::owner_call_on(
            owner_sock,
            "setting.set",
            json!({"key": key.as_str(), "place": place, "value": value}),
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

    fn set_carry_on(owner_sock: &Path, place: Place, room: Id, lead: Id) {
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
            "company={WORKSPACE_LABEL}\nperson={}\nroom={}\nplace={}\nkey={}\n",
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
            key,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_template(
        &self,
        label: &str,
        role: &str,
        difficulty: Difficulty,
        effort: Option<&str>,
        product: Product,
        cutoff_ms: u64,
    ) -> (Dispatch, Id) {
        let mut create = task_forms::CreateArgs::line(&format!("Task {label}"));
        create.brief.objective = format!("Execute {label} with inert local payload");
        let created: task_forms::Created = Self::owner_call_raw_on(
            &self.owner_sock,
            pack_tasks::verbs::CREATE.as_str(),
            &create,
            Some(self.place),
        );

        let _ = self.lead.done_bytes(
            &self.seats_sock,
            self.place,
            pack_tasks::verbs::DISPATCH.as_str(),
            &task_forms::DispatchArgs {
                gives: vec![task_forms::AssignArgs {
                    task: created.task,
                    to: self.carrier.person,
                }],
            },
        );

        let get_bytes = self.lead.done_bytes(
            &self.seats_sock,
            self.place,
            pack_tasks::verbs::GET.as_str(),
            &task_forms::DispatchQuery {
                task: created.task,
                dispatch_view: true,
            },
        );
        let (body, len_bytes) = get_bytes.split_last_chunk::<4>().unwrap();
        let start = body.len() - u32::from_le_bytes(*len_bytes) as usize;
        let assignment: DispatchSeen = postcard::from_bytes::<Option<DispatchSeen>>(&body[start..])
            .unwrap()
            .expect("dispatch view present");

        let deliverable = product_file(&product);
        let pin = self.fixture.workload_pin(deliverable, 1_000);
        let workload: WorkloadRef = self.lead.done_raw(
            &self.seats_sock,
            self.place,
            gpu_verbs::WORKLOAD_PIN.as_str(),
            &pin,
        );

        let ticket = test_id(&format!("ticket-{label}"));
        let now = now_epoch_ms();
        let dispatch = Dispatch {
            ticket,
            target: ReturnPath {
                place: self.place,
                lead: self.lead.person,
                carrier: self.carrier.person,
                room: self.room,
                request: ticket,
                task: assignment.task,
                dispatch: assignment.given,
                attempt: assignment.attempt,
                grant: self.lead_grant,
            },
            assignment,
            role: role.to_string(),
            need: "source".to_string(),
            prompt: format!("produce verified {label}"),
            difficulty,
            effort: effort.map(str::to_string),
            offer: None,
            product,
            entry: self.fixture.entry_rel.clone(),
            inputs: vec![(self.fixture.input_rel.clone(), self.fixture.input_file_hash)],
            order: PlaceArgs {
                workload: workload.workload,
                request: None,
                cutoff_ms: Some(cutoff_ms),
                limits: Limits {
                    machines: vec![self.machine_id],
                    ..Limits::default()
                },
                wishes: Wishes::default(),
                class: OrderClass::Normal,
                wait: Wait::Until(Moment(now.saturating_add(cutoff_ms).saturating_add(60_000))),
                retry_on: vec![],
                rent_from: None,
                after: None,
                output_to: None,
            },
            deadline: Moment(now.saturating_add(cutoff_ms).saturating_add(120_000)),
            unit: "second".to_string(),
        };
        (dispatch, created.task)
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
        host_node::clock::read_profile(&file).expect("valid clock profile");
        file
    }

    fn owner_orders(&self) -> Vec<OrderListed> {
        Self::owner_call_raw_on(
            &self.owner_sock,
            gpu_verbs::ORDER_LIST.as_str(),
            &(),
            Some(self.place),
        )
    }

    fn room_page(&self) -> RoomPage {
        self.lead.done_raw(
            &self.seats_sock,
            self.place,
            talk_verbs::READ_ROOM.as_str(),
            &ReadRoomArgs {
                room: self.room,
                after: None,
                rows: Some(64),
                order: None,
                limit: None,
            },
        )
    }

    fn turn_text(&self, turn: Id) -> String {
        let read: TurnRead = self.lead.done_raw(
            &self.seats_sock,
            self.place,
            talk_verbs::READ_TURN.as_str(),
            &ReadTurnArgs {
                room: self.room,
                turn,
            },
        );
        read.turn
            .expect("turn present")
            .messages
            .into_iter()
            .filter_map(|m| m.text)
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn answer_turns_for(&self, request_note: Id) -> Vec<(Id, String)> {
        let prefix = format!("answer to request {} (job):", request_note.to_hex());
        let page = self.room_page();
        let mut out = Vec::new();
        for summary in page.turns {
            let text = self.turn_text(summary.turn);
            if text.starts_with(&prefix) {
                assert_eq!(summary.row.author, self.carrier.person);
                out.push((summary.turn, text));
            }
        }
        out
    }

    fn post_lead_exit_turn(&self, text: &str) {
        let head = self.room_page().head;
        let args = PostArgs {
            placing: TurnPlacing {
                room: self.room,
                thread: None,
                head,
                answers: None,
                addressed: vec![],
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            parts: vec![PartArgs {
                text: text.to_string(),
                quote: None,
            }],
            end: TalkEnd::Complete,
            level: None,
        };
        let _: pack_talk::forms::Posted = self.lead.done_raw(
            &self.seats_sock,
            self.place,
            talk_verbs::TURN_POST.as_str(),
            &args,
        );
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

    fn open_asks(&self) -> Vec<Value> {
        let res = Self::owner_call_on(
            &self.owner_sock,
            "checkin.open_asks",
            Value::Null,
            Value::Null,
        );
        res["output"].as_array().cloned().unwrap_or_default()
    }

    fn wait_until<F: FnMut() -> bool>(&self, what: &str, mut cond: F) {
        let start = Instant::now();
        while !cond() {
            assert!(start.elapsed() < TIMEOUT, "timed out waiting for: {what}");
            thread::sleep(POLL);
        }
    }
}

/// Proof 1: Both a helper review (`Product::Review`) and a detached builder result
/// (`Product::Result`) survive parent lead turn exit; duplicate wakes yield one placement and
/// one addressed return in the lead room with zero child processes spawned from the lead seat.
fn prove_deferred_review_and_builder_survive_turn_exit() {
    let lab = Lab::new(true, 60);
    let (review_work, _) = lab.build_template(
        "helper-review",
        "review",
        Difficulty::Medium,
        Some("medium"),
        Product::Review,
        8_000,
    );
    let (builder_work, _) = lab.build_template(
        "detached-builder",
        "build",
        Difficulty::Hard,
        Some("xhigh"),
        Product::Result,
        8_000,
    );

    // Distinct non-lead seats cannot submit the lead's orders.
    assert_eq!(
        lead_orders::submit(
            &lab.seats_sock,
            &lab.peer.key,
            &lab.lead_state,
            &review_work
        ),
        Status::Rejected
    );
    assert_eq!(
        lead_orders::submit(
            &lab.seats_sock,
            &lab.resident.key,
            &lab.lead_state,
            &builder_work
        ),
        Status::Rejected
    );

    // Lead submits both directly in-process over `seats` (zero child processes from lead seat).
    let Status::Accepted(review_req) = lead_orders::submit(
        &lab.seats_sock,
        &lab.lead.key,
        &lab.lead_state,
        &review_work,
    ) else {
        panic!("expected helper review Accepted");
    };
    let Status::Accepted(builder_req) = lead_orders::submit(
        &lab.seats_sock,
        &lab.lead.key,
        &lab.lead_state,
        &builder_work,
    ) else {
        panic!("expected detached builder Accepted");
    };
    assert_ne!(review_req, builder_req);

    // Resubmitting before carrier redemption reconciles cleanly without placing or duplicating.
    assert_eq!(
        lead_orders::submit(
            &lab.seats_sock,
            &lab.lead.key,
            &lab.lead_state,
            &review_work
        ),
        Status::Accepted(review_req)
    );
    assert_eq!(lab.owner_orders().len(), 0);
    assert_eq!(lab.backend.total_execs(), 0);

    // End the parent lead turn BEFORE carrier sweep or execution.
    lab.post_lead_exit_turn("Ordered helper review and detached builder; ending lead turn.");

    let review_verdict = "must-fix: validate empty slice";
    let builder_verdict = "built cleanly with inert payload";
    lab.backend.queue_payload(
        review_work.ticket,
        Product::Review,
        "Must-fix: validate empty slice.\nNit: shorten comment.\n",
        review_verdict,
    );
    lab.backend.queue_payload(
        builder_work.ticket,
        Product::Result,
        "detached builder verified output\n",
        builder_verdict,
    );

    let intake_log = lab.root.path().join("intake-prompts.log");
    let harness_script = format!(
        "#!/bin/sh\nset -eu\ncat >> \"{}\"\nprintf '\\n---TURN---\\n' >> \"{}\"\necho 'Reviewed returned work.'\n",
        intake_log.display(),
        intake_log.display(),
    );
    let profile = lab.write_profile(&harness_script);
    let clock1 = ClockProc::start(lab.root.path(), &profile);

    let mut review_order = None;
    let mut builder_order = None;
    let mut answers_delivered = false;
    lab.wait_until("both review and builder orders Done and delivered", || {
        if review_order.is_none()
            && let Status::Order(id, OrderState::Done) = lead_orders::submit(
                &lab.seats_sock,
                &lab.lead.key,
                &lab.lead_state,
                &review_work,
            )
        {
            review_order = Some(id);
        }
        if builder_order.is_none()
            && let Status::Order(id, OrderState::Done) = lead_orders::submit(
                &lab.seats_sock,
                &lab.lead.key,
                &lab.lead_state,
                &builder_work,
            )
        {
            builder_order = Some(id);
        }
        if !answers_delivered
            && review_order.is_some()
            && builder_order.is_some()
            && !lab.answer_turns_for(review_req).is_empty()
            && !lab.answer_turns_for(builder_req).is_empty()
        {
            answers_delivered = true;
        }
        answers_delivered && intake_log.exists()
    });
    let review_order = review_order.expect("review order id");
    let builder_order = builder_order.expect("builder order id");
    assert_ne!(review_order, builder_order);

    // Duplicate wake + clock restart + lead resubmit must not create a second placement or return.
    let _: note_forms::Created = lab.lead.done_raw(
        &lab.seats_sock,
        lab.place,
        pack_notes::verbs::CREATE.as_str(),
        &note_forms::CreateArgs {
            kind: "observation".into(),
            title: "duplicate wake".into(),
            text: "duplicate wake check after delivery".into(),
            tags: vec!["wake".into()],
            about: vec![],
            overrides: Default::default(),
            source: Source::Generated,
            written_from: vec![],
            origin: None,
        },
    );
    clock1.stop();
    let clock2 = ClockProc::start(lab.root.path(), &profile);
    thread::sleep(Duration::from_millis(600));
    clock2.stop();

    assert_eq!(
        lead_orders::submit(
            &lab.seats_sock,
            &lab.lead.key,
            &lab.lead_state,
            &review_work
        ),
        Status::Order(review_order, OrderState::Done)
    );
    assert_eq!(
        lead_orders::submit(
            &lab.seats_sock,
            &lab.lead.key,
            &lab.lead_state,
            &builder_work
        ),
        Status::Order(builder_order, OrderState::Done)
    );

    assert_eq!(lab.owner_orders().len(), 2);
    assert_eq!(lab.backend.total_execs(), 2);

    let review_answers = lab.answer_turns_for(review_req);
    let builder_answers = lab.answer_turns_for(builder_req);
    assert_eq!(review_answers.len(), 1);
    assert_eq!(builder_answers.len(), 1);
    assert!(review_answers[0].1.ends_with(review_verdict));
    assert!(builder_answers[0].1.ends_with(builder_verdict));

    let review_bound: BoundOrder = lab.lead.done_raw(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_BOUND.as_str(),
        &OrderRef {
            order: review_order,
        },
    );
    assert_eq!(review_bound.ticket.deliverable, "REVIEW");
    assert_eq!(review_bound.ticket.target.lead, lab.lead.person);
    assert_eq!(review_bound.ticket.target.carrier, lab.carrier.person);
    assert_eq!(review_bound.ticket.target.room, lab.room);

    let builder_bound: BoundOrder = lab.lead.done_raw(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_BOUND.as_str(),
        &OrderRef {
            order: builder_order,
        },
    );
    assert_eq!(builder_bound.ticket.deliverable, "RESULT");
    assert_eq!(builder_bound.ticket.target.lead, lab.lead.person);
    assert_eq!(builder_bound.ticket.target.carrier, lab.carrier.person);
    assert_eq!(builder_bound.ticket.target.room, lab.room);

    let review_result: ResultSeen = lab.lead.done_raw(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::RESULT_READ.as_str(),
        &OrderRef {
            order: review_order,
        },
    );
    assert_eq!(
        review_result.result.expect("review result").verdict,
        review_verdict
    );

    let builder_result: ResultSeen = lab.lead.done_raw(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::RESULT_READ.as_str(),
        &OrderRef {
            order: builder_order,
        },
    );
    assert_eq!(
        builder_result.result.expect("builder result").verdict,
        builder_verdict
    );

    // Unentitled peer cannot read the lead's bound orders or results.
    assert_eq!(
        lab.peer.refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::ORDER_BOUND.as_str(),
            &OrderRef {
                order: builder_order,
            },
        ),
        gpu_words::INVALID_BINDING.as_str()
    );
}

/// Proof 2: Changed brief after authorization, exchanged return room, un-authorized note, and
/// missing/revoked Grant produce zero placement and no forged answer.
fn prove_changed_brief_exchanged_room_and_missing_grant() {
    let lab = Lab::new(true, 60);

    // 2A: Authorize work, then change the task brief before carrier redemption.
    let (work_brief, task_brief) = lab.build_template(
        "brief-change",
        "build",
        Difficulty::Hard,
        Some("high"),
        Product::Result,
        8_000,
    );
    let Status::Accepted(req_brief) =
        lead_orders::submit(&lab.seats_sock, &lab.lead.key, &lab.lead_state, &work_brief)
    else {
        panic!("expected brief-change Accepted");
    };

    // Owner revises the task brief AFTER authorization -> brief digest & version advance.
    let _ = Lab::owner_call_on(
        &lab.owner_sock,
        "tasks.revise",
        json!({
            "task": task_brief,
            "line": null,
            "objective": "Revised objective after authorization",
            "intent": null,
            "limits": null,
            "read_first": null,
            "done_means": null,
            "ask_when": null,
            "priority": null
        }),
        json!(lab.place),
    );

    // Tampering prompt on resubmission (both same state and fresh state) is rejected.
    let mut altered_prompt = work_brief.clone();
    altered_prompt.prompt = "altered prompt after authorization".into();
    assert_eq!(
        lead_orders::submit(
            &lab.seats_sock,
            &lab.lead.key,
            &lab.lead_state,
            &altered_prompt
        ),
        Status::Rejected
    );
    let fresh_state = lab.root.path().join("fresh-state-2");
    make_protected_dir(&fresh_state);
    assert_eq!(
        lead_orders::submit(
            &lab.seats_sock,
            &lab.lead.key,
            &fresh_state,
            &altered_prompt
        ),
        Status::Rejected
    );

    // Carrier attempting to redeem after brief change is refused with gpu.invalid_binding.
    assert_eq!(
        lab.carrier.refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::ORDER_PLACE_BOUND.as_str(),
            &Redemption {
                ticket: work_brief.ticket,
                request: req_brief,
                expected: None,
            },
        ),
        gpu_words::INVALID_BINDING.as_str()
    );

    // 2B: Exchanged return room (a real room at another place, even with the lead in it,
    // must be rejected both on initial submission and on tampered replay).
    let other_place = Place::whole_world(test_id("world-other-room"));
    let other_room = decode_hex_id(
        &Lab::owner_call_on(
            &lab.owner_sock,
            "scope.make_room",
            Value::Null,
            json!(other_place),
        )["output"],
    );
    let _ = Lab::owner_call_on(
        &lab.owner_sock,
        "scope.add_to_room",
        json!({"room": other_room.to_hex(), "who": lab.lead.person.to_hex(), "history": "Full", "role": null}),
        json!(other_place),
    );
    let (mut work_bad_room, _) = lab.build_template(
        "exchanged-room",
        "review",
        Difficulty::Medium,
        Some("light"),
        Product::Review,
        8_000,
    );
    work_bad_room.target.room = other_room;
    assert_eq!(
        lead_orders::submit(
            &lab.seats_sock,
            &lab.lead.key,
            &lab.lead_state,
            &work_bad_room
        ),
        Status::Rejected
    );

    let mut swapped_room = work_brief.clone();
    swapped_room.target.room = other_room;
    assert_eq!(
        lead_orders::submit(&lab.seats_sock, &lab.lead.key, &fresh_state, &swapped_room),
        Status::Rejected
    );

    // 2C: Un-authorized request note (raw ticket:<hex> note without gpu.order.authorize).
    let forged_ticket = test_id("forged-unauth-ticket");
    let forged_ref = format!("ticket:{}", forged_ticket.to_hex());
    let forged_note: note_forms::Created = lab.lead.done_raw(
        &lab.seats_sock,
        lab.place,
        pack_notes::verbs::CREATE.as_str(),
        &note_forms::CreateArgs {
            kind: "observation".into(),
            title: format!("request job: {forged_ref}"),
            text: forged_ref,
            tags: vec!["request".into(), "request-job".into()],
            about: vec![],
            overrides: Default::default(),
            source: Source::Generated,
            written_from: vec![],
            origin: None,
        },
    );
    assert_eq!(
        lab.carrier.refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::ORDER_PLACE_BOUND.as_str(),
            &Redemption {
                ticket: forged_ticket,
                request: forged_note.note,
                expected: None,
            },
        ),
        gpu_words::INVALID_BINDING.as_str()
    );

    // 2D: Missing / revoked Grant (prepare template before revoking lead_grant).
    let (work_revoked, _) = lab.build_template(
        "revoked-grant",
        "build",
        Difficulty::Hard,
        Some("medium"),
        Product::Result,
        8_000,
    );
    let _ = Lab::owner_call_on(
        &lab.owner_sock,
        "grant.take_back",
        json!({"grant": lab.lead_grant}),
        json!(lab.place),
    );
    assert_eq!(
        lead_orders::submit(
            &lab.seats_sock,
            &lab.lead.key,
            &lab.lead_state,
            &work_revoked
        ),
        Status::Rejected
    );
    assert_eq!(
        lead_orders::submit(&lab.seats_sock, &lab.lead.key, &lab.lead_state, &work_brief),
        Status::Rejected
    );

    // Run clock sweep: none of the invalid/changed/un-authorized/revoked requests place or answer.
    let profile = lab.write_profile("#!/bin/sh\ncat >/dev/null\necho ok\n");
    let clock = ClockProc::start(lab.root.path(), &profile);
    thread::sleep(Duration::from_millis(800));
    clock.stop();

    assert_eq!(lab.owner_orders().len(), 0);
    assert_eq!(lab.backend.total_execs(), 0);
    assert!(lab.answer_turns_for(req_brief).is_empty());
    assert!(lab.answer_turns_for(forged_note.note).is_empty());
}

/// Proof 3: Full/ineligible machine causes order to wait without launch; once eligible, only
/// one unit launches; replay after lost acknowledgement reconciles by key without double-issuing.
fn prove_full_machine_waits_launches_once_and_reconciles_lost_ack() {
    // Boot with execution OFF and budget policy cap=60, then tighten line.cap=1 after placement.
    let lab = Lab::new(false, 60);
    let (work, _) = lab.build_template(
        "wait-and-lost-ack",
        "build",
        Difficulty::Hard,
        Some("xhigh"),
        Product::Result,
        8_000,
    );

    // Simulate a lost acknowledgement on `gpu.order.authorize`: vault commits, reply drops.
    let proxy_sock = lab.root.path().join("lossy-seats");
    let proxy = LossySeatProxy::start(
        proxy_sock.clone(),
        lab.seats_sock.clone(),
        gpu_verbs::ORDER_AUTHORIZE.as_str(),
    );
    assert_eq!(
        lead_orders::submit(&proxy.sock, &lab.lead.key, &lab.lead_state, &work),
        Status::Unknown
    );
    assert!(proxy.dropped(), "proxy must have dropped committed ack");
    drop(proxy);

    // Replay on real seats reconciles by original key without double-issuing.
    let Status::Accepted(req_id) =
        lead_orders::submit(&lab.seats_sock, &lab.lead.key, &lab.lead_state, &work)
    else {
        panic!("expected replay after lost ack to reconcile to Accepted");
    };
    let fresh_state = lab.root.path().join("fresh-state-3");
    make_protected_dir(&fresh_state);
    assert_eq!(
        lead_orders::submit(&lab.seats_sock, &lab.lead.key, &fresh_state, &work),
        Status::Accepted(req_id)
    );

    let verdict = "launched once after eligible";
    lab.backend.queue_payload(
        work.ticket,
        Product::Result,
        "single unit output\n",
        verdict,
    );

    let profile = lab.write_profile("#!/bin/sh\ncat >/dev/null\necho ok\n");
    let clock = ClockProc::start(lab.root.path(), &profile);

    // 1. Ineligible machine (`execution=off`): carrier redeems, order waits without launch.
    let mut order_id = None;
    lab.wait_until(
        "order waiting with gpu.execution_off",
        || match lead_orders::submit(&lab.seats_sock, &lab.lead.key, &lab.lead_state, &work) {
            Status::Order(id, OrderState::Open { blocked, .. })
                if blocked.iter().any(|b| b.word == gpu_words::EXECUTION_OFF) =>
            {
                order_id = Some(id);
                true
            }
            _ => false,
        },
    );
    let order_id = order_id.expect("order id");
    assert_eq!(lab.backend.total_execs(), 0);

    // 2. Full machine (`line.cap=1` < 8s needed, `execution=on`): still waits without launch.
    lab.set_line_cap(1);
    lab.set_execution(true);
    lab.wait_until("order waiting with gpu.cap_full", || {
        matches!(
            lead_orders::submit(&lab.seats_sock, &lab.lead.key, &lab.lead_state, &work),
            Status::Order(id, OrderState::Open { blocked, .. })
                if id == order_id && blocked.iter().any(|b| b.word == gpu_words::CAP_FULL)
        )
    });
    assert_eq!(lab.backend.total_execs(), 0);

    // 3. Make machine eligible (`line.cap=60`): exactly one unit launches and completes.
    lab.set_line_cap(60);
    lab.wait_until("order Done and delivered once", || {
        lead_orders::submit(&lab.seats_sock, &lab.lead.key, &lab.lead_state, &work)
            == Status::Order(order_id, OrderState::Done)
            && !lab.answer_turns_for(req_id).is_empty()
    });
    clock.stop();

    assert_eq!(lab.owner_orders().len(), 1);
    assert_eq!(lab.backend.total_execs(), 1);
    assert_eq!(
        lead_orders::submit(&lab.seats_sock, &lab.lead.key, &fresh_state, &work),
        Status::Order(order_id, OrderState::Done)
    );
    let answers = lab.answer_turns_for(req_id);
    assert_eq!(answers.len(), 1);
    assert!(answers[0].1.ends_with(verdict));
}

/// Proof 4: Held authorization before release produces no second key and no redeemable request
/// until released, with original ordering person distinct from redeemer.
fn prove_held_authorization_no_second_key_and_distinct_parties() {
    let lab = Lab::new(true, 60);

    let (work, _) = lab.build_template(
        "held-review",
        "review",
        Difficulty::Medium,
        Some("light"),
        Product::Review,
        8_000,
    );

    // Ordering person and redeemer must remain distinct.
    let mut self_redeem = work.clone();
    self_redeem.target.carrier = self_redeem.target.lead;
    assert_eq!(
        lead_orders::submit(
            &lab.seats_sock,
            &lab.lead.key,
            &lab.lead_state,
            &self_redeem
        ),
        Status::Rejected
    );

    // Install check-in AlwaysAsk specifically on `gpu.rows` for the lead so `gpu.order.authorize`
    // is held before release.
    let _ = Lab::owner_call_on(
        &lab.owner_sock,
        "checkin.write_mode_row",
        json!({
            "Put": {
                "id": test_id("hold-gpu-rows-for-lead"),
                "about": {"Effect": "gpu.rows"},
                "at": "Vault",
                "whom": {"Person": lab.lead.person},
                "mode": "AlwaysAsk",
                "author": {"PolicyHolder": lab.owner_person}
            }
        }),
        Value::Null,
    );

    // First submit is held; second submit returns Held with NO second open ask / second key.
    assert_eq!(
        lead_orders::submit(&lab.seats_sock, &lab.lead.key, &lab.lead_state, &work),
        Status::Held
    );
    let asks1 = lab.open_asks();
    assert_eq!(asks1.len(), 1, "expected exactly 1 open ask: {asks1:?}");
    let ask_id = asks1[0]["ask"].clone();
    let effect_id = asks1[0]["effect"].clone();

    assert_eq!(
        lead_orders::submit(&lab.seats_sock, &lab.lead.key, &lab.lead_state, &work),
        Status::Held
    );
    let asks2 = lab.open_asks();
    assert_eq!(asks2.len(), 1, "resubmit must not create a second ask");
    assert_eq!(asks2[0]["ask"], ask_id);

    // Tampering while held is rejected and creates no second ask.
    let mut tampered = work.clone();
    tampered.prompt = "tampered while held".into();
    assert_eq!(
        lead_orders::submit(&lab.seats_sock, &lab.lead.key, &lab.lead_state, &tampered),
        Status::Rejected
    );
    assert_eq!(lab.open_asks().len(), 1);

    // Before release, no authorization exists in the vault and carrier cannot redeem the request.
    assert_eq!(
        lab.lead.refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::ORDER_FOR_TICKET.as_str(),
            &work.ticket,
        ),
        gpu_words::INVALID_BINDING.as_str()
    );
    let asks_read: Value = lab.carrier.done_json(
        &lab.seats_sock,
        lab.place,
        talk_verbs::READ_PLACE_ASKS.as_str(),
        &pack_talk::forms::PlaceAsksArgs {
            room: Some(lab.room),
        },
    );
    let req_note_before_release = asks_read["items"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|it| it["text"].as_str() == Some(&format!("ticket:{}", work.ticket.to_hex())))
        })
        .map(|it| decode_hex_id(&it["id"]))
        .expect("request note present while authorize is held");
    assert_eq!(
        lab.carrier.refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::ORDER_PLACE_BOUND.as_str(),
            &Redemption {
                ticket: work.ticket,
                request: req_note_before_release,
                expected: None,
            },
        ),
        gpu_words::INVALID_BINDING.as_str()
    );
    assert_eq!(lab.owner_orders().len(), 0);
    assert_eq!(lab.backend.total_execs(), 0);

    // Lead cannot redeem directly either (ordering person distinct from redeemer).
    assert_eq!(
        lab.lead.refusal_word(
            &lab.seats_sock,
            lab.place,
            gpu_verbs::ORDER_PLACE_BOUND.as_str(),
            &Redemption {
                ticket: work.ticket,
                request: req_note_before_release,
                expected: None,
            },
        ),
        "grant.missing_power"
    );

    // Owner releases the held authorization.
    let _ = Lab::owner_call_on(
        &lab.owner_sock,
        "checkin.answer",
        json!({
            "ask": ask_id,
            "effect": effect_id,
            "reply": "ApproveOnce",
            "proof": "ConfirmByHand"
        }),
        Value::Null,
    );

    // After release, submit reconciles to Accepted with the exact same request note ID.
    let mut accepted_req = None;
    lab.wait_until("held authorization applied", || {
        match lead_orders::submit(&lab.seats_sock, &lab.lead.key, &lab.lead_state, &work) {
            Status::Accepted(id) => {
                accepted_req = Some(id);
                true
            }
            _ => false,
        }
    });
    assert_eq!(accepted_req, Some(req_note_before_release));

    // Carrier redeems via clock sweep and executes once; ordering person != redeemer.
    let verdict = "no must-fix";
    lab.backend.queue_payload(
        work.ticket,
        Product::Review,
        "All invariants verified.\n",
        verdict,
    );
    let profile = lab.write_profile("#!/bin/sh\ncat >/dev/null\necho ok\n");
    let clock = ClockProc::start(lab.root.path(), &profile);

    let mut order_id = None;
    lab.wait_until("released order Done and delivered", || {
        if let Status::Order(id, OrderState::Done) =
            lead_orders::submit(&lab.seats_sock, &lab.lead.key, &lab.lead_state, &work)
        {
            order_id = Some(id);
        }
        order_id.is_some() && !lab.answer_turns_for(req_note_before_release).is_empty()
    });
    clock.stop();

    let order_id = order_id.expect("order id");
    assert_eq!(lab.owner_orders().len(), 1);
    assert_eq!(lab.backend.total_execs(), 1);

    let bound: BoundOrder = lab.lead.done_raw(
        &lab.seats_sock,
        lab.place,
        gpu_verbs::ORDER_BOUND.as_str(),
        &OrderRef { order: order_id },
    );
    assert_eq!(bound.ticket.target.lead, lab.lead.person);
    assert_eq!(bound.ticket.target.carrier, lab.carrier.person);
    assert_ne!(bound.ticket.target.lead, bound.ticket.target.carrier);
    assert_eq!(bound.ticket.recipient, lab.lead.person);
    assert_eq!(bound.ticket.target.request, req_note_before_release);
    assert_eq!(bound.ticket.deliverable, "REVIEW");

    let answers = lab.answer_turns_for(req_note_before_release);
    assert_eq!(answers.len(), 1);
    assert!(answers[0].1.ends_with(verdict));
}

/// Verifies static template guards, unreachable door / corrupted durable intent -> Unknown,
/// and lost acknowledgement on `notes.create` reconciling cleanly without a duplicate note.
fn prove_template_guards_and_note_lost_ack() {
    let lab = Lab::new(false, 60);
    let (work, _) = lab.build_template(
        "note-lost-ack",
        "review",
        Difficulty::Medium,
        Some("medium"),
        Product::Review,
        8_000,
    );

    // Non-canonical entry, pre-filled output_to, and mismatched request placeholder are rejected.
    let mut bad_entry = work.clone();
    bad_entry.entry = "../bin/worker".into();
    assert_eq!(
        lead_orders::submit(&lab.seats_sock, &lab.lead.key, &lab.lead_state, &bad_entry),
        Status::Rejected
    );
    let mut bad_output_to = work.clone();
    bad_output_to.order.output_to = Some(work.ticket);
    assert_eq!(
        lead_orders::submit(
            &lab.seats_sock,
            &lab.lead.key,
            &lab.lead_state,
            &bad_output_to
        ),
        Status::Rejected
    );
    let mut bad_req = work.clone();
    bad_req.target.request = test_id("wrong-placeholder");
    assert_eq!(
        lead_orders::submit(&lab.seats_sock, &lab.lead.key, &lab.lead_state, &bad_req),
        Status::Rejected
    );

    // Unreachable seats socket -> Unknown.
    let missing_sock = lab.root.path().join("no-such-seats");
    assert_eq!(
        lead_orders::submit(&missing_sock, &lab.lead.key, &lab.lead_state, &work),
        Status::Unknown
    );

    // Corrupted / unmatched durable intent file -> Unknown.
    let corrupt_state = lab.root.path().join("corrupt-state");
    make_protected_dir(&corrupt_state);
    fs::write(
        corrupt_state.join(format!("{}.json", work.ticket.to_hex())),
        b"{not valid json",
    )
    .unwrap();
    assert_eq!(
        lead_orders::submit(&lab.seats_sock, &lab.lead.key, &corrupt_state, &work),
        Status::Unknown
    );

    // Lost acknowledgement on `notes.create`: commits once, returns Unknown, replay reconciles
    // without creating a duplicate request note.
    let proxy_sock = lab.root.path().join("lossy-note-seats");
    let proxy = LossySeatProxy::start(
        proxy_sock,
        lab.seats_sock.clone(),
        pack_notes::verbs::CREATE.as_str(),
    );
    assert_eq!(
        lead_orders::submit(&proxy.sock, &lab.lead.key, &lab.lead_state, &work),
        Status::Unknown
    );
    assert!(proxy.dropped(), "proxy must have dropped notes.create ack");
    drop(proxy);

    let Status::Accepted(req_id) =
        lead_orders::submit(&lab.seats_sock, &lab.lead.key, &lab.lead_state, &work)
    else {
        panic!("expected replay after notes.create lost ack to accept");
    };
    let asks_read: Value = lab.carrier.done_json(
        &lab.seats_sock,
        lab.place,
        talk_verbs::READ_PLACE_ASKS.as_str(),
        &pack_talk::forms::PlaceAsksArgs {
            room: Some(lab.room),
        },
    );
    let matching_notes: Vec<&Value> = asks_read["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|it| it["text"].as_str() == Some(&format!("ticket:{}", work.ticket.to_hex())))
        .collect();
    assert_eq!(matching_notes.len(), 1, "must not duplicate request note");
    assert_eq!(decode_hex_id(&matching_notes[0]["id"]), req_id);
}

struct StderrGuard {
    saved_fd: i32,
    log_path: PathBuf,
    _dir: TempDir,
}

impl StderrGuard {
    fn capture() -> Self {
        unsafe extern "C" {
            fn dup(oldfd: i32) -> i32;
            fn dup2(oldfd: i32, newfd: i32) -> i32;
        }
        let dir = tempfile::Builder::new()
            .prefix("lead-orders-stderr-")
            .tempdir_in("/tmp")
            .expect("stderr tempdir");
        let log_path = dir.path().join("door.stderr");
        let file = fs::File::create(&log_path).expect("create stderr log");
        let saved_fd = unsafe { dup(2) };
        assert!(saved_fd >= 0, "dup(2) failed");
        let rc = unsafe { dup2(file.as_raw_fd(), 2) };
        assert!(rc >= 0, "dup2(log, 2) failed");
        Self {
            saved_fd,
            log_path,
            _dir: dir,
        }
    }
}

impl Drop for StderrGuard {
    fn drop(&mut self) {
        unsafe extern "C" {
            fn dup2(oldfd: i32, newfd: i32) -> i32;
            fn close(fd: i32) -> i32;
        }
        thread::sleep(Duration::from_millis(50));
        let _ = std::io::stderr().flush();
        unsafe {
            dup2(self.saved_fd, 2);
            close(self.saved_fd);
        }
        if std::thread::panicking()
            && let Ok(text) = fs::read_to_string(&self.log_path)
            && !text.is_empty()
        {
            let tail: String = text
                .lines()
                .rev()
                .take(80)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join("\n");
            eprintln!("captured door stderr (tail):\n{tail}");
        }
    }
}

#[test]
fn lead_orders() {
    let _stderr = StderrGuard::capture();
    prove_deferred_review_and_builder_survive_turn_exit();
    prove_changed_brief_exchanged_room_and_missing_grant();
    prove_full_machine_waits_launches_once_and_reconciles_lost_ack();
    prove_held_authorization_no_second_key_and_distinct_parties();
    prove_template_guards_and_note_lost_ack();
}
