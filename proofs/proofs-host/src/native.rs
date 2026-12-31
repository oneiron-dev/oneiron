//! The house of a resident lead: a vault served by the program ([`Home`]), the lead P with its folder `NEW` and the kit
//! in it, the carrier P that wakes it, and another company Q beside them. What runs for the lead is a stand-in harness
//! ([`House::harness`]) that calls the kit's own MCP server; the clock's journal is read as the clock writes it
//! ([`House::events`]).
//!
//! ```text
//! let Some(house) = in_a_house(module_path!(), "native_wake", &[]) else { return };
//! house.limits(1, 20, 60);
//! house.control("resumed");
//! house.timer(1, &[]);
//! ```
//!
//! The seats and their records are what `tools/m3` leaves of a company, but for its place: the clock serves a whole
//! world, and the tools give a company a project.

use crate::output_of;
use crate::program::{
    Home, PATIENCE, Seat, counters, definition, kit_env, now_ms, output, program, script, wait_for,
    with,
};
use core_gate::core_body::part_b::vault::{ReceiptsOrder, ReceiptsPage, ReceiptsRecordAsk};
use core_pack_api::base::hex;
use core_pack_api::rows::scope::Moment;
use host_node::door;
use serde_json::{Value, json};
use std::ffi::OsStr;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tempfile::NamedTempFile;

/// What the carrier may do: the powers of `tools/m3/carrier.sh`.
const CARRIES: [&str; 3] = ["talk.wake.read", "talk.wake.take", "talk.turn.job_end"];

