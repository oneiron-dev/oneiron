//! One turn of Oneiron's own harness, end to end, beside the same work done through the installed kit: from a due wake
//! of a made resident, inside another lead's approved order, through the asks of its model and the steps of code mode
//! between them, to its verified end and that lead's one return. Then what a stop, a lost clock and a lost host leave
//! of such a turn, how one goes on after a check that failed, and which of its troubles its clock outlives.
//!
//! What runs is what is installed: `oneiron make`, `oneiron install`, `oneiron job authorize`, `oneiron hook start`,
//! `oneiron call` and `oneiron host clock PROFILE`, against the served door. Three things stand in: the far side of the
//! model's wire (a loopback service that answers each ask by the phase the ask names), the attached harness (a script
//! that makes the calls its model would) and this machine's systemd (the order's pinned entry is started as a process
//! group of its own). The serving host is this program started again, so that it can be lost as a process is.

#[path = "../src/inference.rs"]
mod inference;
#[allow(dead_code)]
#[path = "../src/native/mod.rs"]
mod native;

use core_gate::core_body::part_b::secret;
use core_gate::core_body::part_b::vault::{ReceiptsOrder, ReceiptsPage, ReceiptsRecordAsk};
use core_gate::types::ReceiptEnd;
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder, powers, roles};
use core_pack_api::decls::people::PersonId;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::{SettingPlace, Value as Setting};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Moment, Place};
use host_home::linked;
use host_job_unit::{Backend, Cause, End as UnitEnd, Error as UnitError, Observation, Plan};
use host_node::detached::{Dispatch, Product};
use host_node::door::{self, OwnKey};
use host_node::hook;
use host_node::native_job;
use host_node::outside::local_scope::{LocalScope, UNIT, UnitSpec};
use host_node::program::Units;
use pack_agent_definitions::forms::{
    AdmitArgs, Admitted, Bound, Definition, DialValue, SaveArgs, Saved,
};
use pack_agent_definitions::{DEFAULT_SEAT, powers as adef_powers, verbs as adef};
use pack_budget_presets::policy;
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{keys as gpu_keys, verbs as gpu};
use pack_model_routing::forms::{
    CacheWindows, CallKind, Locality, LoginHandle, Model, ModelAbility, OfferRow, PaidBy, Provider,
    RowsChanged,
};
use pack_model_routing::{keys as model_keys, verbs as model};
use pack_model_wire::Wire;
use pack_notes::{forms as note_forms, verbs as notes};
use pack_program::{forms as program_forms, verbs as program};
use pack_talk::forms::{End, ReadRoomArgs, RoomPage, TurnMark, TurnSeen};
use pack_talk::verbs as talk;
use pack_tasks::{forms as task_forms, verbs as tasks};
#[cfg(target_os = "linux")]
use proofs_host::native::StandInDoor;
#[cfg(target_os = "linux")]
use proofs_host::program::with;
use proofs_outside_service::{Answer, Mode, Route, Seen, Service};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tempfile::TempDir;

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
/// Set for this program when it is started again as a lab's serving host: the lab's folder.
const SERVES: &str = "NATIVE_PAIR_SERVES";
/// The most any one thing here is waited for, and the longest a turn, its order and its unit may take: this machine
/// builds other trees beside it.
const WAIT: Duration = Duration::from_secs(900);
/// What the Owner lets the units of one lab take, in seconds: eight of the longest.
const COMPUTE: u64 = 8 * WAIT.as_secs();
const LOOK: Duration = Duration::from_millis(50);
/// Between two looks through the door while a turn runs, for the host does one act at a time; and how long nothing
/// must happen where nothing may.
const CALM: Duration = Duration::from_secs(2);
/// How often each of this machine's two loops looks after its orders, the one between two looks of the other: a look is
/// a dozen durable writes of the host's, and with both at every turn of its own work it would hardly get to its door on
/// a slow disk. Where nobody says else it is every 30 seconds.
const PASS: Duration = Duration::from_secs(8);
const KEY: &str = "made-up-login-9d41c7";
const MODEL: &str = "fam/alpha-1";
const REASON: &str = "the next wake's reason: check the ledger";

/// The fixture: two files, one of them the builder's to change.
const FILE: &str = "src/pears.txt";
const BEFORE: &str = "pears are blue";
const AFTER: &str = "pears are green";
const COMMAND: &str = "sh check.sh";
const EXPECT: &str = "pears ok";
const CHECK: &str = "#!/bin/sh\ngrep -qx 'pears are green' src/pears.txt && echo 'pears ok'\n";
const BRANCH: &str = "row";
const ROUTE: &str = "builder";

/// What a builder says of its work, attached or native.
const PLAN: &str = "Change the one word the check looks for.";
const RESULT: &str = "The pears are green and the check says so.";
const LAST: &str = "Done: the pears are green.";
const ASIDE: &str = "The other file stays as it is.";

/// The order's unit: it waits for what the turn hands over and puts it down as the order's product.
const ENTRY: &str = "#!/bin/sh\nwhile [ ! -d handed ]; do sleep 0.05; done\ncp handed/* .\n";

/// The asks of a clean turn.
const CLEAN: [&str; 6] = ["claim", "plan", "edit", "check", "hand_in", "end"];

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.native_pair"), &[label.as_bytes()])
}

fn since_epoch(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).unwrap().as_millis() as u64
}

fn now_ms() -> u64 {
    since_epoch(SystemTime::now())
}

fn locked<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

fn until_seen(every: Duration, what: &str, mut done: impl FnMut() -> bool) {
    let began = Instant::now();
    while !done() {
        assert!(began.elapsed() < WAIT, "timed out waiting for {what}");
        thread::sleep(every);
    }
}

fn until(what: &str, done: impl FnMut() -> bool) {
    until_seen(LOOK, what, done);
}

fn folder(at: &Path) -> PathBuf {
    fs::create_dir_all(at).unwrap();
    fs::set_permissions(at, fs::Permissions::from_mode(0o700)).unwrap();
    at.to_path_buf()
}

fn written(at: &Path, words: &str, mode: u32) -> PathBuf {
    fs::write(at, words).unwrap();
    fs::set_permissions(at, fs::Permissions::from_mode(mode)).unwrap();
    at.to_path_buf()
}

fn protected(at: &Path, words: &Value) -> PathBuf {
    written(at, &words.to_string(), 0o600)
}

fn id_of(value: &Value) -> Id {
    Id::from_stored(&hex::decode_vec(value.as_str().unwrap()).unwrap()).unwrap()
}

fn text(words: impl Into<String>) -> Setting {
    Setting::Text(words.into())
}

fn map<const N: usize>(fields: [(&str, Setting); N]) -> Setting {
    Setting::Map(fields.map(|(name, value)| (name.to_string(), value)).into())
}

/// Git as anybody's hand would use it, with one author and one time, so that fresh copies are the same commit.
fn git(at: &Path, args: &[&str]) -> String {
    let settings = [
        "user.name=F",
        "user.email=f@example.invalid",
        "commit.gpgsign=false",
    ];
    let out = Command::new("git")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_AUTHOR_DATE", "2026-01-02T03:04:05Z")
        .env("GIT_COMMITTER_DATE", "2026-01-02T03:04:05Z")
        .current_dir(at)
        .args(settings.iter().flat_map(|setting| ["-c", setting]))
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim_end().to_owned()
}

/// A fresh copy of the fixture: a worktree on a branch of its own, and its base.
fn fresh_copy(root: &Path) -> (PathBuf, String) {
    let main = root.join("main");
    fs::create_dir_all(main.join("src")).unwrap();
    fs::write(main.join(FILE), format!("{BEFORE}\n")).unwrap();
    fs::write(main.join("check.sh"), CHECK).unwrap();
    git(&main, &["init", "-q", "-b", "main"]);
    git(&main, &["add", "."]);
    git(&main, &["commit", "-q", "-m", "base"]);
    let base = git(&main, &["rev-parse", "HEAD"]);
    let work = root.join("work");
    let at = work.to_str().unwrap();
    git(&main, &["worktree", "add", "-qb", BRANCH, at]);
    (work, base)
}

const ASKS: &str = "/team/v1/chat/completions";

/// The far side of the model's wire: it answers the phase an ask names. The service keeps every ask as it came.
#[derive(Default)]
struct Script {
    service: OnceLock<Weak<Service>>,
    /// What it says before the phase's own answer, by phase.
    first: Mutex<BTreeMap<String, String>>,
    /// The phase after whose answer the next ask gets none: its connection is held until its client lets it go.
    silent_after: Mutex<Option<String>>,
}

fn answer_of(phase: &str) -> Value {
    match phase {
        "claim" => json!({"op": "claim"}),
        "plan" => json!({"op": "plan", "text": PLAN}),
        "edit" => json!({"op": "edit", "before": BEFORE, "after": AFTER}),
        "check" => json!({"op": "check"}),
        "hand_in" => json!({"op": "hand_in", "text": RESULT}),
        "end" => json!({"op": "end", "text": LAST}),
        other => panic!("no such phase: {other}"),
    }
}

/// The phase an ask names in its last words.
fn phase_of(ask: &Seen) -> String {
    let ask: Value = serde_json::from_slice(&ask.body).unwrap();
    let words = ask["messages"].to_string();
    let (_, phase) = words
        .rsplit_once("THE PHASE NOW: ")
        .expect("an ask names its phase");
    phase.split('.').next().unwrap().to_string()
}

/// `said` as the wire streams it: in two pieces, with the reason it ended and what it took.
fn streamed(said: &str) -> Answer {
    let (head, tail) = said.split_at(said.len() / 2);
    let events = [
        json!({"choices": [{"delta": {"content": head}}]}),
        json!({"choices": [{"delta": {"content": tail}}]}),
        json!({"choices": [{"delta": {}, "finish_reason": "stop"}]}),
        json!({"choices": [], "usage": {"prompt_tokens": 11, "completion_tokens": 5}}),
    ];
    let mut body: String = events.map(|event| format!("data: {event}\n\n")).concat();
    body.push_str("data: [DONE]\n\n");
    let head = [
        "HTTP/1.1 200 OK",
        "Content-Type: text/event-stream",
        "Connection: close",
        &format!("Content-Length: {}", body.len()),
    ];
    Answer::as_written(format!("{}\r\n\r\n{body}", head.join("\r\n")))
}

struct Far {
    service: Arc<Service>,
    script: Arc<Script>,
}

impl Far {
    fn start() -> Self {
        let script = Arc::new(Script::default());
        let told = script.clone();
        let route = Route::new("POST", ASKS, move |ask| {
            let phase = phase_of(ask);
            let silent = locked(&told.silent_after).take_if(|after| *after == phase);
            if silent.is_some()
                && let Some(service) = told.service.get().and_then(Weak::upgrade)
            {
                service.set_for_next(Mode::NeverAnswer);
            }
            let first = locked(&told.first).remove(&phase);
            streamed(&first.unwrap_or_else(|| answer_of(&phase).to_string()))
        });
        let service = Arc::new(Service::start(vec![route]));
        script.service.set(Arc::downgrade(&service)).unwrap();
        Self { service, script }
    }

