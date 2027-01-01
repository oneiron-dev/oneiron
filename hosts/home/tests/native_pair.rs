//! Compare attached and native turns with real orders and receipts. A test child
//! serves the vault so it can die independently of the clock and the worker.
//! Only the remote model, attached harness and systemd are stand-ins.

#[path = "../src/inference.rs"]
mod inference;
#[allow(dead_code)]
#[path = "../src/native/mod.rs"]
mod native;

use core_gate::core_body::part_b::vault::{ReceiptsOrder, ReceiptsPage, ReceiptsRecordAsk};
use core_gate::types::ReceiptEnd;
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::rows::scope::{Moment, Place};
use host_home::linked;
use host_job_unit::{Backend, Cause, End as UnitEnd, Error as UnitError, Observation, Plan};
use host_node::detached::{Dispatch, Product};
use host_node::door;
use host_node::hook;
use host_node::native_job;
use host_node::outside::local_scope::{LocalScope, UNIT, UnitSpec};
use host_node::program::Units;
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{keys as gpu_keys, verbs as gpu};
use pack_model_routing::{keys as model_keys, verbs as model};
use pack_model_wire::Wire;
use pack_notes::{forms as note_forms, verbs as notes};
use pack_program::{forms as program_forms, verbs as program};
use pack_talk::forms::{End, ReadRoomArgs, RoomPage, TurnMark, TurnSeen};
use pack_talk::verbs as talk;
use pack_tasks::{forms as task_forms, verbs as tasks};
#[cfg(target_os = "linux")]
use proofs_host::native::StandInDoor;
use proofs_host::program::{
    Home, Seat, definition, note, now_ms, output, program_is, read, said, tagged, wait_for, with,
};
use proofs_host::seats::{CARRIER, Team};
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

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const SERVES: &str = "NATIVE_PAIR_SERVES";

const WAIT: Duration = Duration::from_secs(900);
const COMPUTE: u64 = 8 * WAIT.as_secs();
const LOOK: Duration = Duration::from_millis(50);
const CALM: Duration = Duration::from_secs(2);
const PASS: Duration = Duration::from_secs(8);
const KEY: &str = "made-up-login-9d41c7";
const MODEL: &str = "fam/alpha-1";
const REASON: &str = "the next wake's reason: check the ledger";

const FILE: &str = "src/pears.txt";
const BEFORE: &str = "pears are blue";
const AFTER: &str = "pears are green";
const COMMAND: &str = "sh check.sh";
const EXPECT: &str = "pears ok";
const CHECK: &str = "#!/bin/sh\ngrep -qx 'pears are green' src/pears.txt && echo 'pears ok'\n";
const BRANCH: &str = "row";
const ROUTE: &str = "builder";

const PLAN: &str = "Change the one word the check looks for.";
const RESULT: &str = "The pears are green and the check says so.";
const LAST: &str = "Done: the pears are green.";
const ASIDE: &str = "The other file stays as it is.";

const ENTRY: &str = "#!/bin/sh\nwhile [ ! -d handed ]; do sleep 0.05; done\ncp handed/* .\n";

const CLEAN: [&str; 6] = ["claim", "plan", "edit", "check", "hand_in", "end"];

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.native_pair"), &[label.as_bytes()])
}

fn since_epoch(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).unwrap().as_millis() as u64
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

fn git(at: &Path, args: &[&str]) -> String {
    let settings = [
        "user.name=F",
        "user.email=f@example.invalid",
        "commit.gpgsign=false",
    ];
    let mut git = Command::new("git");
    git.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_AUTHOR_DATE", "2026-01-02T03:04:05Z")
        .env("GIT_COMMITTER_DATE", "2026-01-02T03:04:05Z")
        .current_dir(at)
        .args(settings.iter().flat_map(|setting| ["-c", setting]))
        .args(args);
    said(git.output().unwrap()).trim_end().to_owned()
}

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

#[derive(Default)]
struct Script {
    service: OnceLock<Weak<Service>>,
    first: Mutex<BTreeMap<String, String>>,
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

fn phase_of(ask: &Seen) -> String {
    let ask: Value = serde_json::from_slice(&ask.body).unwrap();
    let words = ask["messages"].to_string();
    let (_, phase) = words
        .rsplit_once("THE PHASE NOW: ")
        .expect("an ask names its phase");
    phase.split('.').next().unwrap().to_string()
}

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
        [&at("vault"), &at("keys")],
        &[
            "--seats",
            &at("seats"),
            "--local-scope",
            &at("native/scope.json"),
        ],
    );
    eprintln!("the serving host ended: {ended:?}");
}