/// The stand-in harness. It reads `plan` beside itself (`{"mode", "nonce", "answer"}`), writes to `trace` what it was
/// started with, writes a note titled with the nonce through the kit's MCP server, and says the answer. In the mode
/// `hold` it waits for the file `finish` first. In the mode `tree` it calls no MCP server and says nothing: right after
/// its row `start` it installs its SIGTERM handler and forks a child that leaves its session (the row `detached`), and
/// both hear TERM and stay.
const HARNESS: &str = r#"#!/usr/bin/python3 -I
import json, os, pathlib, signal, subprocess, sys, time
root = pathlib.Path(__file__).parent
plan = json.loads((root/'plan').read_text())
def trace(event, **details):
    row = dict(event=event, at=time.monotonic_ns()//1000000, pid=os.readlink('/proc/self'), nonce=plan['nonce'], **details)
    with open(root/'trace', 'ab', buffering=0) as f:
        f.write((json.dumps(row)+'\n').encode())
trace('start', cwd=os.getcwd(), argv=sys.argv[1:], stdin=sys.stdin.read(), env=dict(os.environ), session=os.environ['ONEIRON_SESSION'])
if plan['mode'] == 'tree':
    signal.signal(signal.SIGTERM, lambda sig, frame: trace('term'))
    if not os.fork():
        os.setsid()
        trace('detached')
    while True: signal.pause()
server = json.loads(pathlib.Path('.mcp.json').read_text())['mcpServers']['oneiron']
p = subprocess.Popen([server['command']] + server['args'], env={**os.environ, **server['env']},
                     stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
def rpc(method, params, i=None):
    print(json.dumps(dict(jsonrpc='2.0', method=method, params=params, **({'id': i} if i else {}))), file=p.stdin, flush=True)
    if i: return json.loads(p.stdout.readline())['result']
rpc('initialize', dict(protocolVersion='2025-06-18', capabilities={}, clientInfo=dict(name='stand-in', version='1')), 1)
rpc('notifications/initialized', {})
note = dict(kind='decision', title=plan['nonce'], text='from the harness', tags=['audit'], about=[], source='Observed',
            overrides=dict(extraction=None, level=None, retention=None, archive_after_days=None), written_from=[], origin=None)
result = rpc('tools/call', dict(name='notes_create', arguments=dict(args=note)), 2)
assert not result.get('isError'), result
body = json.loads(result['content'][0]['text'])
p.stdin.close()
assert p.wait() == 0
trace('mcp', actor=body['receipt']['actor']['id'], note=body['output']['note'])
while plan['mode'] == 'hold' and not (root/'finish').exists(): time.sleep(.01)
print(plan['answer'], flush=True)
trace('exit')
"#;

/// One company of the house: its lead, its room and its place.
pub struct Company {
    pub lead: Seat,
    pub room: Value,
    pub place: Value,
}

/// A house with its vault open.
pub struct House {
    pub vault: Home,
    pub p: Company,
    pub q: Company,
    pub carrier: Seat,
    /// The HOME of the clocks and turns.
    home: PathBuf,
}

/// How long a test may take in a process of its own ([`in_a_house`]). What it waits for there ends by itself after
/// [`PATIENCE`] and says what it was: this is for a wait that does not, and wide enough for a loaded machine.
const RUN_AGAIN_DEADLINE: Duration = Duration::from_secs(10 * PATIENCE.as_secs());

/// Runs the test `test` of the module `module` in a process of its own with this environment, whose HOME is a house's:
/// the clock and the turn read HOME from their process. In that process it gives the house; in the one that started
/// it, `None` once the test passed there, and each line of that process that begins with `told: ` (a time it measured)
/// is printed again. The house's host has the step profile on where this environment has (`door::STEP_PROFILE_VAR`).
/// A process that has not ended after `RUN_AGAIN_DEADLINE` is killed, and the test fails with what it printed.
pub fn in_a_house(module: &str, test: &str, env: &[(&str, &str)]) -> Option<House> {
    in_a_house_within(module, test, env, RUN_AGAIN_DEADLINE)
}

/// [`in_a_house`] with a deadline of the test's own.
pub fn in_a_house_within(
    module: &str,
    test: &str,
    env: &[(&str, &str)],
    deadline: Duration,
) -> Option<House> {
    const HERE: &str = "PROOFS_HOUSE";
    if std::env::var_os(HERE).is_some() {
        return Some(House::with_home(
            std::env::var_os("HOME").map(PathBuf::from),
        ));
    }
    let home = crate::a_folder();
    let name = module
        .split_once("::")
        .map_or(test.to_string(), |(_, path)| format!("{path}::{test}"));
    let mut again = Command::new(std::env::current_exe().expect("a test knows its program"));
    again
        .args(["--exact", &name, "--nocapture"])
        .envs(env.iter().copied())
        .env(HERE, "1")
        .env("HOME", home.path());
    let (ended, said, erred) = ended_within(&mut again, deadline);
    let Some(ended) = ended else {
        panic!("{name} did not end within {deadline:?}: killed. It printed:\n{said}{erred}");
    };
    assert!(
        ended.success() && said.contains("1 passed"),
        "{said}{erred}"
    );
    for told in said.lines().filter(|line| line.starts_with("told: ")) {
        println!("{told}");
    }
    None
}

/// Runs `program` to its end, as `Command::output` does, and kills it when it has not ended after `deadline`: how it
/// ended (`None`: it was killed), its standard output and its standard error. Both go to files: a pipe stays open while
/// anything that the program started lives, and whoever reads it to its end would wait on after the kill.
fn ended_within(program: &mut Command, deadline: Duration) -> (Option<ExitStatus>, String, String) {
    let [out, err] = [(); 2].map(|()| NamedTempFile::new().expect("a file for what it prints"));
    let mut child = program
        .stdin(Stdio::null())
        .stdout(out.reopen().expect("the file opens"))
        .stderr(err.reopen().expect("the file opens"))
        .spawn()
        .expect("the program starts");
    let started = Instant::now();
    let ended = loop {
        let ended = child.try_wait().expect("the program's state");
        if ended.is_some() || started.elapsed() >= deadline {
            break ended;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if ended.is_none() {
        child.kill().expect("the program is killed");
        child.wait().expect("the program ends");
    }
    let printed = |file: NamedTempFile| {
        let bytes = fs::read(file).expect("what it printed");
        String::from_utf8_lossy(&bytes).into_owned()
    };
    (ended, printed(out), printed(err))
}

/// A file only its owner reads: how the clock wants its profile.
pub fn protected(path: &Path, text: &str) {
    fs::write(path, text).expect("a file is written");
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).expect("its mode is set");
}

/// The rows of a file of JSON lines; none when it is not there yet.
pub fn json_lines(path: &Path) -> Vec<Value> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).expect("a row is JSON"))
        .collect()
}

