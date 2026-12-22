//! End-to-end proof of `tools/house/kit/bundles.py`: a lead stages a helper's bundle for an
//! authorised job, the home runs the job, and the lead's own kit brings its return home once. The
//! linked `oneiron` program serves a real vault over a real door; J4 authorises, places and
//! finishes every job, and J5 publishes every report the kit collects. Only the worker's unit is a
//! fixture. The kit reaches the program through a script that writes each call down and can stop
//! the kit, or lose an answer, right after an upload has landed.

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
use pack_artifacts::forms::{
    ArtifactAsked, BytesRead, FileSeen, ListAsked, ReadAsked, Upload, Uploaded, VersionSeen,
};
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
use pack_talk::forms::{End as TalkEnd, PartArgs, PostArgs, ReadRoomArgs, RoomPage, TurnPlacing};
use pack_talk::verbs as talk_verbs;
use pack_tasks::forms as task_forms;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tempfile::TempDir;

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const POLL: Duration = Duration::from_millis(50);
const TIMEOUT: Duration = Duration::from_secs(45);
const MODEL: &str = "fam/alpha-1";
/// How many of its reports a lead sees on one page of the kit's own look-up.
const KIT_PAGE: usize = 16;

fn test_id(label: &str) -> Id {
    Id::of(Purpose::new("test.kit_bundles"), &[label.as_bytes()])
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The linked program: the one the done command names, or this package's own.
fn program() -> PathBuf {
    std::env::var_os("M1_PROGRAM").map_or_else(|| PathBuf::from(PROGRAM), PathBuf::from)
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

/// The home's clock: the wall's time.
struct WallClock;

impl Clock for WallClock {
    fn now(&self) -> Times {
        let now = Moment(now_epoch_ms());
        Times {
            recording: now,
            authority: now,
        }
    }
}

/// What the fixture's worker does with one job.
#[derive(Clone)]
struct Worker {
    ticket: Id,
    product: Product,
    payload: String,
    verdict: String,
    model: String,
    /// The marker is left out, or signs for the product with these bytes behind it.
    marker: Option<&'static str>,
    exit: i32,
    /// The bundle a build leaves its `out`, its handoff and its strays in.
    leaves: Option<PathBuf>,
}

/// Stands in only for the worker's systemd unit: the home's own scope, journal, metering and loops
/// run as they are.
#[derive(Default)]
struct FixtureBackend {
    workers: Mutex<BTreeMap<Id, Worker>>,
    observations: Mutex<BTreeMap<Id, Observation>>,
}

impl FixtureBackend {
    fn queue(&self, worker: Worker) {
        self.workers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(worker.ticket, worker);
    }

    /// The worker whose bundle folder the unit's plan names.
    fn worker_of(&self, plan: &Plan) -> Worker {
        let mut workers = self.workers.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(workers.len(), 1, "one job at a time: {plan:?}");
        workers.pop_first().unwrap().1
    }
}

fn deliverable(product: &Product) -> &'static str {
    match product {
        Product::Result => "RESULT",
        Product::Review => "REVIEW",
        Product::Ideas => "IDEAS",
    }
}

/// What the worker of a build leaves beside its result: files of its own, a handoff that proposes a
/// GPU job, and things no return may carry.
fn leave_build(bundle: &Path) {
    fs::create_dir_all(bundle.join("out/data")).unwrap();
    fs::write(bundle.join("out/report.txt"), OUT_TEXT).unwrap();
    fs::write(bundle.join("out/data/table.bin"), table_bytes()).unwrap();
    fs::write(bundle.join("out/empty.log"), b"").unwrap();
    fs::write(bundle.join("model-copies/scratch.tmp"), b"scratch\n").unwrap();
    symlink("../model-copies/scratch.tmp", bundle.join("out/shortcut")).unwrap();
    fs::hard_link(
        bundle.join("model-copies/scratch.tmp"),
        bundle.join("out/twin"),
    )
    .unwrap();
    symlink("/etc/hostname", bundle.join("out/data/outside")).unwrap();
    fs::create_dir_all(bundle.join("CLIMB-HANDOFF/evidence")).unwrap();
    fs::write(bundle.join("CLIMB-HANDOFF/PROPOSAL.json"), PROPOSAL).unwrap();
    fs::write(bundle.join("CLIMB-HANDOFF/evidence/run-1.log"), EVIDENCE).unwrap();
    fs::write(bundle.join("notes-to-self.txt"), b"stray\n").unwrap();
    fs::write(bundle.join("roots/work/patched.rs"), b"fn patched() {}\n").unwrap();
}

const OUT_TEXT: &[u8] = b"built and tested\n";
const PROPOSAL: &[u8] = b"{\"propose\":\"gpu\",\"hours\":4}\n";
const EVIDENCE: &[u8] = b"loss 0.12 after 40 steps\n";

/// More than one kilobyte of every byte there is.
fn table_bytes() -> Vec<u8> {
    (0..=255u8).cycle().take(5_000).collect()
}

impl Backend for FixtureBackend {
    fn isolate(&self, _plan: &Plan) -> Result<(), UnitError> {
        Ok(())
    }

    fn arm(&self, _plan: &Plan, _journal: &Path) -> Result<(), UnitError> {
        Ok(())
    }

    fn exec(&self, plan: &Plan) -> Result<(), UnitError> {
        let worker = self.worker_of(plan);
        let scratch = &plan.request.scratch;
        fs::create_dir_all(scratch).expect("scratch dir");
        let name = deliverable(&worker.product);
        fs::write(scratch.join(name), &worker.payload).expect("write product");
        fs::write(scratch.join("VERDICT"), format!("{}\n", worker.verdict)).expect("write VERDICT");
        if let Some(more) = worker.marker {
            let marker = Completion {
                ticket: worker.ticket,
                product: worker.product.clone(),
                digest: file_hash(format!("{}{more}", worker.payload).as_bytes()),
                reported_model: worker.model.clone(),
            };
            fs::write(
                scratch.join("COMPLETE"),
                serde_json::to_vec(&marker).unwrap(),
            )
            .expect("write COMPLETE");
        }
        if let Some(bundle) = &worker.leaves {
            leave_build(bundle);
        }
        // The scope sees an end only once its moment has passed.
        let empty = Moment(plan.start.0 + 200);
        while now_epoch_ms() < empty.0 {
            thread::sleep(Duration::from_millis(25));
        }
        let key = plan.request.key;
        let end = UnitEnd {
            key,
            unit: plan.unit.clone(),
            cause: Cause::Exited,
            exit: Some(worker.exit),
            start: plan.start,
            empty,
            release: Id::of(
                Purpose::new("test.kit_bundles.release"),
                &[key.as_bytes(), &empty.0.to_be_bytes()],
            ),
        };
        self.observations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, Observation::Empty(end));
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
        )
        .pack(
            pack_artifacts::declaration(),
            pack_artifacts::body(),
            pack_artifacts::forms,
        );
    home.forms.push(|forms| {
        pack_budget_presets::forms(forms);
        forms.form::<WorkTry>(pack_budget_presets::forms::names::TELL_ARGS);
    });
    home
}

/// The folders of the home host and of this launch.
struct Folders {
    mirror: PathBuf,
    state: PathBuf,
    scratch: PathBuf,
    store: PathBuf,
    work: PathBuf,
    entry: ContentHash,
}

/// How long the model in the store is, and where its two stretches of data stand.
const MODEL_BYTES: u64 = 8 << 20;
const MODEL_DATA: [(u64, &[u8]); 2] = [(0, b"weights begin"), (6 << 20, b"weights end")];

