//! Observe the installed clock from the Owner side and from a local Claude stand-in.
use core_gate::types::CallId;
use core_gate_bodies::core_body::part_b::vault::{ReceiptsOrder, ReceiptsPage, ReceiptsRecordAsk};
use core_rows::scope::Moment;
use host_door_client::{OwnKey, ask, call_as, fresh_name};
use host_node::clock::{ClockError, read_profile};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use tempfile::TempDir;

const VAULT_SETUP: &str = r#"
umask 077
. tools/m3/carrier.sh
. tools/m3/move_resident_in.sh
. tools/m2/seat.sh
m1_config
trap 'stop_b; stop_a' EXIT
{
    need_a && need_pack notes && need_pack talk && need_b || exit 1
    PA=$M1_PROGRAM
    DOOR_A=$T/a.keys/door
    PB=$TB/o
    DOOR_B=$TB/b.keys/door
    FA=$T
    SEAT_A=$T/a.seat
    SEAT_B=$TB/b.seat
    INTO="$T/NEW" HARNESS=claude-code move_resident_in P "$T/OLD" && carrier_make P || exit 2
    grep -m1 '^{"mcpServers"' "$T/NEW/.oneiron/kit.txt" > "$T/NEW/.mcp.json" || exit 4
    move_company_in Q "$T/isolation" || exit 3
} >/dev/null
printf '%s\n' "$A_VAULT"
read -r line
"#;

// Each write is independent of the journal. /proc is mounted by the outer host,
// so the IDs can be checked there even after the runner's namespace is gone.
const CLAUDE: &str = r#"#!/usr/bin/python3 -I
import json, os, pathlib, signal, subprocess, sys, time
root = pathlib.Path(__file__).parent
mode, nonce = (root/'plan').read_text().split()
session = os.environ['ONEIRON_SESSION']
def trace(event, **details):
    data = dict(event=event, at=time.monotonic_ns()//1000000, session=session,
                pid=os.readlink('/proc/self'), parent=os.getppid(), nonce=nonce, **details)
    with open(root/'trace', 'ab', buffering=0) as f:
        f.write((json.dumps(data)+'\n').encode())