/// The arguments of `notes.create` for a note of the kind `plan`.
pub fn plan_note(title: &str, text: &str, tags: &[&str]) -> Value {
    json!({"kind": "plan", "title": title, "tags": tags, "about": [], "text": text, "source": "Observed",
        "overrides": {"extraction": null, "level": null, "retention": null, "archive_after_days": null}, "written_from": [], "origin": null})
}

impl Home {
    /// Every receipt of the vault, oldest first.
    pub fn receipts(&self) -> Vec<Value> {
        let (mut all, mut after) = (Vec::new(), None);
        loop {
            let ask = ReceiptsRecordAsk {
                from: Moment(0),
                to: Moment(u64::MAX),
                after,
                under: None,
                order: ReceiptsOrder::Oldest,
                size: Some(64),
            };
            let raw = hex::encode(&postcard::to_allocvec(&ask).expect("plain data"));
            let mut page = door::ask(
                &self.door,
                "call",
                &json!({"verb": "vault.receipts", "args_raw": raw}),
            )
            .expect("the door answers");
            let raw = page["result"]["output_raw"]
                .as_str()
                .unwrap_or_else(|| panic!("{page}"));
            let read: ReceiptsPage =
                postcard::from_bytes(&hex::decode_vec_any_case(raw).expect("hex")).expect("a page");
            all.append(
                page["result"]["output"]["receipts"]
                    .as_array_mut()
                    .expect("receipts"),
            );
            after = read.next;
            if after.is_none() {
                return all;
            }
        }
    }
}

/// A test expecting the fenced harness to run cannot wait for its trace after this outcome.
pub const STOPPED_BEFORE_RUN_MESSAGE: &str =
    "stopped-before-run: fenced harness denied before launch (Linux Landlock may be unavailable)";

fn check_no_stopped_before_run(events: &[Value]) -> Result<(), &'static str> {
    if events
        .iter()
        .any(|e| e["kind"] == "end" && e["outcome"] == "stopped-before-run")
    {
        return Err(STOPPED_BEFORE_RUN_MESSAGE);
    }
    Ok(())
}

impl House {
    /// A new house with a HOME of its own for its clocks. A test that calls the clock or the turn in its own process
    /// begins with [`in_a_house`] instead.
    #[allow(clippy::new_without_default)]
    pub fn new() -> House {
        House::with_home(None)
    }

    fn with_home(home: Option<PathBuf>) -> House {
        let profile = std::env::var(door::STEP_PROFILE_VAR);
        let profile = profile.iter().map(|on| (door::STEP_PROFILE_VAR, &on[..]));
        let vault = Home::with_env(&["notes", "talk"], &profile.collect::<Vec<_>>());
        vault.never_ask();
        for kind in ["plan", "decision"] {
            let of = json!({"kind": kind, "name": kind, "extraction": "allowed", "level": "vault", "retention": "durable", "archive_after_days": null});
            vault.owner("notes.kind.register", of);
        }
        let home = home.unwrap_or_else(|| vault.file("home"));
        fs::set_permissions(&home, fs::Permissions::from_mode(0o700)).expect("the home is private");
        let carrier = vault.seat("carrier-P");
        let company = |name: &str, place: Value| {
            let lead = vault.seat(&format!("lead-{name}"));
            vault.member_at(&lead, &place);
            let room = vault.owner_at(&place, "scope.make_room", Value::Null);
            for seat in [&lead, &carrier] {
                if name == "P" || seat.id == lead.id {
                    let add =
                        json!({"room": room, "who": seat.id, "history": "Full", "role": null});
                    vault.owner_at(&place, "scope.add_to_room", add);
                }
            }
            record(name, &lead, &room, &place);
            Company { lead, room, place }
        };
        let p = company("P", vault.place.clone());
        let q = company("Q", crate::program::world());
        vault.give(carrier.holder(), &CARRIES);
        record("P", &carrier, &p.room, &p.place);
        fs::create_dir(vault.file("NEW")).expect("the lead's folder");
        let house = House {
            vault,
            p,
            q,
            carrier,
            home,
        };
        house.kit_in(&house.file("NEW"), "unknown");
        house
    }