impl Folders {
    fn create(root: &Path) -> Self {
        let made = |name: &str| {
            let folder = root.join(name);
            make_protected_dir(&folder);
            folder
        };
        let (mirror, store, work) = (made("mirror"), made("store"), made("work"));
        let entry = b"#!/bin/sh\necho ok\n";
        fs::create_dir(mirror.join("bin")).unwrap();
        fs::write(mirror.join("bin/worker"), entry).unwrap();
        fs::write(work.join("lib.rs"), b"fn standing() {}\n").unwrap();
        // A model with a hole of megabytes between its two stretches of data.
        fs::create_dir(store.join("fam")).unwrap();
        let mut model = fs::File::create(store.join("fam/alpha.bin")).unwrap();
        model.set_len(MODEL_BYTES).unwrap();
        for (at, data) in MODEL_DATA {
            model.seek(SeekFrom::Start(at)).unwrap();
            model.write_all(data).unwrap();
        }
        drop(model);
        chmod(&store.join("fam/alpha.bin"), 0o444);
        chmod(&store.join("fam"), 0o555);
        chmod(&store, 0o555);
        Self {
            mirror,
            state: made("state"),
            scratch: made("scratch"),
            store,
            work,
            entry: ContentHash::of(entry),
        }
    }
}

struct Lab {
    door: Option<ServedDoor>,
    root: TempDir,
    data: PathBuf,
    keys: PathBuf,
    owner_sock: PathBuf,
    seats_sock: PathBuf,
    folders: Folders,
    backend: Arc<FixtureBackend>,
    place: Place,
    /// The one place Nora alone reaches: her private artifact scope.
    private: Place,
    vault_id: Id,
    machine_id: Id,
    room: Id,
    line: LineId,
    lead: Seat,
    carrier: Seat,
    other: Seat,
    lead_grant: Id,
}