    /// The phases asked for so far, held asks among them, each asked under the route's own login.
    fn phases(&self) -> Vec<String> {
        let seen = self.service.seen();
        seen.iter()
            .filter(|ask| ask.path == ASKS)
            .map(|ask| {
                let login = format!("Bearer {KEY}");
                assert_eq!(ask.header("authorization"), Some(login.as_str()));
                phase_of(ask)
            })
            .collect()
    }

    fn silent_after(&self, phase: &str) {
        *locked(&self.script.silent_after) = Some(phase.to_string());
    }

    /// Waits until the client of the held ask let its connection go: the service serves one connection at a time, so
    /// this one is answered only then.
    fn let_go(&self) {
        let mut line = TcpStream::connect(self.service.address()).unwrap();
        line.set_read_timeout(Some(WAIT)).unwrap();
        line.write_all(b"GET /next HTTP/1.1\r\nHost: here\r\n\r\n")
            .unwrap();
        let mut told = String::new();
        line.read_to_string(&mut told)
            .expect("the held ask's connection is let go");
        assert!(told.starts_with("HTTP/1.1 404"), "{told}");
    }
}

/// This machine's systemd, stood in for: each unit is the order's own pinned entry, in the unit's folder and in a process
/// group of its own, and what is known of it lies on the disk. So a unit outlives the host that started it, and the
/// next host finds it. The host's scope, journal, metering and settlement are the real ones.
struct Stand {
    units: PathBuf,
}

impl Stand {
    fn at(&self, plan: &Plan) -> PathBuf {
        self.units.join(plan.request.key.to_hex())
    }

    fn end_group(unit: &Path) {
        if let Ok(group) = fs::read_to_string(unit.join("group")) {
            let _ = Command::new("kill")
                .args(["-KILL", "--", &format!("-{group}")])
                .stderr(Stdio::null())
                .status();
        }
    }
}

impl Backend for Stand {
    fn isolate(&self, _: &Plan) -> Result<(), UnitError> {
        Ok(())
    }

    fn arm(&self, _: &Plan, _: &Path) -> Result<(), UnitError> {
        Ok(())
    }

    fn exec(&self, plan: &Plan) -> Result<(), UnitError> {
        let unit = folder(&self.at(plan));
        let entry = plan.request.mirror.join(&plan.request.entry);
        // Its end is written whole or not at all, by the group itself: whichever host is there reads it.
        let child = Command::new("/bin/sh")
            .args([
                "-c",
                r#"sh "$1"; echo $? > "$2/.end"; mv "$2/.end" "$2/exited""#,
            ])
            .arg("unit")
            .args([&entry, &unit])
            .current_dir(&plan.request.scratch)
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| UnitError::Io)?;
        fs::write(unit.join("group"), child.id().to_string()).map_err(|_| UnitError::Io)
    }

    fn observe(&self, plan: &Plan) -> Result<Observation, UnitError> {
        let unit = self.at(plan);
        let ended = [("exited", Cause::Exited), ("stopped", Cause::Stopped)];
        let Some((file, cause)) = ended
            .into_iter()
            .map(|(name, cause)| (unit.join(name), cause))
            .find(|(file, _)| file.exists())
        else {
            return Ok(Observation::Live);
        };
        let at = fs::metadata(&file)
            .and_then(|kept| kept.modified())
            .map_err(|_| UnitError::Io)?;
        let empty = Moment(since_epoch(at).max(plan.start.0 + 1));
        let key = plan.request.key;
        Ok(Observation::Empty(UnitEnd {
            key,
            unit: plan.unit.clone(),
            cause,
            exit: fs::read_to_string(&file)
                .ok()
                .and_then(|code| code.trim().parse().ok()),
            start: plan.start,
            empty,
            release: Id::of(
                Purpose::new("test.native_pair.release"),
                &[key.as_bytes(), &empty.0.to_be_bytes()],
            ),
        }))
    }

    fn stop(&self, plan: &Plan) -> Result<(), UnitError> {
        let unit = self.at(plan);
        if !unit.join("exited").exists() && !unit.join("stopped").exists() {
            Self::end_group(&unit);
            fs::write(unit.join("stopped"), "").map_err(|_| UnitError::Io)?;
        }
        Ok(())
    }

    fn kill(&self, plan: &Plan) -> Result<(), UnitError> {
        self.stop(plan)
    }
}

/// The serving host as `oneiron run ... --local-scope FILE` opens it, with the stand-in for systemd: until the Owner's
/// `stop`, or until its process is lost.
fn serve(root: &Path) {
    let at = |name: &str| root.join(name).to_str().unwrap().to_string();
    let units = Units {
        backend: Arc::new(Stand {
            units: root.join("units"),
        }),
        sandbox: PROGRAM.into(),
    };
    let ended = host_node::program::serve_with_units(
        "oneiron",
        linked::linked,
        inference::configure_ports,
        native::ports::quote,
        units,
        [&at("data"), &at("keys")],
        &[
            "--seats",
            &at("seats"),
            "--local-scope",
            &at("native/scope.json"),
        ],
    );
    eprintln!("the serving host ended: {ended:?}");
}

struct Seat {
    person: Id,
    folder: PathBuf,
    key: OwnKey,
}

/// How often each person's calls of each verb were applied, as the vault's receipts tell.
type Applied = BTreeMap<(Name, Id), usize>;

/// What a step of a turn meets at the door in place of its answer.
#[cfg(target_os = "linux")]
enum Trouble {
    /// The serving host, this process, is lost before it hears of the step.
    HostLost(u32),
    /// The vault refuses it.
    Refused,
    /// The vault does it, and the answer is lost.
    AnswerLost,
}