const INPUT: &str = "the order's one input\n";
const LEAD: &str = "\
    memory.read model.offers tasks.get tasks.brief tasks.dispatch notes.create \
    gpu.workload.pin gpu.order.authorize gpu.order.read gpu.order.by_key gpu.order.bound \
    gpu.order.for_ticket gpu.output.read gpu.order.status gpu.result.read gpu.report.page \
    gpu.report.ack talk.turn.post talk.read.room";
const RESIDENT: &str = "\
    memory.read agentdef.seat_of agentdef.get talk.read.room talk.turn.post \
    notes.list notes.find notes.create gpu.report.page codemode.execute";
const BUILDER: &str = "\
    memory.read notes.list tasks.get tasks.brief tasks.list tasks.tries tasks.questions tasks.take \
    program.run program.read program.hand_in program.landing codemode.execute \
    gpu.order.for_ticket model.offers model.attempt.free.unkept";

fn person(seat: &Seat) -> Id {
    read(&seat.id)
}

fn record(seat: &Seat, company: &str, place: Place, room: Id) {
    let key = json!(seat.key().public());
    let person = person(seat).to_hex();
    let room = room.to_hex();
    let place = json!(place);
    let words =
        format!("company={company}\nperson={person}\nroom={room}\nplace={place}\nkey={key}\n");
    written(&seat.folder.with_added_extension("made"), &words, 0o600);
}

fn team(home: &Home, place: Place, company: &str, kinds: &[&str]) -> (Seat, Seat, Id) {
    let at = json!(place);
    for kind in kinds {
        let args = json!({"kind":kind,"name":kind,"level":"vault","extraction":"allowed",
            "retention":"durable","archive_after_days":null});
        home.owner_at(&at, "notes.kind.register", args);
    }
    let [lead, carrier] = ["lead", "carrier"].map(|role| home.seat(&format!("{role}-{company}")));
    let room = read(&home.room_at(&at, &[&lead, &carrier]).id);
    for seat in [&lead, &carrier] {
        record(seat, company, place, room);
    }
    let powers: Vec<_> = CARRIER.split_whitespace().collect();
    home.give_at(&at, carrier.holder(), &powers, json!("Ordinary"));
    (lead, carrier, room)
}

fn routes(home: &Home, far: &Far) {
    let host = far.service.address().to_string();
    let account = id("account");
    let login = home.keeps_login(account, &host, Wire::Chat.serve().as_str(), false, KEY);
    home.set("wire_chat.servers",tagged(&json!({"orchard":{
        "url":format!("http://{host}/team/v1"), "transport":"sse", "login":login,"account":account
    }})));
    home.owner(
        "model.provider.put",
        json!({
            "name":"orchard","filler":"wire_chat","locality":"OwnServer","host":host,
            "base_path":"/team/v1","login":{"login":login,"account":account},
            "codecs":{"Generate":"openai.chat"},"requests_a_minute":0,
            "cache":{"warm_secs":0,"long_warm_secs":0,"blocks":0},"prepaid":false,
            "sends_output_cap":true,"max_output_tokens":0
        }),
    );
    home.owner(
        "model.model.put",
        json!({
            "id":MODEL,"kinds":["Generate"],"takes_images":false,"takes_audio":false,
            "context_tokens":200_000,"max_output_tokens":4_096,"descriptions":[MODEL,"","",""],
            "scores":[],"retires_at":null, "abilities":["Streaming"],
            "prices":{"input":0,"output":0,"cache_read":0,"cache_write":0,"image":0,
                "audio_in_second":0,"audio_out_second":0}
        }),
    );
    home.owner(
        "model.offer.put",
        json!({
            "name":"orchard-alpha", "model":MODEL,"provider":"orchard","wire_model":"alpha",
            "kinds":["Generate"],"paid":"Plan"
        }),
    );
    home.set(
        model_keys::ROLES.as_str(),
        tagged(&json!({"build.hard":["orchard-alpha"]})),
    );
    for key in [
        model_keys::HEALTH_REST_FIRST_SECS,
        model_keys::HEALTH_REST_LONGEST_SECS,
    ] {
        home.set(key.as_str(), json!({"Int":1}));
    }
    home.owner_raw(&home.place, model::HERE_REPORT.as_str(), &());
    home.machine.at(now_ms());
    home.sign(
        "home-policy",
        vec![
            home.limit_on(["linux-scope", "ComputeSeconds", "second"], None, COMPUTE),
            home.limit_on(["orchard", "Credit", "plan.ask"], None, 64),
        ],
    );
}