trace('start', cwd=os.getcwd(), argv=sys.argv[1:], stdin=sys.stdin.read())
server = json.loads(pathlib.Path('.mcp.json').read_text())['mcpServers']['oneiron']
p = subprocess.Popen([server['command']] + server['args'], env={**os.environ, **server['env']},
                     stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
def rpc(method, params, i=None):
    msg = dict(jsonrpc='2.0', method=method, params=params)
    if i: msg['id'] = i
    print(json.dumps(msg), file=p.stdin, flush=True)
    if i: return json.loads(p.stdout.readline())['result']
rpc('initialize', dict(protocolVersion='2025-06-18', capabilities={},
                       clientInfo=dict(name='house',version='1')), 1)
rpc('notifications/initialized', {})
args = dict(kind='decision', title=nonce, text='audit '+nonce, tags=['audit'], about=[],
            overrides=dict(extraction=None, level=None, retention=None, archive_after_days=None),
            source='Observed', written_from=[], origin=None)
result = rpc('tools/call', dict(name='notes_create', arguments=dict(args=args)), 2)
assert not result.get('isError')
body = json.loads(result['content'][0]['text'])
p.stdin.close()
assert p.wait()==0
trace('mcp', actor=body['receipt']['actor']['id'], note=body['output']['note'])
if mode == 'tree':
    signal.signal(signal.SIGTERM, lambda sig, frame: trace('term', signal=sig))
    if not os.fork():
        os.setsid()
        trace('detached')
    while True: signal.pause()
if mode == 'hold':
    while not (root/'finish').exists(): time.sleep(.01)
print('finished '+nonce, flush=True)
trace('exit', code=0)
"#;

const ANSWER: &str = "an answer in the room";
const JOB: &str = "a job's end in the room";
const TIMER: &str = "the wake the lead set: check the ledger";

fn millis() -> u64 {
    unsafe extern "C" {
        fn clock_gettime(clock: i32, t: *mut [i64; 2]) -> i32;
    }
    let mut stamp = [0; 2];
    // SAFETY: two writable longs for Linux CLOCK_MONOTONIC, as in the stand-in.
    assert_eq!(unsafe { clock_gettime(1, &mut stamp) }, 0);
    (stamp[0] * 1000 + stamp[1] / 1_000_000) as u64
}

fn epoch() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn until(what: &str, seconds: u64, mut condition: impl FnMut() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(
            start.elapsed() < Duration::from_secs(seconds),
            "waiting for {what}"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

fn rows(path: &Path) -> Vec<Value> {
    match fs::read_to_string(path) {
        Ok(text) => text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => panic!("{e}"),
    }
}

struct House {
    root: TempDir,
    vault: Child,
    program: PathBuf,
    profile: Value,
    log: PathBuf,
    clock: Option<Child>,
}

impl Drop for House {
    fn drop(&mut self) {
        if let Some(child) = &mut self.clock {
            let _ = child.kill();
            let _ = child.wait();
        }
        drop(self.vault.stdin.take());
        let _ = self.vault.wait();
    }
}

fn field(root: &Path, seat: &str, key: &str) -> String {
    let text = fs::read_to_string(root.join(format!("{seat}.made"))).unwrap();
    text.lines()
        .find_map(|line| line.strip_prefix(&format!("{key}=")))
        .unwrap()
        .into()
}

impl House {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let d = root.path();
        for dir in ["owner", "home", "OLD", "isolation"] {
            fs::create_dir(d.join(dir)).unwrap();
        }
        fs::set_permissions(d.join("home"), fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(d.join("OLD/CHARTER.md"), "# Charter\nCheck ledger totals.").unwrap();
        fs::write(
            d.join("OLD/HANDOVER.md"),
            "# Handover\nKeep an audit trail.",
        )
        .unwrap();
        let program = env::var_os("M1_PROGRAM")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_BIN_EXE_host-node")).with_file_name("oneiron")
            });
        let mut vault = Command::new("/bin/bash")
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .args(["-c", VAULT_SETUP])
            .env_clear()
            .env("M1_CONFIG", "/dev/null")
            .env("M1_PROGRAM", &program)
            .env("PATH", "/usr/bin:/bin")
            .env("T", d)
            .env("HOME", d.join("owner"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut id = String::new();
        BufReader::new(vault.stdout.take().unwrap())
            .read_line(&mut id)
            .unwrap();
        let id = id.trim();
        assert_eq!(id.len(), 66, "fixture did not start");
        let place: Value = serde_json::from_str(&field(d, "lead-P", "place")).unwrap();
        let harness = d.join("claude");
        fs::write(&harness, CLAUDE).unwrap();
        fs::set_permissions(&harness, fs::Permissions::from_mode(0o700)).unwrap();
        let profile = json!({"vault":id,"place":place,"room":field(d,"lead-P","room"),
            "lead":field(d,"lead-P","person"),"carrier":field(d,"carrier-P","person"),
            "seats":d.join("a.seat"),"carrier_key":d.join("carrier-P"),"new":d.join("NEW"),
            "lead_key":d.join("lead-P"),"program":program,"harness":harness,
            "resume":"local-fixed"});
        fs::write(d.join("profile"), profile.to_string()).unwrap();
        fs::set_permissions(d.join("profile"), fs::Permissions::from_mode(0o600)).unwrap();
        host_node::clock::read_profile(&d.join("profile")).unwrap();
        let log = d
            .join("home/.oneiron/clock")
            .join(id)
            .join(place["world"].as_str().unwrap())
            .join("events.jsonl");
        Self {
            root,
            vault,
            program,
            profile,
            log,
            clock: None,
        }
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.program);
        cmd.env_clear()
            .env("HOME", self.root.path().join("home"))
            .args(["host", "clock"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd
    }

    fn boot_with(&mut self, configure: impl FnOnce(&mut Command)) {
        assert!(self.clock.is_none());
        let mut cmd = self.command();
        configure(&mut cmd);
        self.clock = Some(cmd.arg(self.root.path().join("profile")).spawn().unwrap());
        until("clock lock", 3, || self.log.exists());
    }

    fn boot(&mut self) {
        self.boot_with(|_| {});
    }

    fn stop(&mut self, signal: &str) {
        let mut child = self.clock.take().unwrap();
        assert!(
            Command::new("kill")
                .args([signal, &child.id().to_string()])
                .status()
                .unwrap()
                .success()
        );
        until("signal exit", 5, || child.try_wait().unwrap().is_some());
        let result = child.wait_with_output().unwrap();
        assert!(result.status.success() && result.stderr.is_empty() && result.stdout.is_empty());
    }

    fn plan(&self, mode: &str) -> String {
        let nonce = fresh_name();
        fs::write(self.root.path().join("plan"), format!("{mode} {nonce}")).unwrap();
        nonce
    }

    fn owner(&self, params: Value) -> Value {
        let reply = ask(&self.root.path().join("a.keys/door"), "call", &params).unwrap();
        assert_eq!(
            reply["result"]["answer"], "done",
            "{}: {}",
            params["verb"], reply["error"]["data"]["word"]
        );
        reply["result"].clone()
    }

    fn call(&self, seat: &str, verb: &str, args: Value) -> Value {
        let params = json!({"place":self.profile["place"],"verb":verb,"args":args});
        if seat == "owner" {
            return self.owner(params)["output"].clone();
        }
        let key = OwnKey::open(&self.root.path().join(seat)).unwrap();
        let (reply, _) =
            call_as(&self.root.path().join("a.seat"), &key, &params.to_string()).unwrap();
        assert_eq!(
            reply["result"]["answer"], "done",
            "{verb}: {}",
            reply["error"]["data"]["word"]
        );
        reply["result"]["output"].clone()
    }

    fn limits(&self, gap: u64, cap: u64, deadline: u64) {
        let world = self.profile["place"]["world"].as_str().unwrap();
        let fields =
            json!({"gap_s":{"Int":gap},"per_hour":{"Int":cap},"deadline_s":{"Int":deadline}});
        self.call(
            "owner",
            "setting.set",
            json!({"key":"talk.wake.clock","place":"Vault",
            "value":{"Map":{(world):{"Map":fields}}}}),
        );
    }

    fn note(&self, seat: &str, tag: &str, title: &str) {
        self.call(
            seat,
            "notes.create",
            json!({"kind":"plan","title":title,"tags":[tag],"about":[],
            "text":"the next wake's reason: check the ledger","source":"Observed",
            "overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},
            "written_from":[],"origin":null}),
        );
    }

    fn timer(&self, at: u64) {
        self.note("lead-P", "wake", &format!("wake not before {at}"));
    }
    fn control(&self, title: &str) {
        self.note("owner", "wake-pause", title);
    }
    fn wake(&self) -> Value {
        self.call(
            "owner",
            "talk.wake.read",
            json!({"room":self.profile["room"],"lead":self.profile["lead"],"page":64}),
        )
    }
    fn room(&self) -> Value {
        self.call(
            "owner",
            "talk.read.room",
            json!({"room":self.profile["room"],"after":null,"rows":64}),
        )
    }
    fn other(&self) -> Value {
        let d = self.root.path();
        let place: Value = serde_json::from_str(&field(d, "lead-Q", "place")).unwrap();
        self.owner(json!({"place":place,"verb":"talk.read.room","args":{
            "room":field(d,"lead-Q","room"),"after":null,"rows":64}}))["output"]
            .clone()
    }
    fn answer(&self, job: bool) {
        let (who, verb, head) = if job {
            ("carrier-P", "talk.turn.job_end", Value::Null)
        } else {
            ("owner", "talk.turn.post", self.room()["head"].clone())
        };
        self.call(
            who,
            verb,
            json!({"placing":{"room":self.profile["room"],"thread":null,
            "head":head,"answers":null,"addressed":[],"once_for":null,"continues":null,
            "regenerates":null,"started_session":null},"parts":[{"text":"job end","quote":null}],
            "end":"Complete"}),
        );
    }

    fn receipts(&self) -> Vec<Value> {
        let mut all = Vec::new();
        let mut after = None;
        loop {
            let ask = ReceiptsRecordAsk {
                from: Moment(0),
                to: Moment(u64::MAX),
                after,
                under: None,
                order: ReceiptsOrder::Oldest,
                size: Some(32),
            };
            let raw = core_base::hex::encode(&postcard::to_allocvec(&ask).unwrap());
            let got = self.owner(json!({"verb":"vault.receipts","args_raw":raw}));
            let bytes =
                core_base::hex::decode_vec_any_case(got["output_raw"].as_str().unwrap()).unwrap();
            let page: ReceiptsPage = postcard::from_bytes(&bytes).unwrap();
            all.extend_from_slice(got["output"]["receipts"].as_array().unwrap());
            after = page.next;
            if after.is_none() {
                return all;
            }
        }
    }

    fn events(&self, kind: &str) -> Vec<Value> {
        rows(&self.log)
            .into_iter()
            .filter(|e| e["kind"] == kind)
            .collect()
    }
    fn trace(&self, event: &str) -> Vec<Value> {
        rows(&self.root.path().join("trace"))
            .into_iter()
            .filter(|e| e["event"] == event)
            .collect()
    }
    fn closed(&self, n: usize, outcome: &str) {
        until("terminal row", 12, || self.events("end").len() >= n);
        let ends = self.events("end");
        assert_eq!(ends.len(), n);
        assert_eq!(ends[n - 1]["outcome"], outcome);
        assert_eq!(self.wake()["takes"], n);
    }
}

impl House {
    fn check_ticks(&self) {
        let reads: Vec<_> = self
            .receipts()
            .into_iter()
            .filter(|r| {
                r["verb"] == "talk.wake.read" && r["actor"]["id"] == self.profile["carrier"]
            })
            .collect();
        assert!(
            reads.len() >= 3,
            "the carrier must read even before the timer"
        );
        let ticks: Vec<_> = reads.iter().map(|r| r["at"].as_u64().unwrap()).collect();
        for pair in ticks[..3].windows(2) {
            assert!((3000..5000).contains(&(pair[1] - pair[0])), "idle cadence");
        }
    }

    fn assert_quiet(&self, n: usize) {
        let before = self.room();
        thread::sleep(Duration::from_millis(4300));
        assert_eq!(self.wake()["takes"], n);
        assert_eq!(self.trace("start").len(), n);
        assert_eq!(self.events("intent").len(), n);
        assert_eq!(self.room(), before);
    }

    fn check_run(&self, i: usize, reason: &str, nonce: &str) {
        let start = &self.trace("start")[i];
        assert_eq!(start["nonce"], nonce);
        assert_eq!(start["cwd"], self.profile["new"]);
        assert_eq!(start["argv"], json!(["-p", "--resume", "local-fixed"]));
        let input = start["stdin"].as_str().unwrap();
        assert!(input.ends_with(&format!("\n\n{reason}")));
        let session = start["session"].as_str().unwrap();
        assert!(!session.is_empty() && session != "local-fixed");
        let events = rows(&self.log);
        let attempt: Vec<_> = events.iter().filter(|e| e["session"] == session).collect();
        let kinds: Vec<_> = attempt
            .iter()
            .map(|e| e["kind"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["intent", "won", "start", "end"]);
        let call = format!(
            "clock-take/{}/{}/{session}",
            self.profile["vault"].as_str().unwrap(),
            self.profile["place"]["world"].as_str().unwrap()
        );
        assert!(attempt.iter().all(|e| e["call"] == call));
        assert_eq!(attempt[0]["prior_takes"], i);
        assert_eq!(attempt[1]["takes"], i + 1);
        assert_eq!(attempt[1]["reason"], reason);
        assert_eq!(attempt[2]["reason"], reason);
        assert!(attempt[2]["elapsed_ms"].as_u64().unwrap() <= start["at"].as_u64().unwrap());
        let tool = &self.trace("mcp")[i];
        assert_eq!(tool["session"], session);
        assert_eq!(tool["actor"], self.profile["lead"]);
        let notes = self.call(
            "owner",
            "notes.list",
            json!({"kind":null,"tag":"audit","about":null,"count":null}),
        );
        assert!(
            notes
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n["note"] == tool["note"]
                    && n["title"] == nonce
                    && n["writer"] == self.profile["lead"])
        );
        let room = self.room();
        let turns = room["turns"].as_array().unwrap();
        let openings: Vec<_> = turns
            .iter()
            .filter(|t| t["messages"].to_string().contains(session))
            .collect();
        assert_eq!(openings.len(), 1);
        assert_eq!(openings[0]["row"]["author"], self.profile["lead"]);
        let end = attempt[3];
        if end["outcome"] == "complete" {
            assert_eq!(end["turn"], openings[0]["turn"]);
            assert_eq!(openings[0]["end"], "Complete");
            assert!(openings[0]["messages"].to_string().contains(nonce));
            assert_eq!(end["code"], 0);
            assert!(end["signal"].is_null());
            assert_eq!(self.trace("exit")[i]["code"], 0);
        } else {
            assert!(end["turn"].is_null());
        }
    }

    fn reconcile(&self, n: usize) {
        let receipts = self.receipts();
        assert!(receipts.len() > 32);
        let takes: Vec<_> = receipts
            .iter()
            .filter(|r| r["verb"] == "talk.wake.take")
            .collect();
        assert_eq!(takes.len(), n);
        let wins = self.events("won");
        assert_eq!(wins.len(), n);
        let mut sessions = BTreeSet::new();
        for (r, w) in takes.iter().zip(&wins) {
            assert!(sessions.insert(w["session"].as_str().unwrap()));
            assert_eq!(r["actor"]["id"], self.profile["carrier"]);
            assert_eq!(r["receipt"], w["receipt"]);
            let call = CallId::of(&[w["call"].as_str().unwrap().as_bytes()]);
            assert_eq!(r["call"], call.id().to_hex());
        }
        for event in rows(&self.log) {
            for key in ["vault", "lead", "room", "carrier"] {
                assert_eq!(event[key], self.profile[key]);
            }
            assert_eq!(event["world"], self.profile["place"]["world"]);
        }
        assert_eq!(self.trace("start").len(), n);
        assert_eq!(self.events("end").len(), n);
        assert_eq!(self.wake()["takes"], n);
    }

    fn tree(&self, n: usize, pause: bool) {
        let nonce = self.plan("tree");
        self.timer(1);
        until("stubborn tree", 12, || !self.trace("detached").is_empty());
        let parent = self.trace("start").pop().unwrap();
        let child = self.trace("detached").pop().unwrap();
        let pids = [&parent["pid"], &child["pid"]];
        let alive = |pid: &&Value| Path::new("/proc").join(pid.as_str().unwrap()).exists();
        assert!(pids.iter().all(alive));
        let start = self.events("start")[n - 1]["elapsed_ms"].as_u64().unwrap();
        let before = millis();
        if pause {
            self.control("paused");
        }
        let visible = millis();
        until("TERM for both", 6, || self.trace("term").len() >= 2);
        let terms = self.trace("term");
        for pid in pids {
            let term = terms.iter().find(|e| e["pid"] == *pid).unwrap();
            assert_eq!(term["signal"], 15);
            let at = term["at"].as_u64().unwrap();
            if pause {
                assert!((before..=visible + 2000).contains(&at));
            } else {
                assert!((start + 3900..start + 6000).contains(&at));
            }
        }
        until("KILL and reap", 4, || !pids.iter().any(alive));
        let gone = millis();
        if pause {
            assert!(gone <= visible + 4000);
            assert!(gone >= before + 1900);
            self.closed(n, "stopped");
        } else {
            assert!((start + 5900..=start + 6300).contains(&gone));
            self.closed(n, "deadline");
        }
        assert_eq!(self.trace("exit").len(), n - 1);
        self.check_run(n - 1, TIMER, &nonce);
    }
}

fn timer_and_controls() {
    let mut h = House::new();
    let other = h.other();
    h.limits(1, 10, 60);
    h.control("resumed");
    let at = epoch() + 13;
    let nonce = h.plan("normal");
    h.timer(at);
    let started = millis();
    h.boot();
    let busy = h
        .command()
        .arg(h.root.path().join("profile"))
        .output()
        .unwrap();
    assert_eq!(busy.status.code(), Some(1));
    assert_eq!(busy.stderr, b"clock.busy\n");
    assert!(busy.stdout.is_empty());
    h.assert_quiet(0);
    h.assert_quiet(0);
    h.check_ticks();
    assert!(
        h.wake()["line"]
            .as_str()
            .unwrap()
            .starts_with("not before ")
    );
    h.closed(1, "complete");
    assert!(epoch() >= at);
    assert!(h.trace("start")[0]["at"].as_u64().unwrap() >= started + 10500);
    h.check_run(0, TIMER, &nonce);
    h.assert_quiet(1);
    let mut owner_door_profile = h.profile.clone();
    owner_door_profile["seats"] = json!(h.root.path().join("a.keys/door"));
    let bad_door_path = h.root.path().join("owner-door.profile");
    fs::write(&bad_door_path, owner_door_profile.to_string()).unwrap();
    fs::set_permissions(&bad_door_path, fs::Permissions::from_mode(0o600)).unwrap();
    let bad_door_home = h.root.path().join("bad-door-home");
    fs::create_dir(&bad_door_home).unwrap();
    fs::set_permissions(&bad_door_home, fs::Permissions::from_mode(0o700)).unwrap();
    let bad_door = h
        .command()
        .env("HOME", &bad_door_home)
        .arg(&bad_door_path)
        .output()
        .unwrap();
    assert_eq!(bad_door.status.code(), Some(2));
    assert_eq!(bad_door.stderr, b"clock.invalid_profile\n");
    assert!(bad_door.stdout.is_empty());
    let later = epoch() + 300;
    h.timer(later);
    // Plain "job end" text from L and an audit write must not wake early.
    h.call(
        "lead-P",
        "talk.turn.post",
        json!({"placing":{"room":h.profile["room"],"thread":null,
        "head":h.room()["head"],"answers":null,"addressed":[],"once_for":null,"continues":null,
        "regenerates":null,"started_session":null},"parts":[{"text":"job end","quote":null}],
        "end":"Complete"}),
    );
    h.note("lead-P", "audit", "standalone audit note");
    h.assert_quiet(1);
    for (i, reason) in [ANSWER, JOB].into_iter().enumerate() {
        let nonce = h.plan("normal");
        h.answer(reason == JOB);
        h.closed(i + 2, "complete");
        assert!(epoch() < later);
        h.check_run(i + 1, reason, &nonce);
    }
    h.control("paused");
    h.timer(1);
    h.assert_quiet(3);
    h.stop("-TERM");
    h.boot();
    h.assert_quiet(3);
    let nonce = h.plan("normal");
    h.control("resumed");
    h.closed(4, "complete");
    h.check_run(3, TIMER, &nonce);
    h.tree(5, true);
    h.stop("-INT");
    h.reconcile(5);
    assert_eq!(h.other(), other);
}

fn limits_and_deadline() {
    let mut h = House::new();
    let other = h.other();
    h.limits(6, 1, 60);
    h.control("resumed");
    let first = h.plan("hold");
    h.timer(1);
    h.boot();
    until("first harness", 10, || !h.trace("start").is_empty());
    let start = millis();
    let admitted = h.events("start")[0]["elapsed_ms"].as_u64().unwrap();
    h.timer(1);
    let refused = |rule: &str| h.events("refused").iter().any(|e| e["rule"] == rule);
    until("busy", 5, || refused("busy"));
    fs::write(h.root.path().join("finish"), b"ok").unwrap();
    h.closed(1, "complete");
    assert!(millis() < start + 6000);
    assert!(millis() < admitted + 6000);
    h.check_run(0, TIMER, &first);
    until("gap", 6, || refused("gap"));
    until("cap", 9, || refused("cap"));
    let rules = h.events("refused");
    assert_eq!(rules.len(), 3);
    assert_eq!(rules[0]["rule"], "busy");
    assert_eq!(rules[0]["observed"], 1);
    assert_eq!(rules[1]["rule"], "gap");
    assert_eq!(rules[1]["eligible_ms"], admitted + 6000);
    assert_eq!(rules[2]["rule"], "cap");
    assert_eq!(rules[2]["observed"], 2);
    assert!(
        rules
            .iter()
            .all(|e| e["due_token"] == rules[0]["due_token"])
    );
    assert_eq!(rules[1]["bound"], 6000);
    assert!(rules[1]["observed"].as_u64().unwrap() < 6000);
    assert_eq!(rules[2]["bound"], 1);
    h.reconcile(1);
    let second = h.plan("normal");
    h.limits(6, 2, 60);
    h.closed(2, "complete");
    h.check_run(1, TIMER, &second);
    assert!(h.trace("start")[1]["at"].as_u64().unwrap() >= start + 6000);
    h.limits(1, 3, 6);
    h.tree(3, false);
    h.stop("-TERM");
    assert_eq!(h.events("intent")[2]["deadline_s"], 6);
    h.reconcile(3);
    assert_eq!(h.other(), other);
}

#[test]
fn house_clock_one() {
    timer_and_controls();
    limits_and_deadline();
}

fn hex_id(byte: u8) -> String {
    format!("01{}", format!("{byte:02x}").repeat(32))
}

fn write_profile(path: &Path, text: &str, mode: u32) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn profile_and_cli_contract() {
    let root = tempfile::tempdir().unwrap();
    let d = root.path();
    fs::set_permissions(d, fs::Permissions::from_mode(0o700)).unwrap();
    for dir in ["home", "new", "carrier", "lead", "open", "open/sub"] {
        fs::create_dir(d.join(dir)).unwrap();
    }
    fs::set_permissions(d.join("home"), fs::Permissions::from_mode(0o700)).unwrap();
    let _sock = UnixListener::bind(d.join("seats")).unwrap();
    let prog = env::var_os("M1_PROGRAM")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_BIN_EXE_host-node")).with_file_name("oneiron"));
    let harness = d.join("harness");
    fs::write(&harness, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&harness, fs::Permissions::from_mode(0o700)).unwrap();

    let world = hex_id(0x11);
    let base = json!({
        "vault": hex_id(0x01),
        "place": {"world": world, "facet": "Whole", "relationship": "Whole", "project": "Whole"},
        "room": hex_id(0x22),
        "lead": hex_id(0x33),
        "carrier": hex_id(0x44),
        "seats": d.join("seats"),
        "carrier_key": d.join("carrier"),
        "new": d.join("new"),
        "lead_key": d.join("lead"),
        "program": prog,
        "harness": harness,
        "resume": "fixed-session"
    });
    let ok_path = d.join("ok.json");
    write_profile(&ok_path, &base.to_string(), 0o600);
    assert!(read_profile(&ok_path).is_ok());

    let mut with_null = base.clone();
    with_null["table"] = Value::Null;
    let null_path = d.join("null.json");
    write_profile(&null_path, &with_null.to_string(), 0o600);
    assert_eq!(read_profile(&null_path).unwrap().table, None);

    let table_str =
        json!({"world": hex_id(0x55), "facet": "Whole", "relationship": "Whole", "project": "Whole"})
            .to_string();
    let mut with_table = base.clone();
    with_table["table"] = json!(table_str);
    let table_path = d.join("table.json");
    write_profile(&table_path, &with_table.to_string(), 0o600);
    assert_eq!(read_profile(&table_path).unwrap().table, Some(table_str));

    // Missing / empty / symlink / bad perms / bad parent / bad ancestor / inside NEW.
    assert_eq!(
        read_profile(&d.join("missing.json")),
        Err(ClockError::InvalidProfile)
    );
    assert_eq!(read_profile(Path::new("")), Err(ClockError::InvalidProfile));
    let sym = d.join("sym.json");
    symlink(&ok_path, &sym).unwrap();
    assert_eq!(read_profile(&sym), Err(ClockError::InvalidProfile));

    let writable = d.join("writable.json");
    write_profile(&writable, &base.to_string(), 0o666);
    assert_eq!(read_profile(&writable), Err(ClockError::InvalidProfile));

    fs::set_permissions(d.join("open"), fs::Permissions::from_mode(0o777)).unwrap();
    let in_open = d.join("open/p.json");
    write_profile(&in_open, &base.to_string(), 0o600);
    assert_eq!(read_profile(&in_open), Err(ClockError::InvalidProfile));

    fs::set_permissions(d.join("open/sub"), fs::Permissions::from_mode(0o700)).unwrap();
    let in_open_sub = d.join("open/sub/p.json");
    write_profile(&in_open_sub, &base.to_string(), 0o600);
    assert_eq!(read_profile(&in_open_sub), Err(ClockError::InvalidProfile));

    let in_new = d.join("new/p.json");
    write_profile(&in_new, &base.to_string(), 0o600);
    assert_eq!(read_profile(&in_new), Err(ClockError::InvalidProfile));

    // Duplicate keys (top-level, inside place, inside table) and unknown field.
    let dup_top = format!(
        "{{\"vault\":\"{}\",{}",
        hex_id(0x01),
        &base.to_string()[1..]
    );
    let dup_path = d.join("dup.json");
    write_profile(&dup_path, &dup_top, 0o600);
    assert_eq!(read_profile(&dup_path), Err(ClockError::InvalidProfile));

    let dup_place = base.to_string().replace(
        "\"facet\":\"Whole\"",
        "\"facet\":\"Whole\",\"facet\":\"Whole\"",
    );
    write_profile(&dup_path, &dup_place, 0o600);
    assert_eq!(read_profile(&dup_path), Err(ClockError::InvalidProfile));

    let mut dup_table = base.clone();
    dup_table["table"] = json!(format!(
        "{{\"world\":\"{}\",\"world\":\"{}\",\"facet\":\"Whole\",\"relationship\":\"Whole\",\"project\":\"Whole\"}}",
        hex_id(0x55),
        hex_id(0x55)
    ));
    write_profile(&dup_path, &dup_table.to_string(), 0o600);
    assert_eq!(read_profile(&dup_path), Err(ClockError::InvalidProfile));

    let mut extra = base.clone();
    extra["unknown"] = json!(true);
    write_profile(&dup_path, &extra.to_string(), 0o600);
    assert_eq!(read_profile(&dup_path), Err(ClockError::InvalidProfile));

    // Identity, path and resume checks.
    for mut bad in [
        {
            let mut v = base.clone();
            v["vault"] = json!(hex_id(0xab).to_uppercase());
            v
        },
        {
            let mut v = base.clone();
            v["room"] = json!("0123456789ab");
            v
        },
        {
            let mut v = base.clone();
            v["place"]["facet"] = json!({"One": hex_id(0x66)});
            v
        },
        {
            let mut v = base.clone();
            v["carrier"] = v["lead"].clone();
            v
        },
        {
            let mut v = base.clone();
            v["carrier_key"] = v["lead_key"].clone();
            v
        },
        {
            let mut v = base.clone();
            v["resume"] = json!("-flag");
            v
        },
        {
            let mut v = base.clone();
            v["seats"] = json!(ok_path);
            v
        },
    ] {
        let _ = &mut bad;
        write_profile(&dup_path, &bad.to_string(), 0o600);
        assert_eq!(read_profile(&dup_path), Err(ClockError::InvalidProfile));
    }

    // CLI exit codes and silent stdout.
    let run_cli = |home: Option<&Path>, args: &[&str]| {
        let mut cmd = Command::new(&prog);
        cmd.env_clear().args(["host", "clock"]).args(args);
        if let Some(h) = home {
            cmd.env("HOME", h);
        }
        cmd.output().unwrap()
    };

    for bad_args in [&[][..], &["a", "b"], &["--tick"], &["-h"]] {
        let out = run_cli(Some(&d.join("home")), bad_args);
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(out.stderr, b"usage: oneiron host clock PROFILE\n");
        assert!(out.stdout.is_empty());
    }

    for bad_path in ["", d.join("missing.json").to_str().unwrap()] {
        let out = run_cli(Some(&d.join("home")), &[bad_path]);
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(out.stderr, b"clock.invalid_profile\n");
        assert!(out.stdout.is_empty());
    }

    let ok_str = ok_path.to_str().unwrap();
    let home_link = d.join("home-link");
    symlink(d.join("home"), &home_link).unwrap();
    let open_home = d.join("open/sub");
    for bad_home in [
        None,
        Some(Path::new("relative/home")),
        Some(d.join("open").as_path()),
        Some(home_link.as_path()),
        Some(open_home.as_path()),
    ] {
        let out = run_cli(bad_home, &[ok_str]);
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(out.stderr, b"clock.unavailable\n");
        assert!(out.stdout.is_empty());
    }
}

fn session_turns<'a>(room: &'a Value, session: &str) -> Vec<&'a Value> {
    let needle = format!("session: {session}");
    room["turns"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| {
            t["messages"]
                .as_array()
                .and_then(|msgs| msgs.first())
                .and_then(|m| m["text"].as_str())
                .is_some_and(|text| {
                    text.starts_with("turn started with the vault's recall")
                        && text.lines().any(|line| line.trim() == needle)
                })
        })
        .collect()
}

#[test]
fn sigkill_restart_closes_stale_opening() {
    let mut h = House::new();
    let other = h.other();
    let absent_machine_id = h.root.path().join("absent-machine-id");
    assert!(
        !absent_machine_id.exists(),
        "machine-id override path must be absent"
    );
    let boot_id = fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .unwrap()
        .trim()
        .to_owned();
    assert!(!boot_id.is_empty(), "Linux boot_id must be readable");

    h.limits(1, 10, 60);
    h.control("resumed");
    let _first = h.plan("hold");
    h.timer(1);
    h.boot_with(|cmd| {
        cmd.env("ONEIRON_MACHINE_ID_PATH", &absent_machine_id);
    });
    until("first harness", 12, || !h.trace("start").is_empty());

    let s1 = h.events("start")[0]["session"].as_str().unwrap().to_owned();
    let harness_pid = h.trace("start")[0]["pid"].as_str().unwrap().to_owned();
    let s1_hex: String = s1.bytes().map(|b| format!("{b:02x}")).collect();
    let s1_mark_path = h
        .root
        .path()
        .join("lead-P")
        .join(host_node::hook::OPEN_TURNS)
        .join(&s1_hex);
    let s1_mark = fs::read_to_string(&s1_mark_path)
        .expect("real hook start must create open-turn mark for s1");
    let expected_machine = format!("machine - {boot_id}");
    assert!(
        s1_mark.lines().any(|line| line.trim() == expected_machine),
        "absent machine-id must record `{expected_machine}` in open mark: {s1_mark}"
    );
    for line in s1_mark.lines().filter(|l| l.trim().starts_with("kept by ")) {
        assert!(
            line.trim().ends_with(&format!(" - {boot_id}")),
            "kept by line under absent machine-id must record `- {boot_id}`: {line}"
        );
    }

    let before = h.room();
    let open_before = session_turns(&before, &s1);
    assert_eq!(open_before.len(), 1);
    assert_eq!(open_before[0]["end"], "Incomplete");

    let mut killed = h.clock.take().unwrap();
    assert!(
        Command::new("kill")
            .args(["-KILL", &killed.id().to_string()])
            .status()
            .unwrap()
            .success()
    );
    let _ = killed.wait().unwrap();
    until("killed harness reaped", 5, || {
        !Path::new("/proc").join(&harness_pid).exists()
    });

    // Immediate restart #1: retry if guard init is still releasing the slot lock.
    until("restart 1 recovers unknown", 8, || {
        if h.clock
            .as_mut()
            .and_then(|c| c.try_wait().unwrap())
            .is_some()
        {
            h.clock = None;
        }
        if h.clock.is_none() {
            h.clock = Some(
                h.command()
                    .env("ONEIRON_MACHINE_ID_PATH", &absent_machine_id)
                    .arg(h.root.path().join("profile"))
                    .spawn()
                    .unwrap(),
            );
        }
        h.events("end").len() == 1
    });
    assert_eq!(h.events("end")[0]["session"], s1);
    assert_eq!(h.events("end")[0]["outcome"], "unknown");
    h.stop("-TERM");

    // Immediate restart #2: next wake runs hook start, which must close s1's stale opening.
    let second = h.plan("normal");
    h.timer(1);
    h.boot_with(|cmd| {
        cmd.env("ONEIRON_MACHINE_ID_PATH", &absent_machine_id);
    });
    h.closed(2, "complete");
    let s2 = h.events("start")[1]["session"].as_str().unwrap().to_owned();
    assert_ne!(s1, s2);

    let room = h.room();
    let s1_turns = session_turns(&room, &s1);
    assert_eq!(s1_turns.len(), 1, "old killed session must have one turn");
    assert_eq!(
        s1_turns[0]["end"], "Complete",
        "next hook start must close the prior dead session's stale opening"
    );
    let s1_text = s1_turns[0]["messages"].to_string();
    assert!(
        s1_text.contains("ENDED WITHOUT AN END:"),
        "stale opening closure must carry ENDED WITHOUT AN END mark: {s1_text}"
    );

    let s2_turns = session_turns(&room, &s2);
    assert_eq!(s2_turns.len(), 1);
    assert_eq!(s2_turns[0]["end"], "Complete");
    assert!(s2_turns[0]["messages"].to_string().contains(&second));
    assert_eq!(h.events("end")[1]["turn"], s2_turns[0]["turn"]);

    h.stop("-TERM");
    assert_eq!(h.events("won").len(), 2);
    assert_eq!(h.events("end").len(), 2);
    assert_eq!(h.wake()["takes"], 2);
    assert_eq!(h.other(), other);
}

#[test]
fn missing_provisioning_record_blocks_admission_and_take() {
    let mut h = House::new();
    h.limits(1, 10, 60);
    h.control("paused");
    let carrier_made = h.root.path().join("carrier-P.made");
    let lead_made = h.root.path().join("lead-P.made");
    let carrier_saved = fs::read_to_string(&carrier_made).unwrap();
    let lead_saved = fs::read_to_string(&lead_made).unwrap();

    // Missing carrier-P.made without a .removed marker refuses arming.
    fs::remove_file(&carrier_made).unwrap();
    let out = h
        .command()
        .arg(h.root.path().join("profile"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(out.stderr, b"clock.invalid_profile\n");
    assert_eq!(h.wake()["takes"], 0);

    // Missing both .made records without .removed also refuses arming.
    fs::remove_file(&lead_made).unwrap();
    let out = h
        .command()
        .arg(h.root.path().join("profile"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(out.stderr, b"clock.invalid_profile\n");
    assert_eq!(h.wake()["takes"], 0);

    // Arm cleanly with both records, then remove carrier-P.made (and later both) while running.
    fs::write(&lead_made, &lead_saved).unwrap();
    fs::write(&carrier_made, &carrier_saved).unwrap();
    h.boot();
    until("armed carrier read", 10, || {
        h.receipts()
            .iter()
            .any(|r| r["verb"] == "talk.wake.read" && r["actor"]["id"] == h.profile["carrier"])
    });

    fs::remove_file(&carrier_made).unwrap();
    h.control("resumed");
    h.timer(1);
    h.assert_quiet(0);

    fs::remove_file(&lead_made).unwrap();
    h.assert_quiet(0);
    h.stop("-TERM");
}