/// The one step that meets trouble next, by a part of its name.
#[cfg(target_os = "linux")]
type Next = Arc<Mutex<Option<(&'static str, Trouble)>>>;

/// Three worlds of one vault: the ordering lead's, where the tasks, the routes and the orders are, the resident's own,
/// and the attached builder's.
struct Lab {
    far: Far,
    host: Option<Child>,
    owner_door: PathBuf,
    seats_door: PathBuf,
    vault: Id,
    machine: Id,
    owner: Id,
    /// The ordering lead's place and room, and the resident's.
    orders: Place,
    orders_room: Id,
    own: Place,
    own_room: Id,
    compute: LineId,
    credit: LineId,
    lead: Seat,
    lead_grant: Id,
    carrier: Seat,
    builder: Seat,
    helper: Seat,
    resident: Value,
    /// The Owner's word that stands on the wakes of the two places, as an order made now pins it.
    stops: BTreeMap<Place, Id>,
    root: TempDir,
}

impl Drop for Lab {
    fn drop(&mut self) {
        self.stop_host();
        for unit in fs::read_dir(self.path("units"))
            .into_iter()
            .flatten()
            .flatten()
        {
            if !unit.path().join("exited").exists() {
                Stand::end_group(&unit.path());
            }
        }
        if thread::panicking() {
            for log in ["host.log", "harness.log"] {
                let said = fs::read_to_string(self.path(log)).unwrap_or_default();
                let from = said.lines().count().saturating_sub(60);
                let last: Vec<&str> = said.lines().skip(from).collect();
                eprintln!("the end of {log}:\n{}", last.join("\n"));
            }
        }
    }
}

impl Lab {
    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn door_opens(owner: &Path, seats: &Path) {
        until("the door", || {
            UnixStream::connect(owner).is_ok() && UnixStream::connect(seats).is_ok()
        });
    }

    /// The Owner's `stop`, for a host that is up.
    fn stop_host(&mut self) {
        let Some(mut host) = self.host.take() else {
            return;
        };
        let _ = door::ask(&self.owner_door, "stop", &json!({}));
        let began = Instant::now();
        while matches!(host.try_wait(), Ok(None)) {
            if began.elapsed() > WAIT {
                let _ = host.kill();
            }
            thread::sleep(LOOK);
        }
    }

    /// The serving host's process is lost: nothing of it is put away.
    fn lose_host(&mut self) {
        let mut host = self.host.take().expect("the host is up");
        host.kill().unwrap();
        host.wait().unwrap();
    }

    /// The serving host in a process of its own, with a log of its own for what it says.
    fn serve(&mut self) {
        let log = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.path("host.log"))
            .unwrap();
        let host = Command::new(std::env::current_exe().unwrap())
            .args(["native_pair", "--exact", "--nocapture", "--test-threads=1"])
            .env(SERVES, self.root.path())
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap();
        self.host = Some(host);
        Self::door_opens(&self.owner_door, &self.seats_door);
    }

    /// A way of its own to the seats' side of the door, for the lab and each clock from here on: what is asked of it is
    /// asked of the vault, but for the step that is `next` to meet trouble.
    #[cfg(target_os = "linux")]
    fn led_through(&mut self, next: &Next) -> StandInDoor {
        let (vault, next) = (self.seats_door.clone(), next.clone());
        let way = StandInDoor::new(move |method, params| {
            let told = |params: &Value| door::ask(&vault, method, params).unwrap_or(Value::Null);
            let name = params["call"].as_str().unwrap_or("");
            let step = method == "call" && name.starts_with("native/");
            let met = locked(&next).take_if(|(of, _)| step && name.contains(*of));
            match met {
                None => told(params),
                Some((_, Trouble::HostLost(host))) => {
                    let lost = Command::new("kill")
                        .args(["-KILL", &host.to_string()])
                        .status();
                    assert!(lost.unwrap().success());
                    Value::Null
                }
                // Its arguments do not read: the vault's own refusal.
                Some((_, Trouble::Refused)) => told(&with(params, json!({"args_raw": "00"}))),
                Some((_, Trouble::AnswerLost)) => {
                    told(params);
                    Value::Null
                }
            }
        });
        self.seats_door = way.door.clone();
        way
    }

    /// What the Owner's door tells of a call of his; one that waits on his yes gets it.
    fn owner_reply(owner_door: &Path, mut params: Value) -> Value {
        params["call"] = json!(door::fresh_name());
        let verb = params["verb"].clone();
        let own = |verb: &str, args: Value| {
            let asked = json!({
                "verb": verb, "args": args, "place": null, "call": door::fresh_name(),
            });
            door::ask(owner_door, "call", &asked).unwrap()
        };
        let began = Instant::now();
        let mut reply = door::ask(owner_door, "call", &params).unwrap();
        while reply["result"]["answer"] == "held" {
            assert!(began.elapsed() < WAIT, "{verb} waits: {reply}");
            let asks = own("checkin.open_asks", Value::Null);
            for ask in asks["result"]["output"].as_array().into_iter().flatten() {
                let yes = json!({
                    "ask": ask["ask"], "effect": ask["effect"], "reply": "ApproveOnce",
                    "proof": "ConfirmByHand",
                });
                own("checkin.answer", yes);
            }
            thread::sleep(LOOK);
            reply = door::ask(owner_door, "call", &params).unwrap();
        }
        reply
    }

    fn owner_result(owner_door: &Path, params: Value) -> Value {
        let mut reply = Self::owner_reply(owner_door, params.clone());
        assert_eq!(reply["result"]["answer"], "done", "{params}: {reply}");
        reply["result"].take()
    }

    fn owner(&self, place: Option<Place>, verb: &str, args: Value) -> Value {
        let asked = json!({"verb": verb, "args": args, "place": place});
        Self::owner_result(&self.owner_door, asked)["output"].take()
    }

    fn owner_raw<A: Serialize, O: DeserializeOwned>(
        &self,
        place: Option<Place>,
        verb: &Name,
        args: &A,
    ) -> O {
        let args = hex::encode(&postcard::to_allocvec(args).unwrap());
        let asked = json!({"verb": verb, "args_raw": args, "place": place});
        let result = Self::owner_result(&self.owner_door, asked);
        let output = hex::decode_vec(result["output_raw"].as_str().unwrap()).unwrap();
        postcard::from_bytes(&output).unwrap()
    }

    fn seat_result(&self, seat: &Seat, params: &Value) -> Value {
        let (mut reply, _) =
            door::call_as(&self.seats_door, &seat.key, &params.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{params}: {reply}");
        reply["result"].take()
    }

    fn seat_json(&self, seat: &Seat, place: Place, verb: &str, args: Value) -> Value {
        let params = json!({"verb": verb, "args": args, "place": place});
        self.seat_result(seat, &params)["output"].take()
    }

    fn seat_bytes<A: Serialize>(
        &self,
        seat: &Seat,
        place: Place,
        verb: &Name,
        args: &A,
    ) -> Vec<u8> {
        let args = hex::encode(&postcard::to_allocvec(args).unwrap());
        let params = json!({"verb": verb, "args_raw": args, "place": place});
        let result = self.seat_result(seat, &params);
        hex::decode_vec(result["output_raw"].as_str().unwrap()).unwrap()
    }

    fn seat<A: Serialize, O: DeserializeOwned>(
        &self,
        seat: &Seat,
        place: Place,
        verb: &Name,
        args: &A,
    ) -> O {
        postcard::from_bytes(&self.seat_bytes(seat, place, verb, args)).unwrap()
    }

    fn set(&self, key: &Name, at: SettingPlace, value: Setting) {
        let args = json!({"key": key, "place": at, "value": value});
        self.owner(None, "setting.set", args);
    }

    fn give(&self, holder: Value, place: Place, names: &[Name], lines: Value) -> Id {
        let args = json!({
            "holder": holder, "powers": names, "role": null, "reach": {"At": place},
            "kind": "Ordinary", "line_maxima": lines, "widens": null,
        });
        let asked = json!({"verb": "grant.give", "args": args, "place": null});
        let given = Self::owner_result(&self.owner_door, asked);
        let changed = given["receipt"]["changed"].as_array().unwrap();
        let row = changed
            .iter()
            .find(|row| row["table"] == "grant.grant")
            .unwrap();
        Id::from_stored(&serde_json::from_value::<Vec<u8>>(row["key"].clone()).unwrap()).unwrap()
    }

    fn note(&self, place: Place, title: &str, tag: &str) -> Id {
        let args = json!(note_forms::CreateArgs {
            kind: "observation".into(),
            title: title.into(),
            text: title.into(),
            tags: vec![tag.into()],
            about: vec![],
            overrides: Default::default(),
            source: Source::UserStated,
            written_from: vec![],
            origin: None,
        });
        id_of(&self.owner(Some(place), "notes.create", args)["note"])
    }

    /// The Owner lets the wakes of `place` go on. Each such word is a new one: an order made before it is stopped.
    fn resume(&mut self, place: Place) {
        let word = self.note(place, "resumed", "wake-pause");
        self.stops.insert(place, word);
    }

    fn pause(&self, place: Place) {
        self.note(place, "paused", "wake-pause");
    }

    /// A key of its own for `person`, on this machine.
    fn enrol(&self, name: &str, person: Id, place: Place) -> Seat {
        let named = json!({"agent": person, "machine": self.machine, "moved_from": null});
        self.owner(Some(place), "machine.name_agent", named);
        let folder = self.path(name);
        let key = OwnKey::make(&folder).unwrap();
        let vault = serde_json::from_value(json!(self.vault)).unwrap();
        let enrolled = json!(key.enrol_args(vault, PersonId(person)));
        self.owner(Some(place), "people.enrol_key", enrolled);
        Seat {
            person,
            folder,
            key,
        }
    }

    /// The record a clock reads its two seats from.
    fn record(&self, seat: &Seat, company: &str, place: Place, room: Id) {
        let words = format!(
            "company={company}\nperson={}\nroom={}\nplace={}\nkey={}\n",
            seat.person.to_hex(),
            room.to_hex(),
            json!(place),
            json!(seat.key.public()),
        );
        written(&seat.folder.with_added_extension("made"), &words, 0o600);
    }

    /// An agent let in as any other seat is, in `room`, with its record.
    fn let_in(&self, role: &str, company: &str, place: Place, room: Id) -> Seat {
        let asked = json!({
            "kind": "Agent", "label": role, "lasts": 86_400_000, "by_link": false,
            "asks_account": false,
        });
        let invited = self.owner(Some(place), "people.invite", asked);
        let person = id_of(&invited["person"]);
        let accepted = json!({"invitation": invited["invitation"]});
        self.owner(Some(place), "people.accept", accepted);
        self.join(place, room, person);
        let seat = self.enrol(&format!("{role}-{company}"), person, place);
        self.record(&seat, company, place, room);
        seat
    }

    fn join(&self, place: Place, room: Id, person: Id) {
        let args = json!({"room": room, "who": person, "history": "Full", "role": null});
        self.owner(Some(place), "scope.add_to_room", args);
    }

    /// A room at `place`, where notes of these kinds may be kept.
    fn room(&self, place: Place, kinds: &[&str]) -> Id {
        let room = id_of(&self.owner(Some(place), "scope.make_room", Value::Null));
        for kind in kinds {
            let args = json!({
                "kind": kind, "name": kind, "level": "vault", "extraction": "allowed",
                "retention": "durable", "archive_after_days": null,
            });
            self.owner(Some(place), "notes.kind.register", args);
        }
        room
    }

    fn line(&self, class: UnitClass, unit: &str, cap: i64) -> LineId {
        let spec = LineSpec {
            payer: self.owner,
            unit: Unit {
                class,
                name: Name::parse(unit).unwrap(),
            },
            place: self.orders,
            issuer: None,
        };
        let line: LineId =
            serde_json::from_value(self.owner(None, "line.open", json!(spec))).unwrap();
        let at = SettingPlace::Item(line.0);
        self.set(&Name::new("line.cap"), at, Setting::Int(cap));
        line
    }

    fn limit(&self, provider: &str, class: policy::Class, unit: &str, cap: u64) -> policy::Limit {
        policy::Limit {
            scope: policy::Scope {
                line: policy::LineKey {
                    provider: provider.into(),
                    payer: self.owner,
                    class,
                    unit: Name::parse(unit).unwrap(),
                },
                place: self.orders,
                account: None,
                person: None,
                tree: None,
                project: None,
                purpose: None,
            },
            aliases: vec![],
            owner: self.owner,
            kind: policy::Kind::Authority,
            from: Moment(0),
            until: Moment(u64::MAX / 2),
            zone: "UTC".into(),
            windows: vec![],
            cap,
            max_price: None,
            slots: None,
            permission: id("limit"),
        }
    }

    fn new(board: bool) -> Self {
        let root = tempfile::Builder::new()
            .prefix("native-pair-")
            .tempdir_in("/tmp")
            .unwrap();
        for name in [
            "", "data", "keys", "home", "native", "new-own", "mirror", "state", "scratch", "units",
        ] {
            folder(&root.path().join(name));
        }
        let (data, keys) = (root.path().join("data"), root.path().join("keys"));
        let (owner_door, seats_door) = (door::door_in(&keys), root.path().join("seats"));
        let installed = |args: &[&str]| {
            let out = Command::new(PROGRAM)
                .env(door::DOOR_VAR, &owner_door)
                .args(args)
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&out.stderr).into_owned();
            assert!(out.status.success(), "oneiron {args:?}: {said}");
        };
        let at = [&data, &keys, &seats_door].map(|path| path.to_str().unwrap());
        installed(&["make", at[0], at[1], "--first-person", "Vera"]);
        let host = Command::new(PROGRAM)
            .args(["run", at[0], at[1], "--seats", at[2]])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(fs::File::create(root.path().join("host.log")).unwrap())
            .spawn()
            .unwrap();
        Self::door_opens(&owner_door, &seats_door);
        let packs =
            "talk notes tasks model wire_chat budget linux-scope gpu agentdef program codemode";
        for pack in packs.split(' ').chain(board.then_some("board")) {
            installed(&["install", pack]);
        }
        let status = door::ask(&owner_door, "status", &json!({})).unwrap()["result"].take();
        let mirror = root.path().join("mirror");
        fs::create_dir_all(mirror.join("bin")).unwrap();
        fs::create_dir_all(mirror.join("data")).unwrap();
        fs::write(mirror.join("bin/worker"), ENTRY).unwrap();
        fs::write(mirror.join("data/in.txt"), "the order's one input\n").unwrap();
        let nobody = id("nobody yet");
        let [lead, carrier, builder, helper] = ["a", "b", "c", "d"].map(|name| {
            let folder = root.path().join("unmade").join(name);
            Seat {
                person: nobody,
                key: OwnKey::make(&folder).unwrap(),
                folder,
            }
        });
        let mut lab = Self {
            far: Far::start(),
            host: Some(host),
            owner_door,
            seats_door,
            vault: id_of(&status["vault"]),
            machine: id_of(&status["machine"]),
            owner: id_of(&status["first_person"]),
            orders: Place::whole_world(id("orders")),
            orders_room: nobody,
            own: Place::whole_world(id("own")),
            own_room: nobody,
            compute: LineId(nobody),
            credit: LineId(nobody),
            lead,
            lead_grant: nobody,
            carrier,
            builder,
            helper,
            resident: Value::Null,
            stops: BTreeMap::new(),
            root,
        };
        lab.settle();
        if board {
            // No start here is to stop at a deadline, however loaded this machine is.
            use pack_context_board::keys::{START_DEADLINE_MS, START_RANK_MS};
            for limit in [START_DEADLINE_MS, START_RANK_MS] {
                lab.set(&limit, SettingPlace::Vault, Setting::Int(60_000));
            }
        }
        lab.stop_host();
        protected(&lab.path("native/scope.json"), &json!(lab.scope()));
        lab.serve();
        lab
    }

    /// Rooms, seats, routes, limits and leave, all by the Owner's own calls.
    fn settle(&mut self) {
        let mode = json!({"Put": {
            "id": id("mode"), "about": {"Class": "checkin.class.reversible_work"}, "at": "Vault",
            "whom": "Everyone", "mode": "NeverAsk", "author": {"PolicyHolder": self.owner},
        }});
        self.owner(None, "checkin.write_mode_row", mode);
        self.orders_room = self.room(self.orders, &["plan"]);
        self.own_room = self.room(self.own, &["plan", "result"]);
        self.lead = self.let_in("lead", "pine", self.orders, self.orders_room);
        self.carrier = self.let_in("carrier", "pine", self.orders, self.orders_room);
        self.helper = self.let_in("carrier", "cedar", self.own, self.own_room);
        self.compute = self.line(UnitClass::ComputeSeconds, "second", COMPUTE as i64);
        self.credit = self.line(UnitClass::Credit, "plan.ask", 64);
        self.routes();
        self.leave();
        self.make_resident();
        self.clock_world(self.own);
        let handler = map([
            ("via", text("ticket")),
            ("accepts", Setting::List(vec![text("job")])),
        ]);
        let carry = map([
            ("room", text(self.orders_room.to_hex())),
            ("lead", text(self.lead.person.to_hex())),
            ("handlers", map([("job", handler)])),
        ]);
        let from = format!("{}:*:*:*", self.orders.world.to_hex());
        let rule = map([(from.as_str(), carry)]);
        self.set(&Name::new("talk.carry"), SettingPlace::Vault, rule);
        self.resume(self.orders);
        self.resume(self.own);
    }

    /// The Owner's limits for automatic wakes: for `place`, and from here on for no other.
    fn clock_world(&self, place: Place) {
        let limits = map([
            ("gap_s", Setting::Int(1)),
            ("per_hour", Setting::Int(16)),
            ("deadline_s", Setting::Int(WAIT.as_secs() as i64)),
        ]);
        let worlds = map([(place.world.to_hex().as_str(), limits)]);
        self.set(&Name::new("talk.wake.clock"), SettingPlace::Vault, worlds);
    }

    /// One plan-paid route at the far side, the one the ordering lead's work of this tier goes to.
    fn routes(&self) {
        let at = Some(self.orders);
        let host = self.far.service.address().to_string();
        let account = id("account");
        let login: secret::PutArgs = serde_json::from_value(json!({
            "bindings": [{
                "account": account, "destination": {"host": host, "subdomains": false},
                "purpose": Wire::Chat.serve(),
            }],
            "placement": "BearerHeader", "paid": false, "value": KEY.as_bytes(),
        }))
        .unwrap();
        let kept: secret::PutDone = self.owner_raw(at, &secret::PUT, &login);
        let login = LoginHandle {
            login: kept.secret.0,
            account,
        };
        let server = map([
            ("url", text(format!("http://{host}/team/v1"))),
            ("transport", text("sse")),
            ("login", text(login.login.to_hex())),
            ("account", text(login.account.to_hex())),
        ]);
        let servers = map([("orchard", server)]);
        self.set(&Wire::Chat.name("servers"), SettingPlace::Vault, servers);
        let codec = pack_model_wire::codecs(Wire::Chat)[0].into();
        let provider = Provider {
            name: "orchard".into(),
            filler: Wire::Chat.pack(),
            locality: Locality::OwnServer,
            host: Some(host),
            base_path: "/team/v1".into(),
            login: Some(login),
            codecs: [(CallKind::Generate, codec)].into(),
            requests_a_minute: 0,
            cache: CacheWindows::default(),
            prepaid: false,
            sends_output_cap: true,
            max_output_tokens: 0,
        };
        let _: RowsChanged = self.owner_raw(at, &model::PROVIDER_PUT, &provider);
        let row = Model {
            id: MODEL.into(),
            kinds: vec![CallKind::Generate],
            takes_images: false,
            takes_audio: false,
            context_tokens: 200_000,
            max_output_tokens: 4_096,
            prices: Default::default(),
            descriptions: [MODEL.into(), String::new(), String::new(), String::new()],
            scores: vec![],
            retires_at: None,
            abilities: vec![ModelAbility::Streaming],
        };
        let _: RowsChanged = self.owner_raw(at, &model::MODEL_PUT, &row);
        let offer = OfferRow {
            name: "orchard-alpha".into(),
            model: MODEL.into(),
            provider: "orchard".into(),
            wire_model: "alpha".into(),
            kinds: vec![CallKind::Generate],
            paid: PaidBy::Plan,
            outside_agent: false,
            question_prefix: String::new(),
            document_prefix: String::new(),
            question_fields: BTreeMap::new(),
            document_fields: BTreeMap::new(),
        };
        let _: RowsChanged = self.owner_raw(at, &model::OFFER_PUT, &offer);
        let tiers = map([("build.hard", Setting::List(vec![text("orchard-alpha")]))]);
        self.set(&model_keys::ROLES, SettingPlace::Vault, tiers);
        let rests = [
            model_keys::HEALTH_REST_FIRST_SECS,
            model_keys::HEALTH_REST_LONGEST_SECS,
        ];
        for secs in rests {
            self.set(&secs, SettingPlace::Vault, Setting::Int(1));
        }
        let _: RowsChanged = self.owner_raw(at, &model::HERE_REPORT, &());
        let limits = policy::Change {
            source: "home-policy".into(),
            place: self.orders,
            revision: 1,
            replaces: None,
            words: "Signed limits of the ordering place, revision 1".into(),
            spoken_at: Moment(now_ms()),
            limits: vec![
                self.limit(
                    "linux-scope",
                    policy::Class::ComputeSeconds,
                    "second",
                    COMPUTE,
                ),
                self.limit("orchard", policy::Class::Credit, "plan.ask", 64),
            ],
        };
        let change = pack_budget_presets::verbs::LIMITS_CHANGE;
        self.owner(at, change.as_str(), json!(limits));
    }

    /// What a carrier of `place` may do there: take its lead's wakes and hand a job's end over.
    fn leave_to_carry(&self, carrier: &Seat, place: Place) {
        let names = [
            powers::READ,
            tasks::GET,
            tasks::BRIEF,
            gpu::ORDER_BY_KEY,
            gpu::ORDER_PLACE_BOUND,
            gpu::RESULT_DELIVERY,
            gpu::RESULT_RECONCILE,
            talk::TURN_JOB_END,
            talk::WAKE_READ,
            talk::WAKE_TAKE,
            talk::READ_PLACE_ASKS,
            talk::TURN_CARRY_ANSWER,
        ];
        let holder = json!(Holder::person(PersonId(carrier.person)));
        self.give(holder, place, &names, json!({}));
    }

    /// The role an attached seat gets with its kit.
    fn member(&self, seat: &Seat, place: Place) {
        let holder = json!(Holder::person(PersonId(seat.person)));
        let args = json!({"holder": holder, "role": roles::MEMBER, "reach": {"At": place}});
        self.owner(Some(place), "grant.give_role", args);
    }

    /// The leave of the lead, of the two carriers, of the job pack and of this machine; and how the jobs are run.
    fn leave(&mut self) {
        self.member(&self.lead, self.orders);
        self.lead_grant = self.give(
            json!(Holder::person(PersonId(self.lead.person))),
            self.orders,
            &[
                powers::READ,
                model::OFFERS,
                tasks::GET,
                tasks::BRIEF,
                tasks::DISPATCH,
                notes::CREATE,
                gpu::WORKLOAD_PIN,
                gpu::ORDER_AUTHORIZE,
                gpu::ORDER_READ,
                gpu::ORDER_BY_KEY,
                gpu::ORDER_BOUND,
                gpu::ORDER_FOR_TICKET,
                gpu::OUTPUT_READ,
                gpu::ORDER_STATUS,
                gpu::RESULT_READ,
                gpu::REPORT_PAGE,
                gpu::REPORT_ACK,
                talk::TURN_POST,
                talk::READ_ROOM,
            ],
            json!({self.compute.0.to_hex(): COMPUTE}),
        );
        self.leave_to_carry(&self.carrier, self.orders);
        self.leave_to_carry(&self.helper, self.own);
        self.give(
            json!(pack_holder(&pack_gpu_jobs::PACK)),
            self.orders,
            &[tasks::GET, tasks::BRIEF, powers::READ, model::OFFERS],
            json!({}),
        );
        self.give(
            json!(Holder::machine(self.machine)),
            self.orders,
            &[gpu::RESULT_OBSERVE, gpu::RESULT_FINISH, gpu::REPORT_INTAKE],
            json!({}),
        );
        let here = SettingPlace::Machine(self.machine);
        self.set(&gpu_keys::SCOPE_FILLED_BY, here, text("linux-scope"));
        let on = Setting::Name(Name::new("on"));
        self.set(&gpu_keys::MACHINE_EXECUTION, here, on);
        let vault = SettingPlace::Vault;
        let loops = [
            (gpu_keys::LOOP_PLACE_EVERY, PASS),
            (gpu_keys::LOOP_SERVE_EVERY, PASS + PASS / 2),
        ];
        for (key, first) in loops {
            let every = Trigger::Every {
                period_ms: PASS.as_millis() as u64,
                first: Some(Moment(now_ms() + first.as_millis() as u64)),
            };
            self.set(&key, vault, every.to_value());
        }
        self.set(&gpu_keys::OFFER_STALE_AFTER_MS, vault, Setting::Int(30_000));
    }

    /// A resident made from a definition, its wide admission taken back and given again at two places alone.
    fn make_resident(&mut self) {
        let at_own = [
            powers::READ,
            adef_powers::SEAT_OF,
            adef_powers::READ,
            pack_talk::powers::READ,
            pack_talk::powers::POST,
            notes::LIST,
            notes::FIND,
            notes::CREATE,
            gpu::REPORT_PAGE,
            pack_code_mode::verbs::EXECUTE,
        ];
        let at_orders = [
            powers::READ,
            notes::LIST,
            tasks::GET,
            tasks::BRIEF,
            tasks::LIST,
            tasks::TRIES,
            tasks::QUESTIONS,
            tasks::TAKE,
            program::RUN,
            program::READ,
            program::HAND_IN,
            program::LANDING,
            pack_code_mode::verbs::EXECUTE,
            gpu::ORDER_FOR_TICKET,
            model::OFFERS,
            model::ATTEMPT_FREE_UNKEPT,
        ];
        let bound: BTreeSet<Name> = at_own.iter().chain(&at_orders).cloned().collect();
        let definition = Definition {
            name: "Cedar".into(),
            description: "a builder of one task at a time".into(),
            instructions: "You build what the task's brief asks, no more.".into(),
            skills: vec![],
            connectors: vec![],
            models: vec![MODEL.into()],
            voice: None,
            persona_hole: None,
            seat: Some(DEFAULT_SEAT),
            bound: Bound {
                verbs: bound.into_iter().collect(),
                places: vec![],
                propose_only: false,
            },
            dials: vec![DialValue {
                key: Name::new("loop.act"),
                value: text("one_action_a_step"),
            }],
        };
        let own = Some(self.own);
        let args = SaveArgs {
            definition: None,
            after: None,
            fields: definition,
        };
        let saved: Saved = self.owner_raw(own, &adef::SAVE, &args);
        let made = &saved.made;
        let args = AdmitArgs {
            definition: made.definition,
            version: made.version,
        };
        let admitted: Admitted = self.owner_raw(own, &adef::ADMIT, &args);
        let holder = json!(Holder::person(PersonId(admitted.agent)));
        let shown = self.owner(own, "grant.show", Value::Null);
        for pair in shown["grants"].as_array().unwrap() {
            if pair[0]["holder"] == holder && pair[1] == "Standing" {
                self.owner(own, "grant.take_back", json!({"grant": pair[0]["id"]}));
            }
        }
        self.give(holder.clone(), self.own, &at_own, json!({}));
        let credit = json!({self.credit.0.to_hex(): 64});
        self.give(holder, self.orders, &at_orders, credit);
        self.join(self.own, self.own_room, admitted.agent);
        self.builder = self.enrol("lead-cedar", admitted.agent, self.own);
        self.record(&self.builder, "cedar", self.own, self.own_room);
        self.resident = json!({
            "vault": self.vault.to_hex(), "place": self.own, "person": admitted.agent.to_hex(),
            "definition": made.definition.to_hex(), "version": made.version,
            "digest": hex::encode(&admitted.digest.0),
        });
    }

    fn scope(&self) -> LocalScope {
        LocalScope {
            machine: self.machine,
            place: self.orders,
            room: self.orders_room,
            lead: self.lead.person,
            mirror: self.path("mirror"),
            state: self.path("state"),
            scratch: self.path("scratch"),
            account: "worker-acct".into(),
            line: self.compute.0,
            unit: Name::new("second"),
        }
    }

    /// How many of the stand-in's units were ever started.
    fn units(&self) -> usize {
        fs::read_dir(self.path("units")).unwrap().count()
    }

    fn turns(&self, place: Place, room: Id) -> Vec<TurnSeen> {
        let args = ReadRoomArgs {
            room,
            after: None,
            rows: Some(64),
            order: Default::default(),
            limit: None,
        };
        let page: RoomPage = self.owner_raw(Some(place), &talk::READ_ROOM, &args);
        page.turns
    }

    fn status(&self, order: Id) -> Value {
        let args = hex::encode(&postcard::to_allocvec(&OrderRef { order }).unwrap());
        let ask = json!({"verb": gpu::ORDER_STATUS, "place": self.orders, "args_raw": args});
        door::ask(&self.owner_door, "call", &ask).unwrap()["result"]["output"].take()
    }

    fn applied(&self) -> Applied {
        let mut applied = Applied::new();
        let mut after = None;
        loop {
            let ask = ReceiptsRecordAsk {
                from: Moment(0),
                to: Moment(u64::MAX),
                after,
                under: None,
                order: ReceiptsOrder::Oldest,
                size: Some(256),
            };
            let page: ReceiptsPage = self.owner_raw(None, &Name::new("vault.receipts"), &ask);
            for receipt in page.receipts {
                if receipt.end == ReceiptEnd::Applied
                    && let Some(who) = receipt.actor.person_id()
                {
                    *applied.entry((receipt.verb, who)).or_default() += 1;
                }
            }
            after = page.next;
            if after.is_none() {
                return applied;
            }
        }
    }

    /// How often a `verb` of `who` was applied since `before`.
    fn applied_since(&self, before: &Applied, verb: Name, who: Id) -> usize {
        let of = |applied: &Applied| applied.get(&(verb.clone(), who)).copied().unwrap_or(0);
        of(&self.applied()) - of(before)
    }
}