struct Applied(BTreeMap<(Name, Id), usize>);

impl Applied {
    fn count(&self, verb: Name, who: Id) -> usize {
        self.0.get(&(verb, who)).copied().unwrap_or(0)
    }

    fn since(&self, before: &Self, verb: Name, who: Id) -> usize {
        self.count(verb.clone(), who) - before.count(verb, who)
    }
}

#[cfg(target_os = "linux")]
enum Trouble {
    HostLost(u32),
    Refused,
    AnswerLost,
}

#[cfg(target_os = "linux")]
type Next = Arc<Mutex<Option<(&'static str, Trouble)>>>;

struct Lab {
    far: Far,
    host: Option<Child>,
    home: Home,
    vault: Id,
    machine: Id,
    orders: Place,
    orders_room: Id,
    own: Place,
    own_room: Id,
    compute: Id,
    credit: Id,
    pine: Team,
    builder: Seat,
    helper: Seat,
    resident: Value,
    stops: BTreeMap<Place, Id>,
}

impl Drop for Lab {
    fn drop(&mut self) {
        self.stop_host();
        for unit in fs::read_dir(self.home.file("units"))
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
                let said = fs::read_to_string(self.home.file(log)).unwrap_or_default();
                let from = said.lines().count().saturating_sub(60);
                let last: Vec<&str> = said.lines().skip(from).collect();
                eprintln!("the end of {log}:\n{}", last.join("\n"));
            }
        }
    }
}

impl Lab {
    fn door_opens(owner: &Path, seats: &Path) {
        until("the door", || {
            UnixStream::connect(owner).is_ok() && UnixStream::connect(seats).is_ok()
        });
    }

    fn stop_host(&mut self) {
        let Some(mut host) = self.host.take() else {
            return;
        };
        let _ = door::ask(&self.home.door, "stop", &json!({}));
        let began = Instant::now();
        while matches!(host.try_wait(), Ok(None)) {
            if began.elapsed() > WAIT {
                let _ = host.kill();
            }
            thread::sleep(LOOK);
        }
    }

    fn lose_host(&mut self) {
        let mut host = self.host.take().expect("the host is up");
        host.kill().unwrap();
        host.wait().unwrap();
    }