    /// The installed kit in `folder`, made when it is not there, for a harness of this model.
    pub fn kit_in(&self, folder: &Path, model: &str) {
        fs::create_dir_all(folder.join(".oneiron")).expect("the kit's folder");
        let env = json!({"ONEIRON_DOOR": self.vault.seats, "ONEIRON_PLACE": self.p.place.to_string(), "ONEIRON_ROOM": self.p.room,
            "ONEIRON_HARNESS": "claude-code", "ONEIRON_MODEL": model});
        let server =
            json!({"command": program(), "args": ["--as", self.p.lead.folder, "mcp"], "env": env});
        let servers = json!({"mcpServers": {"oneiron": server}}).to_string();
        fs::write(folder.join(".mcp.json"), &servers).expect("the kit's servers");
        fs::write(folder.join(".oneiron/kit.txt"), servers).expect("the kit");
    }

    /// A resident leads P from now on: made from a definition with these dials, it holds these powers at P's place and
    /// no role. The profile by which a native clock wakes it ([`delivered`]).
    pub fn led_by_a_resident(&mut self, dials: Value, powers: &[&str]) -> PathBuf {
        self.led_by(definition(powers, dials), powers)
    }

    /// The same, made from a definition with these fields, which may bind it to more than it holds.
    pub fn led_by(&mut self, fields: Value, powers: &[&str]) -> PathBuf {
        self.vault.install("agentdef");
        let folder = self.file("native");
        fs::create_dir(&folder).expect("the operator's folder");
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).expect("it is private");
        // A clock takes P's lead by a key folder of this name, and the first lead's lies in the house itself.
        let (lead, known) = self.vault.resident("native/lead-P", fields);
        self.vault.give(lead.holder(), powers);
        self.vault.enters(&self.p.room, &lead);
        record("P", &lead, &self.p.room, &self.p.place);
        self.p.lead = lead;