/// One piece of work: a task of the ordering place, given to one builder with a fresh copy of the fixture.
struct Work {
    builder: Id,
    /// Who takes the builder's wakes.
    carrier: Id,
    /// Where the builder speaks and keeps its notes.
    place: Place,
    room: Id,
    task: Id,
    repo: PathBuf,
    base: String,
}

/// One approved order of a piece of work, and the profile that binds the resident's clock to it.
struct Ordered {
    work: Work,
    ticket: JobTicket,
    profile: PathBuf,
}

struct Clock {
    child: Child,
    log: PathBuf,
}

impl Clock {
    fn said(&self) -> String {
        fs::read_to_string(&self.log).unwrap_or_default()
    }

    #[cfg(target_os = "linux")]
    fn is_up(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Its process is lost: it puts nothing away.
    fn lose(mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = Command::new("kill")
                .args(["-TERM", &self.child.id().to_string()])
                .status();
        }
        let began = Instant::now();
        while matches!(self.child.try_wait(), Ok(None)) {
            if began.elapsed() > WAIT {
                let _ = self.child.kill();
            }
            thread::sleep(LOOK);
        }
        if thread::panicking() {
            eprintln!("{} said:\n{}", self.log.display(), self.said());
        }
    }
}

/// An order bound to its entry on this machine, and the clock that holds it.
struct Running {
    made: Ordered,
    order: Id,
    clock: Clock,
    /// What there was before it.
    asks: usize,
    units: usize,
    turns: usize,
    applied: Applied,
}