    fn serve(&mut self) {
        let log = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.home.file("host.log"))
            .unwrap();
        let host = Command::new(std::env::current_exe().unwrap())
            .args(["native_pair", "--exact", "--nocapture", "--test-threads=1"])
            .env(SERVES, self.home.machine.folder())
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap();
        self.host = Some(host);
        Self::door_opens(&self.home.door, &self.home.seats);
    }

    #[cfg(target_os = "linux")]
    fn led_through(&mut self, next: &Next) -> StandInDoor {
        let (vault, next) = (self.home.seats.clone(), next.clone());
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
        self.home.seats = way.door.clone();
        way
    }

    fn owner_raw<A: Serialize, O: DeserializeOwned>(
        &self,
        place: Option<Place>,
        verb: &Name,
        args: &A,
    ) -> O {
        let reply = self.home.owner_raw(&json!(place), verb.as_str(), args);
        let bytes = hex::decode_vec(reply["output_raw"].as_str().unwrap()).unwrap();
        proofs_host::decode(&bytes)
    }

    fn note(&self, place: Place, title: &str, tag: &str) -> Id {
        let args = note("observation", title, title, &[tag]);
        read(&self.home.owner_at(&json!(place), "notes.create", args)["note"])
    }

    fn resume(&mut self, place: Place) {
        let word = self.note(place, "resumed", "wake-pause");
        self.stops.insert(place, word);
    }

    fn pause(&self, place: Place) {
        self.note(place, "paused", "wake-pause");
    }

    fn new(board: bool) -> Self {
        program_is(PROGRAM);
        let mut home = Home::of_its_own(&[
            "talk",
            "notes",
            "tasks",
            "model",
            "wire_chat",
            "budget",
            "linux-scope",
            "gpu",
            "agentdef",
            "program",
            "codemode",
        ]);
        if board {
            home.install("board");
            use pack_context_board::keys::{START_DEADLINE_MS, START_RANK_MS};
            for limit in [START_DEADLINE_MS, START_RANK_MS] {
                home.set(limit.as_str(), json!({"Int":60_000}));
            }
        }
        for name in [
            "home",
            "native",
            "new-own",
            "mirror",
            "mirror/bin",
            "mirror/data",
            "state",
            "scratch",
            "units",
        ] {
            folder(&home.file(name));
        }
        fs::write(home.file("mirror/bin/worker"), ENTRY).unwrap();
        fs::write(home.file("mirror/data/in.txt"), INPUT).unwrap();

        let [orders, own] = ["orders", "own"].map(|name| Place::whole_world(id(name)));
        home.never_ask();
        home.place = json!(orders);
        let (lead, carrier, orders_room) = team(&home, orders, "pine", &["plan"]);
        let compute = read(&home.opens_line("ComputeSeconds", "second", COMPUTE));
        let credit = read(&home.opens_line("Credit", "plan.ask", 64));
        let far = Far::start();
        routes(&home, &far);
        let maxima = |line: Id, max| json!({(line.to_hex()): max});
        home.member(&lead);
        let grant = home.grant_of(&lead, LEAD, maxima(compute, COMPUTE));
        let pine = Team {
            lead,
            carrier,
            room: json!(orders_room),
            grant,
        };
        home.give(
            json!(pack_holder(&pack_gpu_jobs::PACK)),
            &["tasks.get", "tasks.brief", "memory.read", "model.offers"],
        );

        // Stagger two loops that each write a dozen durable records on a pass.
        let every = |delay: Duration| Trigger::Every {
            period_ms: PASS.as_millis() as u64,
            first: Some(Moment(now_ms() + delay.as_millis() as u64)),
        };
        home.runs_jobs(&every(PASS), &every(PASS + PASS / 2));
        home.set(
            gpu_keys::OFFER_STALE_AFTER_MS.as_str(),
            json!({"Int":30_000}),
        );
        let from = format!("{}:*:*:*", orders.world.to_hex());
        home.set(
            "talk.carry",
            tagged(&json!({(from):{
                "room":orders_room, "lead":pine.lead.id,
                "handlers":{"job":{"via":"ticket","accepts":["job"]}}
            }})),
        );

        // Revoke the admission grant and bind the resident to exactly these two places.
        home.place = json!(own);
        for kind in ["plan", "result"] {
            home.notes_of(kind, kind);
        }
        let names: BTreeSet<_> = RESIDENT
            .split_whitespace()
            .chain(BUILDER.split_whitespace())
            .collect();
        let dials = json!([{"key":"loop.act","value":{"Text":"one_action_a_step"}}]);
        let mut fields = definition(&names.into_iter().collect::<Vec<_>>(), dials);
        fields["description"] = json!("a builder of one task at a time");
        fields["instructions"] = json!("You build what the task's brief asks, no more.");
        fields["models"] = json!([MODEL]);
        let (builder, resident) = home.resident("lead-cedar", fields);
        let helper = home.seat("carrier-cedar");
        let own_room = read(&home.room(&[&builder, &helper]));
        home.grant_of(&helper, CARRIER, json!({}));
        home.grant_of(&builder, RESIDENT, json!({}));
        record(&builder, "cedar", own, own_room);
        record(&helper, "cedar", own, own_room);
        home.place = json!(orders);
        home.grant_of(&builder, BUILDER, maxima(credit, 64));

        let mut lab = Self {
            vault: read(&home.status["vault"]),
            machine: home.machine_id(),
            home,
            host: None,
            far,
            orders,
            orders_room,
            own,
            own_room,
            compute,
            credit,
            pine,
            builder,
            helper,
            resident,
            stops: BTreeMap::new(),
        };
        lab.clock_world(own);
        lab.resume(orders);
        lab.resume(own);
        lab.home.stop();
        protected(&lab.home.file("native/scope.json"), &json!(lab.scope()));
        lab.serve();
        lab
    }

    fn clock_world(&self, place: Place) {
        self.home.set(
            "talk.wake.clock",
            tagged(&json!({
                (place.world.to_hex()):{"gap_s":1,"per_hour":16,"deadline_s":WAIT.as_secs()}
            })),
        );
    }

    fn scope(&self) -> LocalScope {
        LocalScope {
            machine: self.machine,
            place: self.orders,
            room: self.orders_room,
            lead: person(&self.pine.lead),
            mirror: self.home.file("mirror"),
            state: self.home.file("state"),
            scratch: self.home.file("scratch"),
            account: "worker-acct".into(),
            line: self.compute,
            unit: Name::new("second"),
        }
    }

    fn units(&self) -> usize {
        fs::read_dir(self.home.file("units")).unwrap().count()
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
        door::ask(&self.home.door, "call", &ask).unwrap()["result"]["output"].take()
    }

    fn applied(&self) -> Applied {
        let mut applied = BTreeMap::new();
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
                return Applied(applied);
            }
        }
    }
}