        let kept = |name: &str, words: Value| {
            let file = folder.join(name);
            protected(&file, &words.to_string());
            file
        };
        let of = self.profile();
        let who = ["vault", "place", "room", "lead", "carrier"];
        let who: Value = who
            .map(|name| (name.to_string(), of[name].clone()))
            .into_iter()
            .collect();
        let ticket = kept(
            "ticket",
            with(&who, json!({"role": "native", "entries": ["run"]})),
        );
        let resident = kept("resident", known);
        let entry = json!({"name": "run", "when": "every wake", "args": ["--model", "model-run"]});
        let native =
            json!({"entries": [entry], "native": {"ticket": ticket, "resident": resident}});
        kept("profile", with(&of, native))
    }

    /// A path in the house: `lead-P`, `carrier-P` and `lead-Q` are key folders, each with its record `.made`.
    pub fn file(&self, name: &str) -> PathBuf {
        self.vault.file(name)
    }

    /// The Owner's limits of the lead's wakes: seconds between two, how many an hour, seconds for one.
    pub fn limits(&self, gap: u64, per_hour: u64, deadline: u64) {
        let fields = json!({"gap_s": {"Int": gap}, "per_hour": {"Int": per_hour}, "deadline_s": {"Int": deadline}});
        let world = self.p.place["world"].as_str().expect("a world");
        self.vault
            .set("talk.wake.clock", json!({"Map": {world: {"Map": fields}}}));
    }

    /// The Owner's word on the wakes: `resumed` or `paused`.
    pub fn control(&self, word: &str) {
        self.vault.owner(
            "notes.create",
            plan_note(word, "the Owner's word", &["wake-pause"]),
        );
    }

    /// The lead sets its next wake, not before this second since 1970.
    pub fn timer(&self, second: u64, tags: &[&str]) {
        let title = format!("wake not before {second}");
        let note = plan_note(
            &title,
            "the next wake's reason: check the ledger",
            &[&["wake"], tags].concat(),
        );
        self.vault.by(&self.p.lead, "notes.create", note);
    }

    /// The wake as the vault has it.
    pub fn wake(&self) -> Value {
        self.vault.owner(
            "talk.wake.read",
            json!({"room": self.p.room, "lead": self.p.lead.id, "page": 64}),
        )
    }

    /// The room of a company, as the Owner reads it.
    pub fn room(&self, company: &Company) -> Value {
        self.vault.owner_at(
            &company.place,
            "talk.read.room",
            json!({"room": company.room, "after": null, "rows": 64}),
        )
    }

    /// A turn in the room of a company by its verb (`talk.turn.post`, `talk.turn.job_end`), the Owner's when no seat is
    /// named: its id.
    pub fn post(
        &self,
        seat: Option<&Seat>,
        company: &Company,
        verb: &str,
        text: &str,
        end: &str,
    ) -> String {
        let head = if verb == "talk.turn.post" {
            self.room(company)["head"].take()
        } else {
            Value::Null
        };
        let placing = json!({"room": company.room, "thread": null, "head": head, "answers": null, "addressed": [], "once_for": null,
            "continues": null, "regenerates": null, "started_session": null});
        let args =
            json!({"placing": placing, "parts": [{"text": text, "quote": null}], "end": end});
        let posted = match seat {
            None => self.vault.owner_at(&company.place, verb, args),
            Some(seat) => output(self.vault.call_as(seat, &company.place, verb, args)),
        };
        posted["turn"].as_str().expect("a turn").into()
    }

    /// Every receipt of the vault, oldest first.
    pub fn receipts(&self) -> Vec<Value> {
        self.vault.receipts()
    }

    /// Waits until the carrier is answered the wake once more: a clock runs and has looked.
    pub fn next_look(&self) {
        let from = now_ms();
        wait_for("a look of the clock", || {
            let calls = self.vault.calls();
            let mut later = calls.iter().filter(|call| call.at > from);
            later
                .any(|call| call.verb == "talk.wake.read" && call.is_by(&self.carrier.id))
                .then_some(())
        });
    }

    /// The clock's journal of this house, its oldest row first.
    pub fn journal(&self) -> Vec<Value> {
        let world = self.p.place["world"].as_str().expect("a world");
        let journal = self
            .home
            .join(".oneiron/clock")
            .join(self.vault.status["vault"].as_str().expect("a vault"))
            .join(world)
            .join("events.jsonl");
        json_lines(&journal)
    }

    /// Its rows of `kind`.
    pub fn events(&self, kind: &str) -> Vec<Value> {
        let mut rows = self.journal();
        rows.retain(|row| row["kind"] == kind);
        rows
    }

    /// Waits for the end of the `n`-th attempt and gives its row.
    pub fn end(&self, n: usize) -> Value {
        wait_for("the attempt's end", || {
            self.events("end").into_iter().nth(n - 1)
        })
    }

    /// The same for the `n`-th attempt that took a wake. One whose second ran out before its take took none, and its wake
    /// is told again.
    pub fn taken_end(&self, n: usize) -> Value {
        wait_for("the end of an attempt that took a wake", || {
            let mut ends = self.events("end");
            ends.retain(|end| end["outcome"] != "no-take");
            ends.into_iter().nth(n - 1)
        })
    }

    /// The clock's profile of this house, without what runs for the lead.
    pub fn profile(&self) -> Value {
        json!({"vault": self.vault.status["vault"], "place": self.p.place, "room": self.p.room, "lead": self.p.lead.id, "carrier": self.carrier.id,
            "seats": self.vault.seats, "carrier_key": self.carrier.folder, "lead_key": self.p.lead.folder, "new": self.file("NEW")})
    }

    /// The profile of the installed clock that runs the stand-in harness and asks at the door `seats`. The lead's kit is
    /// led to that door too: a clock starts only where the two name one.
    pub fn clocked_at(&self, seats: &Path) -> PathBuf {
        let door = seats.to_str().expect("a plain path");
        kit_env(&self.file("NEW/.mcp.json"), "ONEIRON_DOOR", door);
        let runs = json!({
            "seats": seats, "program": program(),
            "harness": self.harness(), "resume": "local-fixed",
        });
        let profile = self.file("profile");
        protected(&profile, &with(&self.profile(), runs).to_string());
        profile
    }

    /// The stand-in harness as a program in the house.
    pub fn harness(&self) -> PathBuf {
        script(self.vault.machine.folder(), "harness", HARNESS)
    }

    /// What the harness does at its next start and what it says at its end: the nonce it titles its note with.
    pub fn plan(&self, mode: &str, answer: impl FnOnce(&str) -> String) -> String {
        let nonce = door::fresh_name();
        let answer = answer(&nonce);
        fs::write(
            self.file("plan"),
            json!({"mode": mode, "nonce": nonce, "answer": answer}).to_string(),
        )
        .expect("the plan");
        nonce
    }

    /// Only for tests that expect every taken wake to launch the harness.
    pub fn assert_no_stopped_before_run(&self) {
        if let Err(why) = check_no_stopped_before_run(&self.journal()) {
            panic!("{why}");
        }
    }

    /// Waits for row `index` of the harness trace for `event`, unless launch was denied.
    pub fn wait_for_trace(&self, what: &str, event: &str, index: usize) -> Value {
        wait_for(what, || {
            self.assert_no_stopped_before_run();
            self.trace(event).into_iter().nth(index)
        })
    }

    /// What the harness wrote of itself, its rows of `event`.
    pub fn trace(&self, event: &str) -> Vec<Value> {
        json_lines(&self.file("trace"))
            .into_iter()
            .filter(|row| row["event"] == event)
            .collect()
    }

    /// `oneiron host clock <profile>`, not started.
    pub fn clock(&self, profile: &Path) -> Command {
        self.clock_of(program(), profile)
    }

    fn clock_of(&self, program: impl AsRef<OsStr>, profile: &Path) -> Command {
        let mut command = Command::new(program);
        command
            .env_clear()
            .env("HOME", &self.home)
            .envs(counters())
            .args(["host", "clock"])
            .arg(profile);
        command
    }

    /// The exit code of a clock that does not arm, and what it said on its standard error.
    pub fn clock_refuses(&self, profile: &Path) -> (Option<i32>, String) {
        let out = output_of(&mut self.clock(profile));
        (
            out.status.code(),
            String::from_utf8(out.stderr).expect("text"),
        )
    }
}