/// What a finished piece of work left, read the same way for an attached builder and a native one: in its copy of the
/// fixture, in the vault's rows of its task, and in its builder's room and notes.
#[derive(Debug, PartialEq)]
struct Left {
    base: String,
    tree: String,
    /// The last run under the task's name: how it ended, what it printed last, and whether it is of the commit that
    /// was handed in.
    check: (Option<i32>, bool, Option<String>, bool),
    /// The hand-in: how it reads, and whether it is the builder's own under the task's open try.
    handed_in: (String, String, bool),
    task: task_forms::TaskState,
    notes: Vec<(String, String)>,
    ends: Vec<End>,
    /// Takes of the wake, takes of the task, hand-ins.
    applied: [usize; 3],
}

impl Lab {
    /// The Owner makes the task and the lead gives it to `builder`, on a fresh copy of the fixture.
    fn work(&self, name: &str, [builder, carrier]: [Id; 2], place: Place, room: Id) -> Work {
        let (repo, base) = fresh_copy(&folder(&self.path(name)));
        let mut create = task_forms::CreateArgs::line("Make the pears green");
        create.brief.objective = format!("Make {FILE} say what the check looks for.");
        create.brief.limits = vec![format!("Write {FILE} and nothing else.")];
        create.brief.done_means = vec![COMMAND.into(), EXPECT.into()];
        let made = self.owner(Some(self.orders), "tasks.create", json!(create));
        let task = id_of(&made["task"]);
        let gives = json!({"gives": [{"task": task, "to": builder}]});
        self.seat_json(&self.lead, self.orders, "tasks.dispatch", gives);
        Work {
            builder,
            carrier,
            place,
            room,
            task,
            repo,
            base,
        }
    }

    /// The lead has an order for the resident's piece of work approved: a real ticket.
    fn order(&self, name: &str) -> Ordered {
        let people = [&self.builder, &self.helper].map(|seat| seat.person);
        let work = self.work(name, people, self.own, self.own_room);
        let task = work.task;
        let query = DispatchQuery {
            task,
            dispatch_view: true,
        };
        let seen = self.seat_bytes(&self.lead, self.orders, &tasks::GET, &query);
        let (body, length) = seen.split_last_chunk::<4>().unwrap();
        let tail = &body[body.len() - u32::from_le_bytes(*length) as usize..];
        let assignment = postcard::from_bytes::<Option<DispatchSeen>>(tail)
            .unwrap()
            .unwrap();
        let input = fs::read(self.path("mirror/data/in.txt")).unwrap();
        let spec = UnitSpec {
            entry: "bin/worker".into(),
            pin: ContentHash::of(ENTRY.as_bytes()),
            inputs: vec![("data/in.txt".into(), ContentHash::of(&input))],
            tasks: 16,
            grace_ms: 1_000,
        };
        let pin = WorkloadPin {
            scope_form: UNIT,
            spec: postcard::to_allocvec(&spec).unwrap(),
            args: vec![
                spec.entry.clone(),
                "data/in.txt".into(),
                hex::encode(&file_hash(&input)),
            ],
            outputs: ["RESULT", "VERDICT", "COMPLETE"].map(String::from).into(),
            network: NETWORK_NONE,
            require: vec![],
            request: Request {
                threads: 1,
                memory_mib: 64,
                disk_mib: 64,
                devices: vec![],
                tools: vec![],
                whole_machine: false,
            },
            retry_safe: false,
            resumable: false,
        };
        let pinned: WorkloadRef = self.seat(&self.lead, self.orders, &gpu::WORKLOAD_PIN, &pin);
        let ticket = id(&format!("ticket {name}"));
        let reference = format!("ticket:{}", ticket.to_hex());
        let request = json!(note_forms::CreateArgs {
            kind: "observation".into(),
            title: format!("request job: {reference}"),
            text: reference,
            tags: vec!["request".into(), "request-job".into()],
            about: vec![],
            overrides: Default::default(),
            source: Source::Generated,
            written_from: vec![],
            origin: None,
        });
        let request = self.seat_json(&self.lead, self.orders, "notes.create", request);
        let request = id_of(&request["note"]);
        let longest = WAIT.as_millis() as u64;
        let dispatch = Dispatch {
            ticket,
            target: ReturnPath {
                place: self.orders,
                room: self.orders_room,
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
                cutoff_ms: Some(longest),
                limits: Limits {
                    machines: vec![self.machine],
                    ..Limits::default()
                },
                wishes: Wishes::default(),
                class: OrderClass::Normal,
                wait: Wait::Until(Moment(now_ms() + longest)),
                retry_on: vec![],
                rent_from: None,
                after: None,
                output_to: Some(request),
            },
            role: "build".into(),
            difficulty: Difficulty::Hard,
            need: "source".into(),
            prompt: "Make the pears green.".into(),
            product: Product::Result,
            unit: "second".into(),
            entry: spec.entry.clone(),
            inputs: vec![("data/in.txt".into(), file_hash(&input))],
            deadline: Moment(now_ms() + 2 * longest),
            effort: None,
            offer: None,
        };
        let ticket = self.authorize(&dispatch);
        let files = folder(&self.path(&format!("native/{name}")));
        let write = |file: &str, words: Value| protected(&files.join(file), &words);
        let stops: Vec<(Place, Id)> = self.stops.clone().into_iter().collect();
        let order = write(
            "order.json",
            json!({
                "scope": self.path("native/scope.json"), "dispatch": dispatch, "ticket": ticket,
                "spec": spec, "stops": stops,
                "work": {
                    "place": work.place, "repo": work.repo, "base": work.base, "branch": BRANCH,
                    "file": FILE, "command": COMMAND, "expect": EXPECT, "route": ROUTE,
                },
            }),
        );
        let (vault, room) = (self.vault.to_hex(), self.own_room.to_hex());
        let (lead, carrier) = (self.builder.person.to_hex(), self.helper.person.to_hex());
        let bound = write(
            "ticket.json",
            json!({
                "vault": vault, "place": self.own, "room": room, "lead": lead, "carrier": carrier,
                "role": "native", "entries": ["build"], "order": order,
            }),
        );
        let resident = write("resident.json", self.resident.clone());
        let assignment = write(
            "assignment.json",
            json!({
                "table": self.orders, "task": task.to_hex(), "builder": lead,
                "revision": ticket.assignment.revision,
                "digest": hex::encode(&ticket.assignment.digest),
            }),
        );
        let entry = json!({
            "name": "build", "when": "one task of the table", "args": ["--model", MODEL],
        });
        let profile = write(
            "profile.json",
            json!({
                "vault": vault, "place": self.own, "room": room, "lead": lead, "carrier": carrier,
                "seats": self.seats_door, "carrier_key": self.helper.folder,
                "new": self.path("new-own"), "lead_key": self.builder.folder, "entries": [entry],
                "native": {"ticket": bound, "resident": resident, "assignment": assignment},
            }),
        );
        Ordered {
            work,
            ticket,
            profile,
        }
    }