struct Work {
    builder: Id,
    carrier: Id,
    place: Place,
    room: Id,
    task: Id,
    repo: PathBuf,
    base: String,
}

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

struct Running {
    made: Ordered,
    order: Id,
    clock: Clock,
    asks: usize,
    units: usize,
    turns: usize,
    applied: Applied,
}

#[derive(Debug, PartialEq)]
struct Left {
    base: String,
    tree: String,
    check: (Option<i32>, bool, Option<String>, bool),
    handed_in: (String, String, bool),
    task: task_forms::TaskState,
    notes: Vec<(String, String)>,
    ends: Vec<End>,
    applied: [usize; 3],
}

impl Lab {
    fn work(&self, name: &str, [builder, carrier]: [Id; 2], place: Place, room: Id) -> Work {
        let (repo, base) = fresh_copy(&folder(&self.home.file(name)));
        let mut create = task_forms::CreateArgs::line("Make the pears green");
        create.brief.objective = format!("Make {FILE} say what the check looks for.");
        create.brief.limits = vec![format!("Write {FILE} and nothing else.")];
        create.brief.done_means = vec![COMMAND.into(), EXPECT.into()];
        let made = self.home.owner("tasks.create", json!(create));
        let task = read(&made["task"]);
        let gives = json!({"gives": [{"task": task, "to": builder}]});
        self.home.by(&self.pine.lead, "tasks.dispatch", gives);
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

    fn order(&self, name: &str) -> Ordered {
        let people = [&self.builder, &self.helper].map(person);
        let work = self.work(name, people, self.own, self.own_room);
        let task = work.task;
        let assignment: DispatchSeen = read(&self.home.dispatched(&self.pine.lead, &json!(task)));
        let input = fs::read(self.home.file("mirror/data/in.txt")).unwrap();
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
        let pinned: WorkloadRef = self.home.typed(
            &self.pine.lead,
            &self.home.place,
            gpu::WORKLOAD_PIN.as_str(),
            &pin,
        );
        let ticket = id(&format!("ticket {name}"));
        let reference = format!("ticket:{}", ticket.to_hex());
        let request = read(&self.home.asks_for(&self.pine.lead, "job", &reference));
        let longest = WAIT.as_millis() as u64;
        let dispatch = Dispatch {
            ticket,
            target: ReturnPath {
                place: self.orders,
                room: self.orders_room,
                request,
                task: assignment.task,
                dispatch: assignment.given,
                lead: person(&self.pine.lead),
                carrier: person(&self.pine.carrier),
                grant: read(&json!(self.pine.grant)),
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
        let ticket: JobTicket = read(&self.home.chosen(&self.pine, &json!(dispatch)));
        let files = folder(&self.home.file(&format!("native/{name}")));
        let write = |file: &str, words: Value| protected(&files.join(file), &words);
        let stops: Vec<_> = self.stops.iter().collect();
        let order = write(
            "order.json",
            json!({
                "scope": self.home.file("native/scope.json"), "dispatch": dispatch, "ticket": ticket,
                "spec": spec, "stops": stops,
                "work": {
                    "place": work.place, "repo": work.repo, "base": work.base, "branch": BRANCH,
                    "file": FILE, "command": COMMAND, "expect": EXPECT, "route": ROUTE,
                },
            }),
        );
        let seats = json!({
            "vault":self.vault,"place":self.own,"room":self.own_room,
            "lead":self.builder.id,"carrier":self.helper.id,
        });
        let native = json!({"role":"native","entries":["build"],"order":order});
        let bound = write("ticket.json", with(&seats, native));
        let resident = write("resident.json", self.resident.clone());
        let assignment = write(
            "assignment.json",
            json!({
                "table": self.orders, "task": task, "builder": self.builder.id,
                "revision": ticket.assignment.revision,
                "digest": hex::encode(&ticket.assignment.digest),
            }),
        );
        let entry = json!({
            "name": "build", "when": "one task of the table", "args": ["--model", MODEL],
        });
        let profile = json!({
            "seats": self.home.seats, "carrier_key": self.helper.folder,
            "new": self.home.file("new-own"), "lead_key": self.builder.folder, "entries": [entry],
            "native": {"ticket": bound, "resident": resident, "assignment": assignment},
        });
        let profile = write("profile.json", with(&seats, profile));
        Ordered {
            work,
            ticket,
            profile,
        }
    }

    fn attached_profile(
        &self,
        name: &str,
        [lead, carrier]: [&Seat; 2],
        (place, room): (Place, Id),
        harness: &Path,
    ) -> PathBuf {
        let new = folder(&self.home.file(&format!("new-{name}")));
        let env = json!({
            "ONEIRON_DOOR": &self.home.seats, "ONEIRON_PLACE": json!(place).to_string(),
            "ONEIRON_ROOM": room.to_hex(), "ONEIRON_HARNESS": "claude-code",
            "ONEIRON_MODEL": "unknown",
        });
        let server = json!({
            "command": PROGRAM, "args": ["--as", &lead.folder, "mcp"], "env": env,
        });
        let mcp = json!({"mcpServers": {"oneiron": server}});
        fs::write(new.join(".mcp.json"), mcp.to_string()).unwrap();
        protected(
            &self.home.file(&format!("native/{name}.json")),
            &json!({
                "vault": self.vault, "place": place, "room": room,
                "lead": lead.id, "carrier": carrier.id,
                "seats": self.home.seats, "carrier_key": carrier.folder, "lead_key": lead.folder,
                "new": new, "program": PROGRAM, "harness": harness, "resume": "fixed-session",
                "receivers": [],
            }),
        )
    }

    fn clock(&self, profile: &Path, name: &str) -> Clock {
        let log = self.home.file(name);
        let child = Command::new(PROGRAM)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.home.file("home"))
            .args(["host", "clock"])
            .arg(profile)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(fs::File::create(&log).unwrap())
            .spawn()
            .unwrap();
        Clock { child, log }
    }

    fn journal(&self, place: Place) -> Vec<Value> {
        let clocks = self.home.file("home/.oneiron/clock");
        let of_vault = clocks.join(self.vault.to_hex());
        let journal = of_vault.join(place.world.to_hex()).join("events.jsonl");
        let events = fs::read_to_string(journal).unwrap_or_default();
        events
            .lines()
            .filter_map(|event| serde_json::from_str(event).ok())
            .collect()
    }

    fn stopped(&self, place: Place) -> bool {
        self.journal(place).iter().any(|event| {
            let stopped = |outcome: &str| outcome.starts_with("stopped") || outcome == "silent";
            event["kind"] == "end" && event["outcome"].as_str().is_some_and(stopped)
        })
    }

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

    fn wake(&self, seat: &Seat, place: Place, entry: Option<&str>) {
        let entry = entry.map(|entry| format!("wake-entry:{entry}"));
        let title = format!("wake not before {}", now_ms() / 1000);
        let mut tags = vec!["wake"];
        tags.extend(entry.as_deref());
        let mut args = note("plan", &title, REASON, &tags);
        args["source"] = json!("Observed");
        output(self.home.call_as(seat, &json!(place), "notes.create", args));
    }

    fn bind(&self, name: &str) -> Running {
        let made = self.order(name);
        let order = native_job::order_id_for_ticket(&made.ticket);
        let key = native_job::attempt_key_for(order, 1);
        let (asks, units) = (self.far.phases().len(), self.units());
        let turns = self.turns(self.own, self.own_room).len();
        let applied = self.applied();
        let clock = self.clock(&made.profile, &format!("{name}.log"));
        until("the order to be bound to its entry", || {
            native_job::read_exchanges(&self.scope(), person(&self.pine.lead), key).is_ok()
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

    fn redeem(&self, name: &str) -> Running {
        let run = self.bind(name);
        let placed = self.home.placed(&self.pine, &json!(run.made.ticket));
        assert_eq!(placed, json!(run.order));
        run
    }

    fn start(&self, name: &str) -> Running {
        let run = self.redeem(name);
        self.wake(&self.builder, self.own, Some("build"));
        run
    }

    fn stalled(&self, name: &str, phases: &[&str]) -> Running {
        let [.., after, _] = phases else {
            panic!("a pause needs two phases")
        };
        self.far.silent_after(after);
        let run = self.start(name);
        until("the ask that waits", || {
            let said = run.clock.said();
            assert!(!said.contains("did not end whole"), "it is over: {said}");
            self.asked(&run) == phases
        });
        run
    }

    fn asked(&self, run: &Running) -> Vec<String> {
        self.far.phases().split_off(run.asks)
    }

    fn nothing_runs(&self, run: &Running, takes: usize, why: &str) {
        thread::sleep(PASS + CALM);
        assert_eq!(self.asked(run), CLEAN[..0], "{why}: no ask");
        assert_eq!(self.units(), run.units, "{why}: no unit");
        let turns = self.turns(self.own, self.own_room);
        assert_eq!(turns.len(), run.turns, "{why}: no turn");
        assert_eq!(self.takes(run), takes, "{why}: wakes taken");
    }

    fn takes(&self, run: &Running) -> usize {
        self.applied()
            .since(&run.applied, talk::WAKE_TAKE, run.made.work.carrier)
    }

    fn ended(&self, run: &Running) -> Option<i64> {
        let mut status = Value::Null;
        until_seen(CALM, "the order's end", || {
            status = self.status(run.order);
            status["phase"] == "Ended"
        });
        assert_eq!(self.units(), run.units + 1, "one unit: {status}");
        status["latest"]["end"]["exit"].as_i64()
    }

    fn finished(&self, run: Running, phases: &[&str]) -> Left {
        assert_eq!(self.ended(&run), Some(0), "the entry ended by itself");
        assert_eq!(self.asked(&run), phases);
        // The default hand-in policy needs no review.
        let waiting = self
            .home
            .owner_at(&Value::Null, "checkin.open_asks", Value::Null);
        assert_eq!(waiting, json!([]));
        self.product_is_the_hand_in(&run);
        self.left(&run.made.work, &run.applied, run.turns)
    }

    fn product_is_the_hand_in(&self, run: &Running) {
        let seen = |name: Option<&str>, len: u64| -> OutputsSeen {
            let ask = OutputAsk {
                order: run.order,
                n: 1,
                name: name.map(String::from),
                from: 0,
                len,
            };
            self.home.typed(
                &self.pine.lead,
                &self.home.place,
                gpu::OUTPUT_READ.as_str(),
                &ask,
            )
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
        let hand_ins = self
            .applied()
            .since(&run.applied, program::HAND_IN, work.builder);
        assert_eq!(hand_ins, 0);
        // An ask nobody can tell the end of rests its route, for a second here. The Owner puts it back for the next
        // order; the job pack goes by the rest's own end, whatever the Owner put back, so that is waited for too.
        let back = json!({
            "verb": model::COOLDOWN_CLEAR, "args": {"name": "orchard-alpha"}, "place": self.orders,
        });
        until_seen(CALM, "the route's rest", || {
            let mut request = back.clone();
            request["call"] = json!(door::fresh_name());
            let ask = || self.home.ask("call", request.clone())["result"]["answer"].take();
            let answer = ask();
            if answer != "held" {
                return answer == "done";
            }
            self.home.confirm_the_open_ask();
            wait_for("the confirmed call", || {
                Some(ask()).filter(|answer| answer != "held")
            }) == "done"
        });
        thread::sleep(CALM);
    }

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
        let after = self.applied();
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
                after.since(before, talk::WAKE_TAKE, work.carrier),
                after.since(before, tasks::TAKE, work.builder),
                after.since(before, program::HAND_IN, work.builder),
            ],
        }
    }

    fn returns(&self, finished: &[Id], cut_short: &[Id]) {
        self.clock_world(self.orders);
        let harness = written(&self.home.file("no-harness"), "#!/bin/sh\nexit 0\n", 0o700);
        let seats = [&self.pine.lead, &self.pine.carrier];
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
            assert_eq!(by, (person(&self.pine.carrier), End::Complete));
            assert_eq!(end.row.addressed_to, vec![person(&self.pine.lead)]);
        }
        assert_eq!(
            self.applied()
                .count(talk::TURN_JOB_END, person(&self.pine.carrier)),
            orders.len()
        );
    }

    fn credits(&self) -> (usize, usize) {
        let line = self
            .home
            .owner_at(&Value::Null, "line.read", json!({"line": self.credit}));
        let of = |count: &str| line[count].as_u64().unwrap() as usize;
        (of("spent"), of("held"))
    }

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

    fn framed(&self, turn: &TurnSeen) -> bool {
        let receipts = self.builder.folder.join("start-receipts");
        receipts
            .join(format!("{}.json", turn.turn.to_hex()))
            .exists()
    }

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
            let args = with(
                &note(kind, kind, text, &[]),
                json!({"about":[work.task],"source":"Generated"}),
            );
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
                quoted(self.home.file("harness.log").to_str().unwrap())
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
        written(&self.home.file("harness"), &script.join("\n"), 0o700)
    }
}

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

fn attached(lab: &Lab, name: &str) -> Option<Left> {
    let kit = Place::whole_world(id(name));
    let (builder, carrier, room) = team(&lab.home, kit, name, &["plan", "result"]);
    for place in [kit, lab.orders] {
        lab.home.member_at(&builder, &json!(place));
    }
    lab.note(kit, "resumed", "wake-pause");
    lab.clock_world(kit);
    let people = [&builder, &carrier].map(person);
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
    let run = lab.redeem("clean");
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

fn under_the_board() {
    let mut lab = Lab::new(true);
    let run = lab.start("clean");
    let first = run.order;
    let clean = lab.finished(run, &CLEAN);
    let turns = lab.turns(lab.own, lab.own_room);
    assert!(lab.framed(&turns[0]), "the Board frames its opening");

    // Stopped before its wake is taken, the order runs nothing; and the Owner's new word lets the place's wakes go on,
    // not an order that was stopped.
    let run = lab.redeem("stopped");
    lab.pause(lab.own);
    lab.wake(&lab.builder, lab.own, Some("build"));
    lab.nothing_runs(&run, 0, "the wakes of its place are stopped");
    lab.resume(lab.own);
    lab.nothing_runs(&run, 0, "a stopped order stays stopped");
    drop(run);

    // The wake is still there for the next order. Its builder says a word on the way, in the same turn and phase.
    let aside = json!({"op": "say", "text": ASIDE}).to_string();
    locked(&lab.far.script.first).insert("plan".into(), aside);
    let run = lab.redeem("speaks");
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
    let phases = ["claim", "plan", "edit"];
    let run = lab.stalled("paused", &phases);
    lab.pause(lab.orders);
    lab.far.let_go();
    let mut cut_short = vec![run.order];
    lab.cut_short(run, &phases);
    assert!(lab.marks().is_empty(), "paused: {:?}", lab.started());
    lab.resume(lab.orders);

    // The order is taken back while an ask waits.
    let phases = ["claim", "plan"];
    let run = lab.stalled("cancelled", &phases);
    let cancel = CancelArgs {
        order: run.order,
        why: pack_gpu_jobs::words::CANCELLED,
        key: None,
    };
    let _: OrderOutcome = lab.home.typed(
        &lab.pine.lead,
        &lab.home.place,
        gpu::ORDER_CANCEL.as_str(),
        &cancel,
    );
    lab.far.let_go();
    cut_short.push(run.order);
    lab.cut_short(run, &phases);
    assert!(lab.marks().is_empty(), "cancelled: {:?}", lab.started());

    // The clock's process is lost while an ask waits: the ask is let go with the clock's permission. The next clock
    // makes nothing of it again, and takes away the mark of a turn that ended whole, and no other.
    let mut run = lab.stalled("lost-clock", &phases);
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
    let run = lab.stalled("lost-host", &phases);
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
            lab.applied()
                .since(&before, talk::WAKE_TAKE, order.work.carrier),
            0
        );
        assert_eq!(lab.units(), 0);
        assert!(lab.far.phases().is_empty());
    } else {
        without_the_board();
        under_the_board();
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_failed_check_is_mended_and_checked_again() {
    let lab = Lab::new(false);
    let beside = format!("apples are red\n{BEFORE}");
    let wrong = json!({"op": "edit", "before": BEFORE, "after": beside});
    locked(&lab.far.script.first).insert("edit".into(), wrong.to_string());
    let run = lab.start("mended");
    let phases = [
        "claim", "plan", "edit", "check", "edit", "check", "hand_in", "end",
    ];
    let left = lab.finished(run, &phases);
    assert_eq!(left.check, (Some(0), true, Some(EXPECT.into()), true));
    assert_eq!(left.ends, [End::Complete]);
}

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
    let mut run = lab.start("lost-host");
    until("the host to be lost", || {
        let host = lab.host.as_mut().unwrap();
        host.try_wait().unwrap().is_some()
    });
    lab.lose_host();
    lab.serve();
    Lab::door_opens(&lab.home.door, &lab.home.file("seats"));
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
        let mut run = lab.start(name);
        lab.ends_as(&mut run, outcome, &CLEAN[..1]);
        lab.serves_on(run);
    }

    // The last words of a turn are refused. Its task is the builder's by then, so the next wake is looked at and stays.
    meets("/close/", Trouble::Refused);
    let mut run = lab.start("refused-end");
    lab.ends_as(&mut run, "failed", &CLEAN);
    lab.wake(&lab.builder, lab.own, Some("build"));
    until("a look at the next wake", || {
        assert!(run.clock.is_up(), "the clock is gone");
        run.clock.said().contains("native: BeforeTake: ")
    });
}