impl Drop for Lab {
    /// The store is made read-only for the kit; its folders must give way when the lab is removed.
    fn drop(&mut self) {
        for folder in [self.folders.store.clone(), self.folders.store.join("fam")] {
            let _ = fs::set_permissions(folder, fs::Permissions::from_mode(0o700));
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
        let mut cmd = Command::new(program());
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
        let mut child = Command::new(program())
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

    fn hook_start_with_session(
        &self,
        door_sock: &Path,
        place: Place,
        room: Id,
        session: Option<&str>,
        query: Option<&str>,
    ) -> String {
        let mut cmd = Command::new(program());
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

impl Lab {
    fn new(cap_seconds: u64) -> Self {
        let root = tempfile::Builder::new()
            .prefix("kit-bundles-")
            .tempdir_in("/tmp")
            .expect("tempdir");
        chmod(root.path(), 0o700);
        let data = root.path().join("data");
        let keys = root.path().join("keys");
        make_protected_dir(&data);
        make_protected_dir(&keys);

        let folders = Folders::create(root.path());
        let backend = Arc::new(FixtureBackend::default());
        let place = Place::whole_world(test_id("world-pine"));
        let private = Place::whole_world(test_id("world-of-nora-alone"));
        let owner_sock = door::door_in(&keys);
        let seats_sock = root.path().join("seats");

        // 1. Initialize vault on disk via `oneiron make` and capture machine identity + public key.
        let make_out = Command::new(program())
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
            opening.clock = Arc::new(WallClock);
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
        let initial_host = Self::open_host(&data, &keys, None, &backend);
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
            "artifacts",
        ] {
            let out = Command::new(program())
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

        // Create disposable seats: Nora (lead), Taro (carrier), Bram (another member of the room).
        let lead = Self::make_seat(
            root.path(),
            &owner_sock,
            vault_id,
            machine_id,
            place,
            room,
            "lead",
            "Nora",
        );
        let carrier = Self::make_seat(
            root.path(),
            &owner_sock,
            vault_id,
            machine_id,
            place,
            room,
            "carrier",
            "Taro",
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
                spoken_at: Moment(now_epoch_ms()),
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
            SettingValue::Map(
                ["build", "ideas", "review", "second-view", "unlisted"]
                    .map(|role| {
                        let offers = vec![SettingValue::Text("offer-alpha".into())];
                        (format!("{role}.hard"), SettingValue::List(offers))
                    })
                    .into(),
            ),
        );

        // Grants for lead (Nora): member role here and, she alone, at her private place, and the
        // scoped lead grant her jobs are authorised under.
        for at in [place, private] {
            Self::owner_call_on(
                &owner_sock,
                "grant.give_role",
                json!({"holder": lead.holder, "role": roles::MEMBER.as_str(), "reach": {"At": at}}),
                json!(at),
            );
        }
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

        // Grants for the other seat (Bram): the room's member, with the same reads and the same ack.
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
            SettingValue::Name(Name::new("on")),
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
        // The home starts no unit while the place's clock is paused.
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
            folders,
            backend,
            place,
            private,
            vault_id,
            machine_id,
            room,
            line,
            lead,
            carrier,
            other,
            lead_grant,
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
            mirror: self.folders.mirror.clone(),
            state: self.folders.state.clone(),
            scratch: self.folders.scratch.clone(),
            account: "worker-acct".into(),
            line: self.line.0,
            unit: Name::new("second"),
        }
    }

    fn open_host(
        data: &Path,
        keys: &Path,
        scope: Option<LocalScope>,
        backend: &Arc<FixtureBackend>,
    ) -> Host {
        let mut opening = Opening::on_this_machine(data.to_path_buf(), keys.to_path_buf());
        opening.clock = Arc::new(WallClock);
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
        let host = Self::open_host(&self.data, &self.keys, Some(self.scope()), &self.backend);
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
        Self::owner_call_on(
            owner_sock,
            "scope.add_to_room",
            json!({"room": room.to_hex(), "who": person.to_hex(), "history": "Full", "role": null}),
            json!(place),
        );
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
        Seat {
            person,
            holder: json!(Holder::person(person)),
            folder,
            _key: key,
        }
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

/// One job a helper was authorised to do, before its order is placed.
struct Job {
    ticket: JobTicket,
    request: Id,
    /// The artifact version behind each pinned input, as the lead hands it to the kit.
    files: Value,
}

impl Job {
    fn bundle(&self, lab: &Lab) -> PathBuf {
        let top = self.ticket.inputs[0].0.split('/').next().unwrap();
        lab.folders.mirror.join(top)
    }

    fn asks(&self, roots: Value, models: Value) -> Value {
        json!({"brief": self.ticket.inputs[0].0, "files": self.files, "roots": roots, "models": models})
    }
}

impl Lab {
    /// A file of the lead's own at her private place: how an approved attachment begins.
    fn shelve(&self, name: &str, bytes: &[u8]) -> Uploaded {
        self.lead.cli_done(
            &self.seats_sock,
            self.private,
            "artifacts.upload",
            &Upload {
                file: None,
                name: name.into(),
                media_type: "application/octet-stream".into(),
                bytes: bytes.to_vec(),
                fork_from: None,
                made_from: None,
            },
            None,
        )
    }

    fn private_read<A: Serialize, O: DeserializeOwned>(&self, verb: &str, args: &A) -> O {
        self.lead
            .cli_done(&self.seats_sock, self.private, verb, args, None)
    }

    fn lead_json(&self, verb: &str, args: Value) -> Value {
        let key = door::OwnKey::open(&self.lead.folder).unwrap();
        let params = json!({"verb": verb, "place": self.place, "args": args});
        let (reply, _) = door::call_as(&self.seats_sock, &key, &params.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn lead_read<A: Serialize, O: DeserializeOwned>(&self, verb: &Name, args: &A) -> O {
        self.lead
            .cli_done(&self.seats_sock, self.place, verb.as_str(), args, None)
    }

    /// The lead shelves the inputs, pins the worker over them and authorises the job: J4's own way.
    fn authorize(&self, label: &str, role: &str, product: Product, files: &[(&str, &[u8])]) -> Job {
        let mut pins = Vec::new();
        let mut inputs = Vec::new();
        let mut shelved = serde_json::Map::new();
        for (name, bytes) in files {
            let made = self.shelve(&format!("for {label}: {name}"), bytes);
            let name = format!("{label}/{name}");
            shelved.insert(
                name.clone(),
                json!({"file": made.file, "version": made.version}),
            );
            pins.push((name.clone(), ContentHash::of(bytes)));
            inputs.push((name, made.hash.0));
        }
        let mut create = task_forms::CreateArgs::line(&format!("job {label}"));
        create.brief.objective = format!("Do {label}");
        let task = decode_hex_id(
            &Self::owner_call_on(
                &self.owner_sock,
                "tasks.create",
                json!(create),
                json!(self.place),
            )["output"]["task"],
        );
        self.lead_json(
            "tasks.dispatch",
            json!({"gives": [{"task": task, "to": self.carrier.person}]}),
        );
        let seen = self.lead.cli_call_raw(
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
        assert!(seen.status.success());
        let seen: Value = serde_json::from_slice(&seen.stdout).unwrap();
        let raw = hex::decode_vec(seen["output_raw"].as_str().unwrap()).unwrap();
        let (body, len) = raw.split_last_chunk::<4>().unwrap();
        let tail = &body[body.len() - u32::from_le_bytes(*len) as usize..];
        let assignment: DispatchSeen = postcard::from_bytes::<Option<DispatchSeen>>(tail)
            .unwrap()
            .expect("the assignment");

        let entry = "bin/worker".to_string();
        let mut args = vec![entry.clone()];
        for (name, hash) in &inputs {
            args.extend([name.clone(), hex::encode(hash)]);
        }
        let spec = UnitSpec {
            entry: entry.clone(),
            pin: self.folders.entry,
            inputs: pins,
            tasks: 16,
            grace_ms: 1_000,
        };
        let pinned: WorkloadRef = self.lead_read(
            &gpu_verbs::WORKLOAD_PIN,
            &WorkloadPin {
                scope_form: UNIT,
                spec: postcard::to_allocvec(&spec).unwrap(),
                args,
                outputs: [deliverable(&product), "VERDICT", "COMPLETE"]
                    .map(String::from)
                    .to_vec(),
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
            },
        );
        let ticket = test_id(&format!("ticket {label}"));
        let words = format!("ticket:{}", ticket.to_hex());
        let note = note_forms::CreateArgs {
            kind: "observation".into(),
            title: format!("request job: {words}"),
            text: words,
            tags: vec!["request".into(), "request-job".into()],
            about: vec![],
            overrides: Default::default(),
            source: Source::Generated,
            written_from: vec![],
            origin: None,
        };
        let request = decode_hex_id(&self.lead_json("notes.create", json!(note))["note"]);
        let now = now_epoch_ms();
        let dispatch = Dispatch {
            ticket,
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
                cutoff_ms: Some(8_000),
                limits: Limits {
                    machines: vec![self.machine_id],
                    ..Limits::default()
                },
                wishes: Wishes::default(),
                class: OrderClass::Normal,
                wait: Wait::Until(Moment(now + 600_000)),
                retry_on: vec![],
                rent_from: None,
                after: None,
                output_to: Some(request),
            },
            role: role.into(),
            difficulty: Difficulty::Hard,
            need: format!("Do {label}"),
            prompt: format!("Read the brief of {label} and hand in what it asks"),
            product,
            unit: "second".into(),
            entry,
            inputs,
            deadline: Moment(now + 900_000),
            effort: None,
            offer: None,
        };
        Job {
            ticket: self
                .lead
                .job_authorize(&self.seats_sock, self.place, &dispatch),
            request,
            files: Value::Object(shelved),
        }
    }

    /// The carrier redeems the ticket: J4's own placing, no part of the kit.
    fn place_order(&self, job: &Job) -> Id {
        let placed: OrderOutcome = self.carrier.cli_done(
            &self.seats_sock,
            self.place,
            gpu_verbs::ORDER_PLACE_BOUND.as_str(),
            &Redemption {
                ticket: job.ticket.ticket,
                request: job.request,
                expected: Some(job.ticket.clone()),
            },
            None,
        );
        placed.order
    }

    /// The home runs the job through its fixture worker, and the lead's real report comes back.
    fn work(&self, job: &Job, worker: Worker) -> ReportItem {
        self.backend.queue(worker);
        let order = self.place_order(job);
        let start = Instant::now();
        loop {
            let mut reports = self.reports().into_iter();
            if let Some(item) = reports.find(|item| item.order == order) {
                return item;
            }
            let status: OrderStatusSeen =
                self.lead_read(&gpu_verbs::ORDER_STATUS, &OrderRef { order });
            assert!(start.elapsed() < TIMEOUT, "no report yet: {status:?}");
            thread::sleep(POLL);
        }
    }

    fn reports(&self) -> Vec<ReportItem> {
        let page: ReportPageSeen = self.lead_read(
            &gpu_verbs::REPORT_PAGE,
            &ReportPageAsk {
                after: None,
                limit: 64,
            },
        );
        page.items
    }

    fn state_of(&self, report: Id) -> ReportState {
        let mut reports = self.reports().into_iter();
        reports.find(|item| item.report == report).unwrap().state
    }

    /// The lead's next opening shows her the reports, and she completes that turn: the home then
    /// records the intake of every report the opening named.
    fn take_reports(&self, session: &str) -> String {
        let shown = self.lead.hook_start_with_session(
            &self.seats_sock,
            self.place,
            self.room,
            Some(session),
            Some("take the reports"),
        );
        let mut turns = self.room_page().turns.into_iter().rev();
        let open = turns
            .find(|t| t.row.author == self.lead.person && t.end == TalkEnd::Incomplete)
            .expect("the opening left an open turn");
        self.post_lead_turn("taken", Some(open.turn), TalkEnd::Complete);
        shown
    }

    /// Cancelled jobs' reports, newer than every other: they push the older ones off the first page.
    fn publish_cancelled(&self, count: usize) -> Vec<Job> {
        Self::owner_set_setting_at(
            &self.owner_sock,
            &gpu_keys::MACHINE_EXECUTION,
            SettingPlace::Machine(self.machine_id),
            SettingValue::Name(Name::new("off")),
        );
        let machine_key = door::OwnKey::open(&self.keys).unwrap();
        let mut jobs = Vec::new();
        for number in 0..count {
            let label = format!("cancelled-{number}");
            let job = self.authorize(&label, "build", Product::Result, &[("brief.md", b"none\n")]);
            let order = self.place_order(&job);
            let _: OrderOutcome = self.lead_read(
                &gpu_verbs::ORDER_CANCEL,
                &CancelArgs {
                    order,
                    why: gpu_words::CANCELLED,
                    key: None,
                },
            );
            let finish = Finish {
                order,
                last: None,
                verdict: gpu_words::CANCELLED.as_str().into(),
            };
            let params = json!({
                "verb": gpu_verbs::RESULT_FINISH.as_str(),
                "place": self.place,
                "args_raw": hex::encode(&postcard::to_allocvec(&finish).unwrap()),
            });
            let (reply, _) =
                door::call_as(&self.seats_sock, &machine_key, &params.to_string()).unwrap();
            assert_eq!(reply["result"]["answer"], "done", "{reply}");
            jobs.push(job);
        }
        jobs
    }

    /// Every file of the lead's private place under one name: its versions, and the newest bytes.
    fn shelf(&self, under: &str) -> BTreeMap<String, (usize, Vec<u8>)> {
        let all = ListAsked {
            after: None,
            count: 1_024,
        };
        let files: Vec<FileSeen> = self.private_read("artifacts.list", &all);
        let mut found = BTreeMap::new();
        for file in files {
            let Some(name) = file.name.strip_prefix(under) else {
                continue;
            };
            let artifact = pack_artifacts::file_key(file.file);
            let asked = ArtifactAsked {
                artifact: artifact.clone(),
            };
            let versions: Vec<VersionSeen> = self.private_read("artifacts.versions", &asked);
            let whole = ReadAsked {
                artifact,
                version: None,
                from: 0,
                len: None,
            };
            let head: BytesRead = self.private_read("artifacts.read", &whole);
            let twice = found.insert(name.to_string(), (versions.len(), head.bytes));
            assert_eq!(twice, None, "two files are named {}", file.name);
        }
        found
    }

    /// All the kit may only read: the mirror with every bundle, the writable root and the store.
    fn source_lane(&self) -> [Tree; 3] {
        [
            &self.folders.mirror,
            &self.folders.work,
            &self.folders.store,
        ]
        .map(|folder| tree(folder))
    }
}

/// Each entry under a folder: its mode, its inode, its last change, and its bytes or link.
type Tree = BTreeMap<String, (u32, u64, i64, Vec<u8>)>;

fn tree(root: &Path) -> Tree {
    let mut found = Tree::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            let seen = fs::symlink_metadata(&path).unwrap();
            let content = if seen.is_symlink() {
                let target = fs::read_link(&path).unwrap();
                target.into_os_string().into_encoded_bytes()
            } else if seen.is_dir() {
                pending.push(path.clone());
                vec![]
            } else {
                fs::read(&path).unwrap()
            };
            let name = path.strip_prefix(root).unwrap().to_str().unwrap();
            let changed = seen.mtime() * 1_000_000_000 + seen.mtime_nsec();
            found.insert(name.into(), (seen.mode(), seen.ino(), changed, content));
        }
    }
    found
}

/// What one run of the piece answered.
#[derive(Debug, PartialEq)]
struct Run {
    code: Option<i32>,
    raw: String,
    reply: Value,
}

impl Run {
    #[track_caller]
    fn is(&self, state: &str, reason: &str) -> &Self {
        assert_eq!(
            (
                self.reply["state"].as_str(),
                self.reply["reason"].as_str(),
                self.code
            ),
            (
                Some(state),
                Some(reason),
                Some(i32::from(state == "unknown"))
            ),
            "{}",
            self.raw
        );
        self
    }

    fn names(&self) -> Vec<&str> {
        let refs = self.reply["refs"].as_array().unwrap();
        refs.iter()
            .map(|one| one["name"].as_str().unwrap())
            .collect()
    }
}

/// The lead's launch of the piece: its four names, over a program that writes each call down. A
/// trap lets some writes pass; the next one lands, and then the kit is killed or loses its answer.
struct Kit {
    program: PathBuf,
    log: PathBuf,
    trap: PathBuf,
    decoys: PathBuf,
    profile: PathBuf,
}

impl Kit {
    fn new(lab: &Lab) -> Self {
        let root = lab.root.path().join("kit");
        let decoys = root.join("decoys");
        make_protected_dir(&decoys);
        let kit = Self {
            program: root.join("program"),
            log: root.join("calls"),
            trap: root.join("trap"),
            profile: root.join("profile.json"),
            decoys,
        };
        let (log, trap) = (kit.log.display(), kit.trap.display());
        let real = program().canonicalize().unwrap();
        let real = real.display();
        let script = format!(
            r#"#!/bin/sh
printf '%s\n' "$*" >> '{log}'
case "$*" in
*' call artifacts.upload '*|*' call gpu.report.ack '*)
  if [ -s '{trap}' ]; then
    read -r pass how < '{trap}'
    if [ "$pass" -gt 0 ]; then
      printf '%s %s\n' "$((pass - 1))" "$how" > '{trap}'
    else
      : > '{trap}'
      '{real}' "$@" > /dev/null 2>&1
      if [ "$how" = kill ]; then kill -9 "$PPID"; fi
      exit 1
    fi
  fi ;;
esac
exec '{real}' "$@"
"#
        );
        let decoy = format!("#!/bin/sh\n: > '{}'\n", kit.decoys.join("ran").display());
        for (path, text) in [
            (kit.program.clone(), script),
            (kit.decoys.join("oneiron"), decoy),
        ] {
            fs::write(&path, text).unwrap();
            chmod(&path, 0o700);
        }
        let profile = json!({
            "source": {
                "vault": lab.vault_id.to_hex(),
                "place": lab.place,
                "room": lab.room.to_hex(),
                "lead": lab.lead.person.to_hex(),
            },
            "bundles": lab.folders.mirror,
            "models": lab.folders.store,
            "artifacts": lab.private,
            "helpers": {"build": "astra", "ideas": "astra", "review": "astra", "second-view": "fable"},
            "roots": {"work": {"path": lab.folders.work, "roles": ["build"]}},
        });
        fs::write(&kit.profile, profile.to_string()).unwrap();
        chmod(&kit.profile, 0o400);
        kit
    }

    fn launch(&self, lab: &Lab, seat: &Seat, program: &Path, op: &str, frame: &Value) -> Output {
        let mut child = Command::new("/usr/bin/python3")
            .env_clear()
            .env("ONEIRON_PROGRAM", program)
            .env("ONEIRON_DOOR", &lab.seats_sock)
            .env("ONEIRON_AS", &seat.folder)
            .env("ONEIRON_KIT_PROFILE", &self.profile)
            // Two ways to another program that the piece must never take.
            .env("ONEIRON_BIN", self.decoys.join("oneiron"))
            .env("PATH", &self.decoys)
            .current_dir("/")
            .arg("-I")
            .arg(repo().join("tools/house/kit/bundles.py"))
            .arg(op)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        input.write_all(frame.to_string().as_bytes()).unwrap();
        drop(input);
        child.wait_with_output().unwrap()
    }

    /// One run by the lead, on a source lane that stands as it stood once the run is over.
    fn run(&self, lab: &Lab, op: &str, frame: &Value) -> Run {
        let before = (op == "collect").then(|| lab.source_lane());
        let run = self.run_as(lab, &lab.lead, &self.program, op, frame);
        if let Some(before) = before {
            assert!(lab.source_lane() == before, "collect changed its source");
        }
        run
    }

    fn run_as(&self, lab: &Lab, seat: &Seat, program: &Path, op: &str, frame: &Value) -> Run {
        let out = self.launch(lab, seat, program, op, frame);
        assert_eq!(String::from_utf8_lossy(&out.stderr), "");
        let raw = String::from_utf8(out.stdout).unwrap();
        assert_eq!(raw.lines().count(), 1, "{raw}");
        Run {
            code: out.status.code(),
            reply: serde_json::from_str(&raw).unwrap(),
            raw,
        }
    }

    /// Lets `pass` writes through; the one after them lands, and then the kit is stopped there.
    fn set_trap(&self, pass: usize, how: &str) {
        fs::write(&self.trap, format!("{pass} {how}\n")).unwrap();
    }

    /// The verbs of every call so far, in their order.
    fn verbs(&self) -> Vec<String> {
        let log = fs::read_to_string(&self.log).unwrap_or_default();
        log.lines()
            .filter_map(|line| line.split_once(" call "))
            .map(|(_, rest)| rest.split(' ').next().unwrap().to_string())
            .collect()
    }

    fn count(&self, verb: &str) -> usize {
        self.verbs().iter().filter(|one| *one == verb).count()
    }
}

fn frame(lab: &Lab, phase: &str, source: Id, revision: &str, input: Value) -> Value {
    json!({
        "vault": lab.vault_id.to_hex(),
        "place": lab.place,
        "room": lab.room.to_hex(),
        "lead": lab.lead.person.to_hex(),
        "phase": phase,
        "source": source.to_hex(),
        "revision": revision,
        "settings": {"helpers": {"fable_kib": 4}},
        "input": input,
    })
}

fn stage_frame(lab: &Lab, job: &Job, input: Value) -> Value {
    frame(
        lab,
        "before",
        job.ticket.ticket,
        &job.ticket.revision,
        input,
    )
}

fn collect_frame(lab: &Lab, item: &ReportItem) -> Value {
    frame(lab, "after", item.report, &item.handle.to_hex(), json!({}))
}

/// The WHERE of one report as it stands now.
fn where_of(lab: &Lab, report: Id) -> Value {
    let shelf = lab.shelf(&format!("{}/WHERE", report.to_hex()));
    serde_json::from_slice(&shelf[""].1).unwrap()
}

/// The unit's worker of a job that ends well and names the ticket's model at its revision.
fn worker(job: &Job, product: Product, payload: &str, verdict: &str) -> Worker {
    Worker {
        ticket: job.ticket.ticket,
        product,
        payload: payload.into(),
        verdict: verdict.into(),
        model: format!("{MODEL}@rev-1"),
        marker: Some(""),
        exit: 0,
        leaves: None,
    }
}

const RESULT: &str = "The parser reads an empty slice.\nEvery case of the table passes.\n";

/// A build's bundle: every refusal lays nothing, the good request lays all of it, and the same
/// request again is the bundle that stands.
fn stage_the_build(lab: &Lab, kit: &Kit) -> Job {
    let brief: &[u8] = b"Make the parser read an empty slice.\n";
    let files = [("brief.md", brief), ("data/cases.bin", &table_bytes())];
    let job = lab.authorize("build-one", "build", Product::Result, &files);
    let good = job.asks(json!(["work"]), json!(["fam/alpha.bin"]));
    let asked = |input: &Value| stage_frame(lab, &job, input.clone());
    let changed = |at: &str, value: Value| {
        let mut input = good.clone();
        *input.pointer_mut(at).unwrap() = value;
        stage_frame(lab, &job, input)
    };
    let before = tree(&lab.folders.mirror);
    let cases = job.files["build-one/data/cases.bin"].clone();
    let unknown = test_id("a ticket nobody authorised");
    let mut late = asked(&good);
    late["phase"] = json!("after");
    let refusals = [
        (changed("/files/build-one~1brief.md", cases), "pin-mismatch"),
        (changed("/files", json!({})), "unapproved-input"),
        (changed("/roots", json!(["home"])), "unapproved-root"),
        (changed("/models", json!(["../work/lib.rs"])), "unsafe-name"),
        (changed("/models", json!(["fam"])), "unapproved-model"),
        (
            frame(lab, "before", unknown, &unknown.to_hex(), good.clone()),
            "no-such-ticket",
        ),
        (
            frame(
                lab,
                "before",
                job.ticket.ticket,
                &unknown.to_hex(),
                good.clone(),
            ),
            "changed",
        ),
        (late, "invalid-request"),
    ];
    for (frame, reason) in &refusals {
        kit.run(lab, "stage", frame).is("refused", reason);
    }
    // Another seat's key, or a program that is no absolute path, never gets as far as the ticket.
    kit.run_as(lab, &lab.other, &kit.program, "stage", &asked(&good))
        .is("refused", "not-authorized");
    kit.run_as(lab, &lab.lead, Path::new("oneiron"), "stage", &asked(&good))
        .is("refused", "invalid-launch");
    // A store this launch could write is not a read-only one.
    chmod(&lab.folders.store, 0o755);
    kit.run(lab, "stage", &asked(&good))
        .is("refused", "store-writable");
    chmod(&lab.folders.store, 0o555);
    assert_eq!(
        tree(&lab.folders.mirror),
        before,
        "a refusal lays nothing down"
    );

    let staged = kit.run(lab, "stage", &asked(&good));
    staged.is("done", "ok");
    let bundle = job.bundle(lab);
    let laid = tree(&bundle);
    let kinds: Vec<(&str, u32)> = laid.iter().map(|(name, e)| (name.as_str(), e.0)).collect();
    assert_eq!(
        kinds,
        [
            ("WHERE.json", 0o100_444),
            ("brief.md", 0o100_444),
            ("data", 0o040_700),
            ("data/cases.bin", 0o100_444),
            ("model-copies", 0o040_700),
            ("model-copies/fam", 0o040_700),
            ("model-copies/fam/alpha.bin", 0o100_600),
            ("models", 0o120_777),
            ("out", 0o040_700),
            ("roots", 0o040_700),
            ("roots/work", 0o120_777),
        ]
    );
    assert_eq!(fs::metadata(&bundle).unwrap().mode() & 0o777, 0o700);
    assert_eq!(laid["brief.md"].3, brief);
    assert_eq!(laid["data/cases.bin"].3, table_bytes());
    assert_eq!(
        fs::read_link(bundle.join("models")).unwrap(),
        lab.folders.store
    );
    assert_eq!(
        fs::read_link(bundle.join("roots/work")).unwrap(),
        lab.folders.work
    );
    let model = fs::read(lab.folders.store.join("fam/alpha.bin")).unwrap();
    assert!(laid["model-copies/fam/alpha.bin"].3 == model);
    let copy = fs::metadata(bundle.join("model-copies/fam/alpha.bin")).unwrap();
    assert!(copy.blocks() * 512 < MODEL_BYTES / 8, "the hole was filled");
    let manifest: Value = serde_json::from_slice(&laid["WHERE.json"].3).unwrap();
    assert_eq!(manifest["ticket"], json!(job.ticket.ticket));
    assert_eq!(manifest["brief"], "build-one/brief.md");
    assert_eq!(
        manifest["files"][1]["hash"],
        hex::encode(&job.ticket.inputs[1].1)
    );
    assert_eq!(
        manifest["roots"],
        json!([{"name": "work", "path": lab.folders.work}])
    );

    assert_eq!(kit.run(lab, "stage", &asked(&good)), staged);
    kit.run(lab, "stage", &changed("/roots", json!([])))
        .is("refused", "changed");
    assert_eq!(tree(&bundle), laid, "a bundle is laid once");
    job
}

/// The build's return: cut in half by a stopped kit and a reopened home, taken up again, whole,
/// and acknowledged once.
fn bring_the_build_home(lab: &mut Lab, kit: &Kit, job: &Job) -> ReportItem {
    let bundle = job.bundle(lab);
    let item = lab.work(
        job,
        Worker {
            leaves: Some(bundle.clone()),
            ..worker(job, Product::Result, RESULT, "built and proved")
        },
    );
    assert_eq!(item.state, ReportState::Unread(item.report));
    let asked = collect_frame(lab, &item);
    let under = format!("{}/", item.report.to_hex());
    let order = OrderRef { order: item.order };
    let kept: ResultSeen = lab.lead_read(&gpu_verbs::RESULT_READ, &order);
    let turns = lab.room_page();

    // The fourth upload lands and the kit is gone. The home goes down too, and comes back.
    kit.set_trap(3, "kill");
    let lane = lab.source_lane();
    let cut = kit.launch(lab, &lab.lead, &kit.program, "collect", &asked);
    assert_eq!((cut.status.code(), cut.stdout.as_slice()), (None, &b""[..]));
    lab.reopen();
    assert!(lab.source_lane() == lane);
    let half = lab.shelf(&under);
    let names: Vec<&str> = half.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        ["RESULT", "WHERE", "out/data/table.bin", "out/empty.log"]
    );
    assert_eq!(where_of(lab, item.report)["state"], "returning");
    assert_eq!(lab.state_of(item.report), ReportState::Unread(item.report));

    // Other content under the names the plan already holds is refused, and nothing is written.
    fs::write(bundle.join("out/report.txt"), b"rewritten\n").unwrap();
    kit.run(lab, "collect", &asked).is("refused", "changed");
    fs::write(bundle.join("out/report.txt"), OUT_TEXT).unwrap();
    assert_eq!(lab.shelf(&under), half);

    // An upload lands and its answer is lost: not known, so not claimed, and not done twice.
    kit.set_trap(1, "lose");
    kit.run(lab, "collect", &asked)
        .is("unknown", "door-unanswered");
    assert_eq!(lab.shelf(&under).len(), 6);

    let home = kit.run(lab, "collect", &asked);
    home.is("waiting", "intake-pending");
    assert_eq!(
        home.names(),
        [
            "RESULT",
            "out",
            "out",
            "out",
            "CLIMB-HANDOFF",
            "CLIMB-HANDOFF",
            "WHERE"
        ]
    );
    let shelf = lab.shelf(&under);
    let table = table_bytes();
    let whole: BTreeMap<&str, (usize, &[u8])> = BTreeMap::from([
        ("RESULT", (1, RESULT.as_bytes())),
        ("out/data/table.bin", (1, &table[..])),
        ("out/empty.log", (1, &b""[..])),
        ("out/report.txt", (1, OUT_TEXT)),
        ("CLIMB-HANDOFF/PROPOSAL.json", (1, PROPOSAL)),
        ("CLIMB-HANDOFF/evidence/run-1.log", (1, EVIDENCE)),
        ("WHERE", (2, &shelf["WHERE"].1[..])),
    ]);
    let stands: BTreeMap<&str, (usize, &[u8])> = shelf
        .iter()
        .map(|(name, (versions, bytes))| (name.as_str(), (*versions, &bytes[..])))
        .collect();
    assert_eq!(stands, whole, "each file once, byte for byte, and no other");

    let told = where_of(lab, item.report);
    assert_eq!(told["state"], "returned");
    assert_eq!(told["reason"], "see-where");
    assert_eq!(told["report_state"], "Unread");
    let source = json!({
        "vault": lab.vault_id, "place": lab.place, "room": lab.room, "lead": lab.lead.person,
        "report": item.report, "result": item.handle, "order": item.order,
        "ticket": job.ticket.ticket, "kind": "build", "role": "build", "model": MODEL,
        "reported_model": format!("{MODEL}@rev-1"), "deliverable": "RESULT",
        "verdict": "built and proved",
        "product": {
            "output": "RESULT", "attempt": 1, "bytes": RESULT.len(),
            "hash": hex::encode(&file_hash(RESULT.as_bytes())),
        },
        "inputs": job.ticket.inputs.iter()
            .map(|(name, hash)| json!({"name": name, "hash": hex::encode(hash)}))
            .collect::<Vec<_>>(),
    });
    assert_eq!(told["source"], source);
    assert_eq!(
        told["checks"],
        json!({"exit": true, "marker": true, "digest": true, "model": true, "bundle": true})
    );
    assert_eq!(
        told["omissions"],
        json!([
            {"name": "out/data/outside", "why": "link"},
            {"name": "out/shortcut", "why": "link"},
            {"name": "out/twin", "why": "link"},
            {"name": "model-copies", "why": "scratch"},
            {"name": "models", "why": "link-of-the-bundle"},
            {"name": "notes-to-self.txt", "why": "stray"},
            {"name": "roots", "why": "link-of-the-bundle"},
        ])
    );
    let refs = home.reply["refs"].as_array().unwrap();
    for (told, given) in told["files"].as_array().unwrap().iter().zip(refs) {
        for field in ["file", "version", "hash", "bytes"] {
            assert_eq!(told[field], given[field]);
        }
        let bytes = whole[told["name"].as_str().unwrap()].1;
        assert_eq!(given["hash"], hex::encode(&file_hash(bytes)));
    }

    // Until the home has the lead's intake there is no acknowledgement; asking again writes nothing.
    let uploads = kit.count("artifacts.upload");
    assert_eq!(kit.run(lab, "collect", &asked), home);
    assert_eq!(kit.count("gpu.report.ack"), 0);
    assert_eq!(lab.state_of(item.report), ReportState::Unread(item.report));
    assert_eq!(
        lab.room_page(),
        turns,
        "the kit writes no turn that could wake the lead"
    );

    let shown = lab.take_reports("the build's report");
    assert!(shown.contains(&item.report.to_hex()), "{shown}");
    let turns = lab.room_page();
    assert_eq!(
        lab.state_of(item.report),
        ReportState::Received(item.report)
    );
    let done = kit.run(lab, "collect", &asked);
    done.is("done", "see-where");
    assert_eq!(done.reply["refs"], home.reply["refs"]);
    assert_eq!(lab.state_of(item.report), ReportState::Acked(item.report));
    assert_eq!(kit.run(lab, "collect", &asked), done);
    assert_eq!(kit.count("gpu.report.ack"), 1);
    assert_eq!(kit.count("artifacts.upload"), uploads);
    assert_eq!(lab.shelf(&under), shelf);
    assert_eq!(lab.room_page(), turns);
    let left: ResultSeen = lab.lead_read(&gpu_verbs::RESULT_READ, &order);
    assert_eq!((left.order, left.result), (kept.order, kept.result));
    assert_eq!((kept.unread, left.unread), (true, false));
    // No word, file name or verdict of the helper's is in what the launcher is told.
    for run in [&home, &done] {
        for spill in [
            "parser",
            "built",
            "table",
            "PROPOSAL",
            "outside",
            "build-one",
        ] {
            assert!(!run.raw.contains(spill), "{spill}: {}", run.raw);
        }
    }
    item
}

/// How one return is brought home: the kit is stopped in this way right after each of its writes,
/// and the lead has taken the report into a turn before the first of them, or not yet.
struct Way {
    stop: &'static str,
    writes: usize,
    taken: bool,
}

/// One job of another kind: staged by the kit, worked, and collected.
fn bring_home(
    lab: &Lab,
    kit: &Kit,
    (label, role): (&str, &str),
    way: Way,
    worker_of: impl FnOnce(&Job) -> Worker,
) -> (ReportItem, Run) {
    let product = match role {
        "ideas" => Product::Ideas,
        _ => Product::Review,
    };
    let job = lab.authorize(label, role, product, &[("brief.md", b"Look at it.\n")]);
    // A root approved for a build is no root of any other job.
    let asked = job.asks(json!(["work"]), json!([]));
    kit.run(lab, "stage", &stage_frame(lab, &job, asked))
        .is("refused", "unapproved-root");
    let asked = job.asks(json!([]), json!([]));
    kit.run(lab, "stage", &stage_frame(lab, &job, asked))
        .is("done", "ok");
    assert!(!job.bundle(lab).join("out").exists());
    assert!(!job.bundle(lab).join("roots").exists());
    let item = lab.work(&job, worker_of(&job));
    let asked = collect_frame(lab, &item);
    if way.taken {
        lab.take_reports(label);
    }
    let state = lab.state_of(item.report);
    let before = kit.count("artifacts.upload");
    for _ in 0..way.writes {
        kit.set_trap(0, way.stop);
        if way.stop == "kill" {
            let cut = kit.launch(lab, &lab.lead, &kit.program, "collect", &asked);
            assert_eq!((cut.status.code(), cut.stdout.len()), (None, 0));
        } else {
            kit.run(lab, "collect", &asked)
                .is("unknown", "door-unanswered");
        }
        let now = lab.state_of(item.report);
        assert_eq!(now, state, "no part of a return is acknowledged");
    }
    let run = kit.run(lab, "collect", &asked);
    if way.taken {
        assert_eq!(state, ReportState::Received(item.report));
        assert_eq!(lab.state_of(item.report), ReportState::Acked(item.report));
        run.is("done", "ok");
    } else {
        run.is("waiting", "intake-pending");
    }
    let made = kit.count("artifacts.upload") - before;
    assert_eq!(
        made, way.writes,
        "each write is made once, wherever a run stops"
    );
    (item, run)
}

const IDEAS: &str = "# Ideas\n\n1. Keep the parse tree\n   First test: parse the corpus twice\n   \
    Cost: 20 minutes\n2. Drop the second pass\n   First test: take it out and run the suite\n   \
    Cost: 2 hours\n";
const LISTED_REVIEW: &str = "# Review\n\n## MUST FIX (2)\n- src/parser.rs:42 an empty slice panics\n\
    - The naming is odd.\n## NICE\n- Rename the helper.\n## SKIP\n- The old tests stay.\n";
const LINED_REVIEW: &str = "Must-fix: reject an empty slice.\nEvidence: parse(&[]) panics\n\
    Nice: Rename the helper.\nSkip: Keep the shim.\n";
const VIEW: &str = "## Ideas\nFold both passes.\n## Architecture\nOne parser, one table.\n\
    ## Questions\nWho reads the table?\n";

/// Ideas and both reviews: each comes home in the shape its lead reads. The three whose reports the
/// lead had not taken yet are given back, still to be acknowledged.
fn every_other_return_has_its_shape(lab: &Lab, kit: &Kit) -> Vec<ReportItem> {
    let shelf = |item: &ReportItem| lab.shelf(&format!("{}/", item.report.to_hex()));
    let only = |item: &ReportItem, name: &str, bytes: &str| {
        let found = shelf(item);
        let names: Vec<&str> = found.keys().map(String::as_str).collect();
        assert_eq!(names, [name, "WHERE"]);
        assert_eq!(found[name], (1, bytes.as_bytes().to_vec()));
    };
    let later = || lab.shelf(&format!("{}/LATER", lab.room.to_hex()));
    let way = |stop, writes, taken| Way {
        stop,
        writes,
        taken,
    };

    let (ideas, run) = bring_home(
        lab,
        kit,
        ("ideas-one", "ideas"),
        way("kill", 3, false),
        |job| worker(job, Product::Ideas, IDEAS, "two ideas"),
    );
    assert_eq!(run.names(), ["IDEAS", "WHERE"]);
    only(&ideas, "IDEAS", IDEAS);
    let told = where_of(lab, ideas.report);
    assert_eq!(told["reason"], "ok");
    assert_eq!(
        told["ideas"],
        json!([
            {
                "rank": 1, "idea": "Keep the parse tree",
                "first_test": "parse the corpus twice", "cost": "20 minutes",
            },
            {
                "rank": 2, "idea": "Drop the second pass",
                "first_test": "take it out and run the suite", "cost": "2 hours",
            },
        ])
    );
    assert_eq!(told["checks"]["ranked"], true);
    assert_eq!(told["checks"]["first_test_and_cost"], true);

    // Astra's review: now only what shows its evidence; the rest once, in the room's LATER.
    let (listed, run) = bring_home(
        lab,
        kit,
        ("review-one", "review"),
        way("kill", 4, false),
        |job| worker(job, Product::Review, LISTED_REVIEW, "must-fix: one panics"),
    );
    assert_eq!(run.names(), ["MUST-FIX", "LATER", "WHERE"]);
    only(
        &listed,
        "MUST-FIX",
        "- src/parser.rs:42 an empty slice panics\n",
    );
    let first = "- NICE: Rename the helper.\n- SKIP: The old tests stay.\n";
    assert_eq!(later()[""], (1, first.as_bytes().to_vec()));
    let told = where_of(lab, listed.report);
    assert_eq!(told["reason"], "see-where");
    assert_eq!(
        told["omissions"],
        json!([
            {"name": "REVIEW", "why": "no-evidence", "text": "The naming is odd."},
            {"name": "REVIEW", "why": "kept-by-its-order"},
        ])
    );
    let (lined, run) = bring_home(
        lab,
        kit,
        ("review-two", "review"),
        way("lose", 4, false),
        |job| worker(job, Product::Review, LINED_REVIEW, "must-fix: one panics"),
    );
    assert_eq!(run.names(), ["MUST-FIX", "LATER", "WHERE"]);
    only(
        &lined,
        "MUST-FIX",
        "- reject an empty slice.\n  Evidence: parse(&[]) panics\n",
    );
    assert_eq!(where_of(lab, lined.report)["reason"], "ok");
    let both = format!("{first}- SKIP: Keep the shim.\n");
    assert_eq!(later()[""], (2, both.clone().into_bytes()));

    let (view, run) = bring_home(
        lab,
        kit,
        ("view-one", "second-view"),
        way("kill", 3, true),
        |job| worker(job, Product::Review, VIEW, "no must-fix"),
    );
    assert_eq!(run.names(), ["REVIEW", "WHERE"]);
    only(&view, "REVIEW", VIEW);
    let told = where_of(lab, view.report);
    assert_eq!(told["report_state"], "Received");
    for part in ["ideas", "architecture", "questions"] {
        assert_eq!(told["checks"][part], true, "{told}");
    }
    assert_eq!(later()[""], (2, both.into_bytes()));

    // What a fable reads stays inside its budget, and a role the launch does not list has no kind.
    for (label, role, bytes, reason) in [
        ("view-two", "second-view", vec![b'x'; 5_000], "over-limit"),
        ("stranger", "unlisted", b"x".to_vec(), "unapproved-helper"),
    ] {
        let job = lab.authorize(label, role, Product::Review, &[("brief.md", &bytes)]);
        let asked = job.asks(json!([]), json!([]));
        kit.run(lab, "stage", &stage_frame(lab, &job, asked))
            .is("refused", reason);
        assert!(!job.bundle(lab).exists());
    }
    vec![ideas, listed, lined]
}

/// A job without its marker, by another model or with a bad exit is no return: its reason is kept
/// beside the report, and the report is never acknowledged.
fn no_bad_end_is_a_return(lab: &Lab, kit: &Kit) -> Vec<(ReportItem, &'static str)> {
    let product = Product::Result;
    type Spoil = fn(&mut Worker);
    let unmarked = json!({"exit": true, "marker": false});
    let ends: [(&str, &'static str, Value, Spoil); 4] = [
        ("no-marker", "output-mismatch", unmarked.clone(), |w| {
            w.marker = None
        }),
        ("other-digest", "output-mismatch", unmarked, |w| {
            w.marker = Some("other bytes")
        }),
        (
            "other-model",
            "model-mismatch",
            json!({"exit": true, "marker": true, "digest": true, "model": false}),
            |w| w.model = "fam/beta-2".into(),
        ),
        ("bad-exit", "exit-mismatch", json!({"exit": false}), |w| {
            w.exit = 3
        }),
    ];
    let mut found = Vec::new();
    for (label, reason, checks, spoil) in ends {
        let job = lab.authorize(
            label,
            "build",
            product.clone(),
            &[("brief.md", b"Do it.\n")],
        );
        let asked = stage_frame(lab, &job, job.asks(json!([]), json!([])));
        kit.run(lab, "stage", &asked).is("done", "ok");
        let mut bad = worker(&job, product.clone(), RESULT, "built and proved");
        spoil(&mut bad);
        let item = lab.work(&job, bad);
        let run = kit.run(lab, "collect", &collect_frame(lab, &item));
        run.is("refused", reason);
        assert_eq!(run.names(), ["WHERE"]);
        let shelf = lab.shelf(&format!("{}/", item.report.to_hex()));
        assert_eq!(shelf.keys().collect::<Vec<_>>(), ["WHERE"]);
        assert_eq!(shelf["WHERE"].0, 1);
        let told = where_of(lab, item.report);
        assert_eq!(
            (&told["state"], &told["reason"], &told["checks"]),
            (&json!("refused"), &json!(reason), &checks)
        );
        assert_eq!(
            told["source"]["ticket"],
            json!(job.ticket.ticket),
            "the reason names its job"
        );
        // Its bundle is gone, but its worker has run: it is never laid again under a new start.
        fs::remove_dir_all(job.bundle(lab)).unwrap();
        kit.run(lab, "stage", &asked)
            .is("refused", "already-started");
        found.push((item, reason));
    }
    found
}

/// The kit's own reading of an end and of a helper's words, one function at a time, where the home
/// would stop most of these ends before the kit ever saw them.
const READINGS: &str = r#"
import importlib.util, json, sys
spec = importlib.util.spec_from_file_location('bundles', sys.argv[1])
kit = importlib.util.module_from_spec(spec)
spec.loader.exec_module(kit)

HASH = list(range(32))
MARKER = {'ticket': 't', 'product': 'Result', 'digest': HASH, 'reported_model': 'fam/one@r2'}


def why(state='Done', ran=1, exit=0, cause='gpu.exited', phase='Ended', drop=None, raw=None,
        pinned='fam/one', **marker):
    marker = raw or json.dumps({**MARKER, **marker}).encode()
    kept = {'RESULT': b'made', 'VERDICT': b'ok', 'COMPLETE': marker}
    kept.pop(drop, None)

    class Door:
        frame = {'place': {}}

        def call(self, place, verb, args):
            assert verb == 'gpu.output.read'
            data = kept[args['name']][args['from']:]
            assert 0 < args['len'] <= len(data)
            return {'bytes': list(data[:args['len']])}

    row = {'hash': HASH, 'declared': True, 'refused': None}
    result = {'state': state, 'order': 'o', 'outputs': [
        [1, name, {**row, 'bytes': len(data)}] for name, data in kept.items()]}
    ticket = {'ticket': 't', 'deliverable': 'RESULT', 'model': pinned}
    attempts = [[1, {'phase': phase, 'end': {'cause': cause, 'exit': exit}}]] * ran
    try:
        assert kit.handed_in(Door(), result, ticket, attempts, {})[2] == b'made'
    except kit.Unfit as unfit:
        return str(unfit)
    return 'ok'


ENDS = {
    'ok': [{}, {'reported_model': 'fam/one'}, {'pinned': 'fam/one@r2'}],
    'cancelled': [{'state': 'Cancelled'}],
    'never-ran': [{'ran': 0}],
    'exit-mismatch': [{'exit': 1}, {'exit': None}, {'cause': 'gpu.time_limit'},
                      {'phase': 'Unconfirmed'}],
    'output-mismatch': [{'cause': 'gpu.output_mismatch'}, {'state': {'GivenUp': {'why': 'w'}}}],
    'marker-missing': [{'drop': 'COMPLETE'}],
    'product-missing': [{'drop': 'RESULT'}],
    'marker-unreadable': [{'raw': b'{'}, {'raw': b'[]'}, {'raw': b'{"ticket":"t","ticket":"t"}'},
                          {'more': 1}, {'reported_model': None}],
    'marker-mismatch': [{'ticket': 'u'}, {'product': 'Review'}],
    'digest-mismatch': [{'digest': HASH[::-1]}, {'digest': HASH[1:]}],
    'model-mismatch': [{'reported_model': 'fam/two'}, {'reported_model': 'fam/one2'},
                       {'pinned': 'fam/one@r1'}],
}
for reason, ends in ENDS.items():
    for end in ends:
        assert why(**end) == reason, (reason, end, why(**end))

found, loose = kit.findings('Overall fine.\n\n**MUST-FIX:** a\n  at b.rs:7\n## Nice to have\n'
                            '1. c\n   - d\n2. e\n## Summary\nNice work.\n')
assert found == [('MUST FIX', 'a\nat b.rs:7'), ('NICE', 'c\n- d'), ('NICE', 'e')], found
assert loose == 2, loose
for words, shown in {'a/b.rs:7': True, 'Makefile is off': False, 'at 12:30': False,
                     'http://host:80': False, 'x\nEvidence: y': True, 'x\nEvidence:': False}.items():
    assert bool(kit.PLACED.search(words) or kit.EVIDENCE.search(words)) is shown, words
back = kit.Return({})
kit.review(back, None, 'All of it reads well.\n', 'must-fix: one', None)
assert back.parts[0][1] == b'unread: this review classes no finding\n'
assert back.checks == {'classed': False, 'verdict_agrees': False}
assert kit.ranked('1. a\nCost: b\n3. c\n') == [{'rank': 1, 'idea': 'a', 'cost': 'b'}]
assert kit.bound('ab', 'c') != kit.bound('a', 'bc')


class Shelf(kit.Shelf):
    def __init__(self):
        self.frame, self.made = {'source': 'r', 'room': 'm'}, {}

    def find(self, name):
        return name if name in self.made else None

    def pin(self, file, version=None):
        version = version or len(self.made[file])
        data = self.made[file][version - 1]
        return {'name': file, 'file': file, 'version': version, 'hash': kit.digest(data),
                'bytes': len(data)}

    def read(self, pin):
        return self.made[pin['file']][pin['version'] - 1]

    def write(self, name, data, media, operation, file=None):
        self.made.setdefault(name, []).append(data)
        return self.pin(name)


back = kit.Return({})
back.add('RESULT', b'made')
where = {'reason': 'ok', 'source': {'product': {'output': 'RESULT', 'hash': kit.digest(b'made')}}}
for state, reason in {'Unread': 'ok', 'Received': 'ok', 'Acked': 'see-where'}.items():
    outcome, _ = kit.settle(Shelf(), where, back, state)
    assert (outcome['report_state'], outcome['reason']) == (state, reason)
print('ok')
"#;

fn the_kit_reads_every_end_itself() {
    let out = Command::new("/usr/bin/python3")
        .args(["-I", "-B", "-c", READINGS])
        .arg(repo().join("tools/house/kit/bundles.py"))
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&out.stderr);
    assert_eq!((&out.stdout[..], &errors[..]), (&b"ok\n"[..], ""));
}

#[test]
fn kit_piece() {
    the_kit_reads_every_end_itself();
    let mut lab = Lab::new(600);
    let kit = Kit::new(&lab);
    let job = stage_the_build(&lab, &kit);
    let build = bring_the_build_home(&mut lab, &kit, &job);
    let returns = every_other_return_has_its_shape(&lab, &kit);
    let bad = no_bad_end_is_a_return(&lab, &kit);

    // The lead takes every other report into one turn. When the kit looks again, newer reports
    // have filled the first page: each older one is still found, and acknowledged from there.
    lab.take_reports("the other reports");
    let cancelled = lab.publish_cancelled(KIT_PAGE + 1);
    let asked = cancelled[0].asks(json!([]), json!([]));
    kit.run(&lab, "stage", &stage_frame(&lab, &cancelled[0], asked))
        .is("refused", "order-over");
    let (uploads, acks) = (kit.count("artifacts.upload"), kit.count("gpu.report.ack"));
    for (count, item) in returns.iter().enumerate() {
        assert_eq!(
            lab.state_of(item.report),
            ReportState::Received(item.report)
        );
        if count == 0 {
            // The acknowledgement lands and its answer is lost: the next run finds it, and asks
            // for no second one.
            kit.set_trap(0, "lose");
            kit.run(&lab, "collect", &collect_frame(&lab, item))
                .is("unknown", "door-unanswered");
        }
        let run = kit.run(&lab, "collect", &collect_frame(&lab, item));
        assert_eq!(run.reply["state"], "done", "{}", run.raw);
        assert_eq!(lab.state_of(item.report), ReportState::Acked(item.report));
        assert_eq!(kit.count("gpu.report.ack"), acks + count + 1);
    }
    for (item, reason) in &bad {
        kit.run(&lab, "collect", &collect_frame(&lab, item))
            .is("refused", reason);
        assert_eq!(
            lab.state_of(item.report),
            ReportState::Received(item.report)
        );
    }
    kit.run(&lab, "collect", &collect_frame(&lab, &build))
        .is("done", "see-where");
    let mut unknown = collect_frame(&lab, &build);
    unknown["source"] = json!(test_id("a report nobody published"));
    kit.run(&lab, "collect", &unknown)
        .is("refused", "no-such-report");
    assert_eq!(
        kit.count("artifacts.upload"),
        uploads,
        "each return went home once"
    );
    assert_eq!(kit.count("gpu.report.ack"), acks + returns.len());

    // A member of the lead's room reads none of it: its place is the lead's alone.
    let all = ListAsked {
        after: None,
        count: 1_024,
    };
    let word =
        lab.other
            .cli_refusal_word(&lab.seats_sock, lab.private, "artifacts.list", &all, None);
    assert!(word.starts_with("grant."), "{word}");
    // Reads, the private uploads and the one ack are all the piece ever asked of the home: no job
    // was authorised, placed or cancelled by it, whatever a handoff proposed.
    let asked: BTreeSet<String> = kit.verbs().into_iter().collect();
    let allowed = [
        "artifacts.list",
        "artifacts.read",
        "artifacts.upload",
        "artifacts.versions",
        "gpu.order.bound",
        "gpu.order.for_ticket",
        "gpu.output.read",
        "gpu.report.ack",
        "gpu.report.page",
        "gpu.result.read",
        "scope.read_rooms",
    ];
    assert_eq!(
        asked.iter().map(String::as_str).collect::<Vec<_>>(),
        allowed
    );
    assert!(!kit.decoys.join("ran").exists(), "another program ran");
}