    fn authorize(&self, dispatch: &Dispatch) -> JobTicket {
        let mut child = Command::new(PROGRAM)
            .env(door::DOOR_VAR, &self.seats_door)
            .arg("--as")
            .arg(&self.lead.folder)
            .args(["job", "authorize", "--place"])
            .arg(json!(self.orders).to_string())
            .arg("--args-stdin")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut asked = child.stdin.take().unwrap();
        asked
            .write_all(&serde_json::to_vec(dispatch).unwrap())
            .unwrap();
        drop(asked);
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "job authorize: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    /// The profile of an attached seat as its kit is installed: a workspace with the door's one server, and a harness.
    fn attached_profile(
        &self,
        name: &str,
        [lead, carrier]: [&Seat; 2],
        (place, room): (Place, Id),
        harness: &Path,
    ) -> PathBuf {
        let new = folder(&self.path(&format!("new-{name}")));
        let env = json!({
            "ONEIRON_DOOR": &self.seats_door, "ONEIRON_PLACE": json!(place).to_string(),
            "ONEIRON_ROOM": room.to_hex(), "ONEIRON_HARNESS": "claude-code",
            "ONEIRON_MODEL": "unknown",
        });
        let server = json!({
            "command": PROGRAM, "args": ["--as", &lead.folder, "mcp"], "env": env,
        });
        let mcp = json!({"mcpServers": {"oneiron": server}});
        fs::write(new.join(".mcp.json"), mcp.to_string()).unwrap();
        protected(
            &self.path(&format!("native/{name}.json")),
            &json!({
                "vault": self.vault.to_hex(), "place": place, "room": room.to_hex(),
                "lead": lead.person.to_hex(), "carrier": carrier.person.to_hex(),
                "seats": self.seats_door, "carrier_key": carrier.folder, "lead_key": lead.folder,
                "new": new, "program": PROGRAM, "harness": harness, "resume": "fixed-session",
                "receivers": [],
            }),
        )
    }

    fn clock(&self, profile: &Path, name: &str) -> Clock {
        let log = self.path(name);
        let child = Command::new(PROGRAM)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.path("home"))
            .args(["host", "clock"])
            .arg(profile)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(fs::File::create(&log).unwrap())
            .spawn()
            .unwrap();
        Clock { child, log }
    }

    /// The journal of the clock of `place`.
    fn journal(&self, place: Place) -> Vec<Value> {
        let clocks = self.path("home/.oneiron/clock");
        let of_vault = clocks.join(self.vault.to_hex());
        let journal = of_vault.join(place.world.to_hex()).join("events.jsonl");
        let events = fs::read_to_string(journal).unwrap_or_default();
        events
            .lines()
            .filter_map(|event| serde_json::from_str(event).ok())
            .collect()
    }

    /// Whether the clock of `place` stopped a turn by itself, by its own journal: before it ran, or once it heard nothing
    /// for a lease.
    fn stopped(&self, place: Place) -> bool {
        self.journal(place).iter().any(|event| {
            let stopped = |outcome: &str| outcome.starts_with("stopped") || outcome == "silent";
            event["kind"] == "end" && event["outcome"].as_str().is_some_and(stopped)
        })
    }

    /// The turns the resident's clocks started, by their journal: how each ended, `null` for one that goes on.
    fn started(&self) -> Vec<Value> {
        let journal = self.journal(self.own);
        let of = |kind: &'static str| journal.iter().filter(move |event| event["kind"] == kind);
        of("start")
            .map(|start| {
                let end = of("end").find(|end| end["session"] == start["session"]);
                end.map_or(Value::Null, |end| end["outcome"].clone())
            })
            .collect()
    }

    /// The seat's own note that a wake is due now, for `entry` of its profile when it has any.
    fn wake(&self, seat: &Seat, place: Place, entry: Option<&str>) {
        let entry = entry.map(|entry| format!("wake-entry:{entry}"));
        let args = json!(note_forms::CreateArgs {
            kind: "plan".into(),
            title: format!("wake not before {}", now_ms() / 1000),
            text: REASON.into(),
            tags: ["wake".to_string()].into_iter().chain(entry).collect(),
            about: vec![],
            overrides: Default::default(),
            source: Source::Observed,
            written_from: vec![],
            origin: None,
        });
        self.seat_json(seat, place, "notes.create", args);
    }

    /// A new order of the resident's, its clock up and bound to it.
    fn bind(&self, name: &str) -> Running {
        let made = self.order(name);
        let order = native_job::order_id_for_ticket(&made.ticket);
        let key = native_job::attempt_key_for(order, 1);
        let (asks, units) = (self.far.phases().len(), self.units());
        let turns = self.turns(self.own, self.own_room).len();
        let applied = self.applied();
        let clock = self.clock(&made.profile, &format!("{name}.log"));
        until("the order to be bound to its entry", || {
            native_job::read_exchanges(&self.scope(), self.lead.person, key).is_ok()
        });
        Running {
            made,
            order,
            clock,
            asks,
            units,
            turns,
            applied,
        }
    }

    /// Such an order, redeemed by the carrier: from here the machine would run it, were it anybody else's.
    fn begin(&self, name: &str) -> Running {
        let run = self.bind(name);
        let ticket = &run.made.ticket;
        let redemption = Redemption {
            ticket: ticket.ticket,
            request: ticket.target.request,
            expected: Some(ticket.clone()),
        };
        let verb = gpu::ORDER_PLACE_BOUND;
        let placed: OrderOutcome = self.seat(&self.carrier, self.orders, &verb, &redemption);
        assert_eq!(placed.order, run.order);
        run
    }

    fn asked(&self, run: &Running) -> Vec<String> {
        self.far.phases().split_off(run.asks)
    }

    /// Waits until the turn of `run` has asked for `phases`, and the last of them waits for its answer. A turn that is
    /// over before that never comes there.
    fn waits(&self, run: &Running, phases: &[&str]) {
        until("the ask that waits", || {
            let said = run.clock.said();
            assert!(!said.contains("did not end whole"), "it is over: {said}");
            self.asked(run) == phases
        });
    }

    /// Nothing of the order runs: no unit is started, no model asked and no turn opened, with `takes` wakes taken.
    fn nothing_runs(&self, run: &Running, takes: usize, why: &str) {
        thread::sleep(PASS + CALM);
        assert_eq!(self.asked(run), CLEAN[..0], "{why}: no ask");
        assert_eq!(self.units(), run.units, "{why}: no unit");
        let turns = self.turns(self.own, self.own_room);
        assert_eq!(turns.len(), run.turns, "{why}: no turn");
        assert_eq!(self.takes(run), takes, "{why}: wakes taken");
    }

    /// The resident's wakes taken since `run` began.
    fn takes(&self, run: &Running) -> usize {
        self.applied_since(&run.applied, talk::WAKE_TAKE, run.made.work.carrier)
    }

    /// Waits until the machine has the end of the order's one unit, and gives its exit: none when it was stopped.
    fn ended(&self, run: &Running) -> Option<i64> {
        let mut status = Value::Null;
        until_seen(CALM, "the order's end", || {
            status = self.status(run.order);
            status["phase"] == "Ended"
        });
        assert_eq!(self.units(), run.units + 1, "one unit: {status}");
        status["latest"]["end"]["exit"].as_i64()
    }

    /// The turn of `run` ends whole, having asked its model for `phases` and no more: what it left.
    fn finished(&self, run: Running, phases: &[&str]) -> Left {
        assert_eq!(self.ended(&run), Some(0), "the entry ended by itself");
        assert_eq!(self.asked(&run), phases);
        // Nobody set how code mode takes a program that is handed to it: by its default none waited for a review.
        let waiting = self.owner(None, "checkin.open_asks", Value::Null);
        assert_eq!(waiting, json!([]));
        self.product_is_the_hand_in(&run);
        self.left(&run.made.work, &run.applied, run.turns)
    }

    /// The order's product, as the lead who gave it reads it, is of this very turn: its task, the commit that was handed
    /// in, the builder's last words, and the model that was asked.
    fn product_is_the_hand_in(&self, run: &Running) {
        let seen = |name: Option<&str>, len: u64| -> OutputsSeen {
            let ask = OutputAsk {
                order: run.order,
                n: 1,
                name: name.map(String::from),
                from: 0,
                len,
            };
            self.seat(&self.lead, self.orders, &gpu::OUTPUT_READ, &ask)
        };
        let kept = seen(None, 0).outputs;
        let read = |name: &str| -> Value {
            let of_name = kept.iter().find(|(_, output, _)| output == name);
            let (_, _, row) = of_name.expect("the order came home with this output");
            serde_json::from_slice(&seen(Some(name), row.bytes).bytes).unwrap()
        };
        let work = &run.made.work;
        let turns = self.turns(self.own, self.own_room);
        let handed_in: program_forms::LandingSeen =
            self.owner_raw(Some(self.orders), &program::LANDING, &work.task.to_hex());
        let product = read("RESULT");
        assert_eq!(product["turn"], json!(turns.last().unwrap().turn.to_hex()));
        assert_eq!(product["task"], json!(work.task));
        assert_eq!(product["commit"], json!(handed_in.head));
        assert_eq!(product["said"], json!(LAST));
        assert_eq!(read("COMPLETE")["reported_model"], json!(MODEL));
    }

    /// The turn of `run` ends short, its unit stopped with it. It asked its model for `phases` and nothing is asked
    /// again; nothing was committed or handed in; and its one turn stands as it was cut.
    fn cut_short(&self, run: Running, phases: &[&str]) {
        assert_eq!(self.ended(&run), None, "the unit was stopped");
        thread::sleep(CALM);
        assert_eq!(self.asked(&run), phases);
        let work = &run.made.work;
        let commits = format!("{}..{BRANCH}", work.base);
        assert_eq!(git(&work.repo, &["rev-list", &commits]), "");
        assert_eq!(git(&work.repo, &["status", "--porcelain"]), "");
        let turns = self.turns(self.own, self.own_room).split_off(run.turns);
        let ends: Vec<End> = turns.iter().map(|turn| turn.end).collect();
        assert_eq!(ends, [End::Incomplete], "{turns:?}");
        assert_eq!(self.takes(&run), 1, "the wake is taken once");
        let hand_ins = self.applied_since(&run.applied, program::HAND_IN, work.builder);
        assert_eq!(hand_ins, 0);
        // An ask nobody can tell the end of rests its route, for a second here. The Owner puts it back for the next
        // order; the job pack goes by the rest's own end, whatever the Owner put back, so that is waited for too.
        let back = json!({
            "verb": model::COOLDOWN_CLEAR, "args": {"name": "orchard-alpha"}, "place": self.orders,
        });
        until_seen(CALM, "the route's rest", || {
            let told = Self::owner_reply(&self.owner_door, back.clone());
            told["result"]["answer"] == "done"
        });
        thread::sleep(CALM);
    }

    /// The turn of `run` ends as `outcome` in the journal of its clock, its unit stopped with it, having asked its model
    /// for `phases`; and the clock is still there.
    #[cfg(target_os = "linux")]
    fn ends_as(&self, run: &mut Running, outcome: &str, phases: &[&str]) {
        assert_eq!(self.ended(run), None, "the unit was stopped");
        let mut end = Value::Null;
        until("the turn's end in the journal", || {
            assert!(run.clock.is_up(), "its clock went with it");
            end = self.started().pop().unwrap();
            !end.is_null()
        });
        assert_eq!(end, outcome);
        assert_eq!(self.asked(run), phases);
    }