/// Runs a native clock on `profile` in this process until it delivered one wake, which `turn` is given: what came of it.
/// Such a clock reads HOME from its process, so the test begins with [`in_a_house`].
#[cfg(target_os = "linux")]
pub fn delivered<T>(
    profile: &Path,
    turn: impl FnOnce(host_node::clock::native::Delivery) -> (host_node::clock::native::Outcome, T),
) -> T {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{RecvTimeoutError, channel};
    let stop = Arc::new(AtomicBool::new(false));
    // A clock with nothing to deliver looks for ever: it is ended, as every wait of a test is.
    let (woken, no_wake) = channel::<()>();
    let ends = stop.clone();
    std::thread::spawn(move || {
        if no_wake.recv_timeout(crate::program::PATIENCE) == Err(RecvTimeoutError::Timeout) {
            ends.store(true, Ordering::Release);
        }
    });
    let (mut turn, mut came) = (Some((turn, woken)), None);
    let mut host = |wake| {
        let (turn, woken) = turn.take().expect("one wake");
        drop(woken);
        let (outcome, what) = turn(wake);
        came = Some(what);
        stop.store(true, Ordering::Release);
        outcome
    };
    let host = host_node::clock::native::NativeHost::with_stop(&mut host, stop.clone());
    let profile = profile.to_str().expect("a plain path");
    let code = host_node::clock::main_with_native(&[profile], Some(host));
    assert_eq!(code, std::process::ExitCode::SUCCESS);
    came.expect("a wake is delivered")
}

/// A door with nothing behind it but the test's own answers. It gives a connection a reply a line, and keeps what it
/// heard.
pub struct StandInDoor {
    folder: tempfile::TempDir,
    pub door: PathBuf,
    heard: Arc<Mutex<Vec<(String, Value)>>>,
}

impl StandInDoor {
    /// `reply` is told the method and its params, and gives the `result` or the `error` in an object; `null` hangs up
    /// without an answer.
    pub fn new(reply: impl Fn(&str, &Value) -> Value + Send + Sync + 'static) -> StandInDoor {
        let folder = crate::a_folder();
        let door = folder.path().join("door");
        let listener = UnixListener::bind(&door).expect("the door opens");
        let heard = Arc::new(Mutex::new(Vec::new()));
        let (kept, reply) = (heard.clone(), Arc::new(reply));
        std::thread::spawn(move || {
            for peer in listener.incoming().flatten() {
                let (kept, reply) = (kept.clone(), reply.clone());
                std::thread::spawn(move || {
                    for line in BufReader::new(&peer).lines().map_while(Result::ok) {
                        let request: Value =
                            serde_json::from_str(&line).expect("a request is JSON");
                        let method = request["method"].as_str().expect("a method");
                        kept.lock()
                            .expect("what it heard")
                            .push((method.to_owned(), request["params"].clone()));
                        let answer = reply(method, &request["params"]);
                        if answer.is_null() {
                            return;
                        }
                        let answer = with(&answer, json!({"jsonrpc": "2.0", "id": request["id"]}));
                        if writeln!(&peer, "{answer}").is_err() {
                            return;
                        }
                    }
                });
            }
        });
        StandInDoor {
            folder,
            door,
            heard,
        }
    }