    /// The clock of `run` takes the next wake and starts its turn. Its order had its one unit, so that turn asks
    /// nothing.
    #[cfg(target_os = "linux")]
    fn serves_on(&self, mut run: Running) {
        let (turns, asks) = (self.started().len(), self.asked(&run));
        self.wake(&self.builder, self.own, Some("build"));
        until("the next wake's turn", || {
            assert!(run.clock.is_up(), "the clock is gone");
            self.started().len() > turns
        });
        assert_eq!(self.takes(&run), 2);
        assert_eq!(self.asked(&run), asks);
    }

    /// Reads what `work` left, once its builder's turn is over: `before` and `turns` are what there was before it.
    fn left(&self, work: &Work, before: &Applied, turns: usize) -> Left {
        let commit = one_clean_commit(work);
        let at = Some(self.orders);
        let key = work.task.to_hex();
        let run: program_forms::RunSeen = self.owner_raw(at, &program::READ, &key);
        let landing: program_forms::LandingSeen = self.owner_raw(at, &program::LANDING, &key);
        let asked = task_forms::TaskRef { task: work.task };
        let task: task_forms::TaskSeen = self.owner_raw(at, &tasks::GET, &asked);
        let own = task.holder == Some(work.builder)
            && landing.handed_in_by == work.builder
            && landing.attempt.is_some()
            && landing.attempt == task.attempt
            && landing.head == commit;
        let asked = note_forms::ListArgs {
            about: Some(work.task),
            ..Default::default()
        };
        let about: Vec<note_forms::NoteSeen> =
            self.owner_raw(Some(work.place), &notes::LIST, &asked);
        let mut kept: Vec<_> = about
            .into_iter()
            .map(|note| {
                assert_eq!(note.writer, work.builder);
                (note.kind, note.title)
            })
            .collect();
        kept.sort();
        let turns = self.turns(work.place, work.room).split_off(turns);
        assert!(turns.iter().all(|turn| turn.row.author == work.builder));
        let since = |verb, who| self.applied_since(before, verb, who);
        Left {
            base: work.base.clone(),
            tree: git(&work.repo, &["rev-parse", &format!("{commit}^{{tree}}")]),
            check: (
                run.exit,
                run.passed && run.printed,
                run.last_lines.last().cloned(),
                run.commit == Some(commit) && !run.changed,
            ),
            handed_in: (landing.reads, landing.branch, own),
            task: task.state,
            notes: kept,
            ends: turns.iter().map(|turn| turn.end).collect(),
            applied: [
                since(talk::WAKE_TAKE, work.carrier),
                since(tasks::TAKE, work.builder),
                since(program::HAND_IN, work.builder),
            ],
        }
    }

    /// The Owner's wake clock goes to the ordering lead's place, and that lead's own clock hands over what its orders
    /// came to: each once, by the carrier, to the lead who asked, with the order's result. A `finished` one comes back
    /// with the last line of its check, one that was `cut_short` with the cause of its unit's end, and one that never
    /// ran not at all.
    fn returns(&self, finished: &[Id], cut_short: &[Id]) {
        self.clock_world(self.orders);
        let harness = written(&self.path("no-harness"), "#!/bin/sh\nexit 0\n", 0o700);
        let seats = [&self.lead, &self.carrier];
        let at = (self.orders, self.orders_room);
        let clock = self.clock(
            &self.attached_profile("lead", seats, at, &harness),
            "lead.log",
        );
        let ends = || -> Vec<TurnSeen> {
            let turns = self.turns(self.orders, self.orders_room);
            let ends = turns
                .into_iter()
                .filter(|turn| turn.row.mark == Some(TurnMark::JobEnd));
            ends.collect()
        };
        let orders: Vec<Id> = finished.iter().chain(cut_short).copied().collect();
        until_seen(CALM, "the jobs' ends in the ordering room", || {
            ends().len() >= orders.len()
        });
        // A clock that sweeps on hands nothing over twice, and nothing else.
        thread::sleep(3 * CALM);
        drop(clock);
        let ends = ends();
        assert_eq!(ends.len(), orders.len(), "{ends:?}");
        for order in &orders {
            let status = self.status(*order);
            let result = status["result"].as_str().expect("the order has a result");
            let verdict = if finished.contains(order) {
                EXPECT
            } else {
                assert_eq!(status["latest"]["end"]["exit"], Value::Null, "{status}");
                status["latest"]["end"]["cause"].as_str().unwrap()
            };
            let said = |turn: &TurnSeen| -> String {
                let words = turn.messages.iter().filter_map(|said| said.text.clone());
                words.collect()
            };
            let mut of_it = ends.iter().filter(|turn| said(turn).contains(result));
            let end = of_it.next().expect("the order's end is handed over");
            assert!(of_it.next().is_none(), "once");
            assert_eq!(said(end).lines().last(), Some(verdict));
            let by = (end.row.author, end.end);
            assert_eq!(by, (self.carrier.person, End::Complete));
            assert_eq!(end.row.addressed_to, vec![self.lead.person]);
        }
        assert_eq!(
            self.applied_since(&Applied::new(), talk::TURN_JOB_END, self.carrier.person),
            orders.len()
        );
    }

    /// What the asks took of their line: the units spent, and those held for asks nobody can tell the end of.
    fn credits(&self) -> (usize, usize) {
        let line = self.owner(None, "line.read", json!({"line": self.credit}));
        let of = |count: &str| line[count].as_u64().unwrap() as usize;
        (of("spent"), of("held"))
    }

    /// The marks of open turns in the resident's key folder.
    fn marks(&self) -> BTreeMap<PathBuf, String> {
        let files = fs::read_dir(self.builder.folder.join(hook::OPEN_TURNS));
        files
            .into_iter()
            .flatten()
            .map(|file| {
                let at = file.unwrap().path();
                let words = fs::read_to_string(&at).unwrap();
                (at, words)
            })
            .collect()
    }

    /// Whether the Board framed the opening of `turn`: the hook keeps its receipt of such a start beside the key.
    fn framed(&self, turn: &TurnSeen) -> bool {
        let receipts = self.builder.folder.join("start-receipts");
        receipts
            .join(format!("{}.json", turn.turn.to_hex()))
            .exists()
    }

    /// What an attached harness does of `work` through the installed program alone, by the key and at the door its kit
    /// gave it. Its model is stood in for: these are the calls it would make, in the order of a clean turn.
    fn harness(&self, work: &Work) -> PathBuf {
        let quoted = |words: &str| {
            assert!(!words.contains('\''), "{words}");
            format!("'{words}'")
        };
        let call = |verb: &Name, args: String, place: Place| {
            format!("asked {verb} {args} {}", quoted(&json!(place).to_string()))
        };
        let given =
            |verb: &Name, args: Value, place: Place| call(verb, quoted(&args.to_string()), place);
        let note = |kind: &str, text: &str| {
            let args = json!(note_forms::CreateArgs {
                kind: kind.into(),
                title: kind.into(),
                text: text.into(),
                tags: vec![],
                about: vec![work.task],
                overrides: Default::default(),
                source: Source::Generated,
                written_from: vec![],
                origin: None,
            });
            given(&notes::CREATE, args, work.place)
        };
        let key = work.task.to_hex();
        let run = json!(program_forms::RunArgs {
            work: key.clone(),
            worktree: work.repo.to_str().unwrap().into(),
            command: COMMAND.into(),
            expect: EXPECT.into(),
            env: vec![],
        });
        let hand_in = json!(program_forms::HandInArgs {
            work: key.clone(),
            repo: work.repo.to_str().unwrap().into(),
            branch: BRANCH.into(),
            head: "THE-HEAD".into(),
            route: Some(ROUTE.into()),
        });
        let hand_in = quoted(&hand_in.to_string());
        let hand_in = format!(r#""$(echo {hand_in} | sed "s/THE-HEAD/$head/")""#);
        let commit = [
            "git -c user.name=Builder -c user.email=builder@example.invalid",
            "-c commit.gpgSign=false commit -q --only -m 'Make the pears green' --",
            FILE,
        ];
        let script = [
            "#!/bin/sh".to_string(),
            "set -eu".into(),
            format!(
                "exec 2>> {}",
                quoted(self.path("harness.log").to_str().unwrap())
            ),
            "cat > /dev/null".into(),
            "asked() {".into(),
            format!(
                "  told=$('{PROGRAM}' call \"$1\" \"$2\" --place \"$3\") || told=\"lost: $told\""
            ),
            r#"  case "$told" in *'"answer":"done"'*) ;; *) echo "$1: $told" >&2; exit 1 ;; esac"#
                .into(),
            "}".into(),
            given(&tasks::TAKE, json!({"task": work.task}), self.orders),
            note("plan", PLAN),
            format!("cd {}", quoted(work.repo.to_str().unwrap())),
            format!("sed -i 's/{BEFORE}/{AFTER}/' {FILE}"),
            commit.join(" "),
            given(&program::RUN, run, self.orders),
            "until".into(),
            given(&program::READ, json!(key), self.orders),
            r#"  case "$told" in *'"state":"Running"'*) false ;; esac"#.into(),
            "do sleep 0.2; done".into(),
            r#"case "$told" in *'"passed":true'*) ;; *) echo "$told" >&2; exit 1 ;; esac"#.into(),
            "head=$(git rev-parse HEAD)".into(),
            call(&program::HAND_IN, hand_in, self.orders),
            note("result", RESULT),
            format!("echo {}", quoted(LAST)),
            String::new(),
        ];
        written(&self.path("harness"), &script.join("\n"), 0o700)
    }
}

/// `work` left one clean commit of the one file, which the frozen command passes on in a checkout of its own.
fn one_clean_commit(work: &Work) -> String {
    let status = git(&work.repo, &["status", "--porcelain"]);
    assert_eq!(status, "", "the worktree is clean");
    let commit = git(
        &work.repo,
        &["rev-list", &format!("{}..{BRANCH}", work.base)],
    );
    assert_eq!(commit.lines().count(), 1, "one commit: {commit}");
    let files = git(&work.repo, &["diff", "--name-only", &work.base, BRANCH]);
    assert_eq!(files, FILE);
    let apart = work.repo.with_file_name("apart");
    let at = apart.to_str().unwrap();
    git(
        &work.repo,
        &["worktree", "add", "-q", "--detach", at, &commit],
    );
    let out = Command::new("/bin/sh")
        .args(["-c", COMMAND])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .current_dir(&apart)
        .output()
        .unwrap();
    assert!(out.status.success(), "the frozen command passes");
    let said = String::from_utf8(out.stdout).unwrap();
    assert_eq!(said.lines().last(), Some(EXPECT));
    commit
}

/// What the installed kit's own turn leaves of a piece of work: an attached builder at a place of its own, woken by its
/// own clock. `None`: that clock stopped the turn, as it does when one of its reads takes longer than a second.
fn attached(lab: &Lab, name: &str) -> Option<Left> {
    let kit = Place::whole_world(id(name));
    let room = lab.room(kit, &["plan", "result"]);
    let builder = lab.let_in("lead", name, kit, room);
    let carrier = lab.let_in("carrier", name, kit, room);
    for place in [kit, lab.orders] {
        lab.member(&builder, place);
    }
    lab.leave_to_carry(&carrier, kit);
    lab.note(kit, "resumed", "wake-pause");
    lab.clock_world(kit);
    let people = [builder.person, carrier.person];
    let work = lab.work(&format!("attached-{name}"), people, kit, room);
    let harness = lab.harness(&work);
    let profile = lab.attached_profile(name, [&builder, &carrier], (kit, room), &harness);
    let before = lab.applied();
    let clock = lab.clock(&profile, "attached.log");
    lab.wake(&builder, kit, None);
    let mut complete = false;
    until_seen(CALM, "the attached builder's turn", || {
        let turns = lab.turns(kit, room);
        complete = turns.last().is_some_and(|turn| turn.end == End::Complete);
        complete || lab.stopped(kit)
    });
    drop(clock);
    assert_eq!(lab.far.phases(), CLEAN[..0], "no model of ours is asked");
    complete.then(|| lab.left(&work, &before, 0))
}

/// With no Board: the same work through the installed kit and then by the resident's own harness leaves the same, and
/// the order the second was done for comes back once to the lead who gave it.
fn without_the_board() {
    let lab = Lab::new(false);
    // A machine too busy for the kit's clock says nothing of the kit: it gets another turn, as fresh as the first.
    let began = Instant::now();
    let through_the_kit = (1..)
        .take_while(|_| began.elapsed() < WAIT)
        .find_map(|turn| attached(&lab, &format!("kit-{turn}")))
        .expect("the installed kit ends a turn");
    lab.clock_world(lab.own);
    // Neither alone runs anything: not a wake whose order nobody redeemed, and not an order nobody was woken for.
    let run = lab.bind("not-redeemed");
    lab.wake(&lab.builder, lab.own, Some("build"));
    until_seen(CALM, "the wake's take", || lab.takes(&run) == 1);
    lab.nothing_runs(&run, 1, "a wake alone");
    drop(run);
    let run = lab.begin("clean");
    lab.nothing_runs(&run, 0, "an order alone");
    lab.wake(&lab.builder, lab.own, Some("build"));
    let order = run.order;
    assert_eq!(lab.finished(run, &CLEAN), through_the_kit);
    let turns = lab.turns(lab.own, lab.own_room);
    assert!(!lab.framed(&turns[0]), "no Board frames its opening");
    assert_eq!(lab.marks(), BTreeMap::new());
    assert_eq!(lab.credits(), (CLEAN.len(), 0), "one unit for each ask");
    lab.returns(&[order], &[]);
}

/// Under the Board: a clean turn, one that also speaks, and the turns that a stop, a cancel, a lost clock and a lost
/// host cut short.
fn under_the_board() {
    let mut lab = Lab::new(true);
    let run = lab.begin("clean");
    lab.wake(&lab.builder, lab.own, Some("build"));
    let first = run.order;
    let clean = lab.finished(run, &CLEAN);
    let turns = lab.turns(lab.own, lab.own_room);
    assert!(lab.framed(&turns[0]), "the Board frames its opening");

    // Stopped before its wake is taken, the order runs nothing; and the Owner's new word lets the place's wakes go on,
    // not an order that was stopped.
    let run = lab.begin("stopped");
    lab.pause(lab.own);
    lab.wake(&lab.builder, lab.own, Some("build"));
    lab.nothing_runs(&run, 0, "the wakes of its place are stopped");
    lab.resume(lab.own);
    lab.nothing_runs(&run, 0, "a stopped order stays stopped");
    drop(run);

    // The wake is still there for the next order. Its builder says a word on the way, in the same turn and phase.
    let aside = json!({"op": "say", "text": ASIDE}).to_string();
    locked(&lab.far.script.first).insert("plan".into(), aside);
    let run = lab.begin("speaks");
    until("the turn's first ask", || !lab.asked(&run).is_empty());
    let over = lab.marks();
    assert_eq!(over.len(), 1, "{over:?}");
    let second = run.order;
    let phases = ["claim", "plan", "plan", "edit", "check", "hand_in", "end"];
    assert_eq!(lab.finished(run, &phases), clean);
    let turns = lab.turns(lab.own, lab.own_room);
    let said = |turn: &TurnSeen| {
        let texts = turn.messages.iter().filter_map(|said| said.text.as_deref());
        texts.filter(|text| *text == ASIDE).count()
    };
    let words: Vec<usize> = turns.iter().map(said).collect();
    assert_eq!(words, [0, 1], "one more word, in its own turn");
    assert_eq!(lab.marks(), BTreeMap::new());

    // The ordering lead's place is stopped while an ask waits for its answer.
    lab.far.silent_after("plan");
    let run = lab.begin("paused");
    lab.wake(&lab.builder, lab.own, Some("build"));
    let phases = ["claim", "plan", "edit"];
    lab.waits(&run, &phases);
    lab.pause(lab.orders);
    lab.far.let_go();
    let mut cut_short = vec![run.order];
    lab.cut_short(run, &phases);
    assert!(lab.marks().is_empty(), "paused: {:?}", lab.started());
    lab.resume(lab.orders);

    // The order is taken back while an ask waits.
    lab.far.silent_after("claim");
    let run = lab.begin("cancelled");
    lab.wake(&lab.builder, lab.own, Some("build"));
    let phases = ["claim", "plan"];
    lab.waits(&run, &phases);
    let cancel = CancelArgs {
        order: run.order,
        why: pack_gpu_jobs::words::CANCELLED,
        key: None,
    };
    let _: OrderOutcome = lab.seat(&lab.lead, lab.orders, &gpu::ORDER_CANCEL, &cancel);
    lab.far.let_go();
    cut_short.push(run.order);
    lab.cut_short(run, &phases);
    assert!(lab.marks().is_empty(), "cancelled: {:?}", lab.started());

    // The clock's process is lost while an ask waits: the ask is let go with the clock's permission. The next clock
    // makes nothing of it again, and takes away the mark of a turn that ended whole, and no other.
    lab.far.silent_after("claim");
    let mut run = lab.begin("lost-clock");
    lab.wake(&lab.builder, lab.own, Some("build"));
    lab.waits(&run, &phases);
    run.clock.lose();
    lab.far.let_go();
    let open = lab.marks();
    assert_eq!(open.len(), 1, "{open:?}");
    for (at, words) in &over {
        written(at, words, 0o600);
    }
    run.clock = lab.clock(&run.made.profile, "lost-clock-again.log");
    cut_short.push(run.order);
    lab.cut_short(run, &phases);
    assert_eq!(lab.marks(), open);

    // The serving host's process is lost while an ask waits, and opened again.
    lab.far.silent_after("claim");
    let run = lab.begin("lost-host");
    lab.wake(&lab.builder, lab.own, Some("build"));
    lab.waits(&run, &phases);
    lab.lose_host();
    lab.far.let_go();
    lab.serve();
    cut_short.push(run.order);
    lab.cut_short(run, &phases);

    // Each answered ask took its one unit, and the four that were let go hold theirs: nobody can tell their end.
    let asked = lab.far.phases().len();
    assert_eq!(lab.credits(), (asked - 4, 4));
    lab.returns(&[first, second], &cut_short);
}

#[test]
fn native_pair() {
    if let Some(root) = std::env::var_os(SERVES) {
        return serve(Path::new(&root));
    }
    if cfg!(target_os = "macos") {
        let lab = Lab::new(false);
        let order = lab.order("unavailable");
        lab.wake(&lab.builder, lab.own, Some("build"));
        let before = lab.applied();
        let mut clock = lab.clock(&order.profile, "unavailable.log");
        assert_eq!(clock.child.wait().unwrap().code(), Some(1));
        assert_eq!(clock.said().trim(), "clock.unavailable");
        assert_eq!(
            lab.applied_since(&before, talk::WAKE_TAKE, order.work.carrier),
            0
        );
        assert_eq!(lab.units(), 0);
        assert!(lab.far.phases().is_empty());
    } else {
        without_the_board();
        under_the_board();
    }
}

/// A builder whose check failed mends its edit and checks again in the same turn, and hands in the one commit that the
/// second check is of.
#[cfg(target_os = "linux")]
#[test]
fn a_failed_check_is_mended_and_checked_again() {
    let lab = Lab::new(false);
    let beside = format!("apples are red\n{BEFORE}");
    let wrong = json!({"op": "edit", "before": BEFORE, "after": beside});
    locked(&lab.far.script.first).insert("edit".into(), wrong.to_string());
    let run = lab.begin("mended");
    lab.wake(&lab.builder, lab.own, Some("build"));
    let phases = [
        "claim", "plan", "edit", "check", "edit", "check", "hand_in", "end",
    ];
    let left = lab.finished(run, &phases);
    assert_eq!(left.check, (Some(0), true, Some(EXPECT.into()), true));
    assert_eq!(left.ends, [End::Complete]);
}

/// A turn ends with a step that nobody answers and with words that do not stand, and its clock does not: it says of the
/// turn what is known of that last step, and serves the next wake.
#[cfg(target_os = "linux")]
#[test]
fn a_clock_outlives_a_step_that_meets_trouble() {
    let mut lab = Lab::new(false);
    let next = Next::default();
    let _way = lab.led_through(&next);
    let meets = |step, trouble| *locked(&next) = Some((step, trouble));

    // The serving host is lost in the middle of the first tool's step, and opened again.
    let host = lab.host.as_ref().unwrap().id();
    meets("native/", Trouble::HostLost(host));
    let mut run = lab.begin("lost-host");
    lab.wake(&lab.builder, lab.own, Some("build"));
    until("the host to be lost", || {
        let host = lab.host.as_mut().unwrap();
        host.try_wait().unwrap().is_some()
    });
    lab.lose_host();
    lab.serve();
    Lab::door_opens(&lab.owner_door, &lab.path("seats"));
    lab.ends_as(&mut run, "unknown", &CLEAN[..1]);
    lab.serves_on(run);

    // A word on the way is refused, and one is said with nobody told so.
    let words = [
        ("refused-word", Trouble::Refused, "failed"),
        ("lost-answer", Trouble::AnswerLost, "unknown"),
    ];
    for (name, trouble, outcome) in words {
        let aside = json!({"op": "say", "text": ASIDE}).to_string();
        locked(&lab.far.script.first).insert("claim".into(), aside);
        meets("/say/", trouble);
        let mut run = lab.begin(name);
        lab.wake(&lab.builder, lab.own, Some("build"));
        lab.ends_as(&mut run, outcome, &CLEAN[..1]);
        lab.serves_on(run);
    }

    // The last words of a turn are refused. Its task is the builder's by then, so the next wake is looked at and stays.
    meets("/close/", Trouble::Refused);
    let mut run = lab.begin("refused-end");
    lab.wake(&lab.builder, lab.own, Some("build"));
    lab.ends_as(&mut run, "failed", &CLEAN);
    lab.wake(&lab.builder, lab.own, Some("build"));
    until("a look at the next wake", || {
        assert!(run.clock.is_up(), "the clock is gone");
        run.clock.said().contains("native: BeforeTake: ")
    });
}