    /// Methods and params, oldest first, since it was last asked.
    pub fn heard(&self) -> Vec<(String, Value)> {
        std::mem::take(&mut *self.heard.lock().expect("what it heard"))
    }

    /// A folder with a key of a seat's own.
    pub fn key_folder(&self) -> PathBuf {
        let folder = self.folder.path().join("seat");
        if !folder.exists() {
            door::OwnKey::make(&folder).expect("a key folder");
        }
        folder
    }
}

/// The answer to `challenge`: one that any key may sign.
pub fn any_challenge() -> Value {
    json!({"challenge": {"vault": null, "machine": format!("01{}", "07".repeat(32)), "nonce": vec![7; 32], "at": 1}})
}

/// The record of a seat beside its key folder, as `tools/m3` writes it when it made the seat.
pub(crate) fn record(company: &str, seat: &Seat, room: &Value, place: &Value) {
    let text = |id: &Value| id.as_str().expect("an id").to_owned();
    let (person, room, key) = (text(&seat.id), text(room), json!(seat.key().public()));
    let made =
        format!("company={company}\nperson={person}\nplace={place}\nroom={room}\nkey={key}\n");
    protected(&seat.folder.with_added_extension("made"), &made);
}

/// A clock that runs; [`Clock::stop`] ends it as its keeper does, a drop kills it.
pub struct Clock(Option<Child>);

impl Clock {
    pub fn start(house: &House, profile: &Path) -> Clock {
        Clock::started_by(program(), house, profile)
    }

    /// The same, run by the program at `program`: for the tests of a crate that has the clock in its own program. Cargo
    /// builds that one for them, while the `oneiron` that lies beside them can be older than the clock they are of.
    pub fn started_by(program: impl AsRef<OsStr>, house: &House, profile: &Path) -> Clock {
        let clock = house
            .clock_of(program, profile)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        Clock(Some(clock.expect("the clock starts")))
    }

    /// Ends it with the signal `name` (`-TERM`); it must end well, and have said nothing.
    pub fn stop(mut self, name: &str) {
        let mut clock = self.0.take().expect("the clock runs");
        let sent = Command::new("/bin/kill")
            .args([name, &clock.id().to_string()])
            .status();
        assert!(sent.expect("kill runs").success());
        wait_for("the clock's end", || {
            clock.try_wait().expect("the clock's state")
        });
        let out = clock.wait_with_output().expect("its output");
        assert!(
            out.status.success() && out.stdout.is_empty() && out.stderr.is_empty(),
            "{out:?}"
        );
    }

    /// Kills it, as a crash does.
    pub fn kill(self) {}
}

impl Drop for Clock {
    fn drop(&mut self) {
        if let Some(mut clock) = self.0.take() {
            let _ = clock.kill();
            let _ = clock.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn house_clock_fail_fast_detects_stopped_before_run_event() {
        let events = [
            json!({"kind": "end", "outcome": "complete"}),
            json!({"kind": "end", "outcome": "stopped-before-run"}),
            json!({"kind": "end", "outcome": "no-take"}),
        ];
        let start = Instant::now();
        let why = check_no_stopped_before_run(&events).unwrap_err();
        assert!(start.elapsed() < Duration::from_millis(100));
        assert!(why.contains("stopped-before-run"));
    }

    #[test]
    fn house_clock_fail_fast_ignores_normal_end_outcomes() {
        let events = [
            json!({"kind": "start", "outcome": "stopped-before-run"}),
            json!({"kind": "end", "outcome": "no-take"}),
            json!({"kind": "end", "outcome": "complete"}),
            json!({"kind": "end", "outcome": "stopped"}),
            json!({"kind": "end", "outcome": "deadline"}),
            json!({"kind": "end", "outcome": "unknown"}),
        ];
        check_no_stopped_before_run(&events).unwrap();
    }
}
