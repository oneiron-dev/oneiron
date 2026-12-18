//! Local wake mark, host journal and lead hook, observed independently through the Owner door.
#[path = "../src/clock/record.rs"]
mod record;

use core_gate::types::CallId;
use record::{Decision, Request, Store, Time};
use serde_json::{Value, json};
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Instant, SystemTime};
use tempfile::TempDir;

// Both copies of this fixture vault are local. Keep the Owner key out of both seats.
const VAULT: &str = r#"
umask 077
. tools/m3/carrier.sh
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
    move_company_in P "$T/NEW" && carrier_make P || exit 2
    move_company_in Q "$T/isolation" || exit 3
} >/dev/null
printf '%s\n' "$A_VAULT"
read -r line
"#;

struct Vault {
    host: Child,
    tmp: TempDir,
    program: PathBuf,
}

impl Drop for Vault {
    fn drop(&mut self) {
        drop(self.host.stdin.take());
        self.host.wait().unwrap();
    }
}

fn profiles(root: &Path, vault: &str, world: &str) {
    fs::create_dir(root.join("records")).unwrap();
    for name in ["primary", "other"] {
        let profile = json!({"vault":vault, "world":world, "name":name});
        fs::write(root.join(name), profile.to_string()).unwrap();
    }
}

fn open(profile: &Path) -> std::io::Result<Store> {
    let p: Value = serde_json::from_slice(&fs::read(profile)?)?;
    Store::open(
        &profile.parent().unwrap().join("records"),
        p["vault"].as_str().unwrap(),
        p["world"].as_str().unwrap(),
    )
}

#[test]
fn competing_profile() {
    // Standalone, contend against our own live controller. When invoked by clock_attempts
    // the second profile points at that process's real P. The assertion is identical.
    let local = tempfile::tempdir().unwrap();
    profiles(local.path(), "vault", "P");
    let _held = open(&local.path().join("primary")).unwrap();
    let profile = env::var_os("ATTEMPT_OTHER_PROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| local.path().join("other"));
    assert_eq!(open(&profile).err().unwrap().kind(), ErrorKind::WouldBlock);
}

fn contend(root: &Path) {
    let peer = Command::new(env::current_exe().unwrap())
        .args(["--exact", "competing_profile"])
        .env_clear()
        .env("ATTEMPT_OTHER_PROFILE", root.join("other"))
        .output()
        .unwrap();
    assert!(peer.status.success());
    assert!(String::from_utf8_lossy(&peer.stdout).contains("1 passed"));
}

fn journal(root: &Path) -> PathBuf {
    let mut slots = fs::read_dir(root).unwrap();
    let path = slots.next().unwrap().unwrap().path();
    assert!(slots.next().is_none());
    path.join("events.json")
}

impl Vault {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        for dir in ["owner", "home", "NEW", "isolation"] {
            fs::create_dir(tmp.path().join(dir)).unwrap();
        }
        let program = env::var_os("M1_PROGRAM")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_BIN_EXE_host-node")).with_file_name("oneiron")
            });
        assert!(program.is_file());
        let host = Command::new("/bin/bash")
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .args(["-c", VAULT])
            .env_clear()
            .env("M1_PROGRAM", &program)
            .env("M1_CONFIG", "/dev/null")
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", tmp.path().join("owner"))
            .env("T", tmp.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut v = Self { host, tmp, program };
        let mut id = String::new();
        BufReader::new(v.host.stdout.take().unwrap())
            .read_line(&mut id)
            .unwrap();
        assert!(!id.trim().is_empty(), "starting local vault");
        profiles(v.tmp.path(), id.trim(), &v.field("lead-P", "place"));
        v
    }

    fn field(&self, seat: &str, key: &str) -> String {
        let made = self.tmp.path().join(format!("{seat}.made"));
        fs::read_to_string(made)
            .unwrap()
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{key}=")))
            .unwrap()
            .to_owned()
    }

    fn controller(&self) -> Store {
        open(&self.tmp.path().join("primary")).unwrap()
    }

    fn disk(&self) -> Vec<Value> {
        let file = journal(&self.tmp.path().join("records"));
        let mut data: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        assert_eq!(data["world"], self.field("lead-P", "place"));
        serde_json::from_value(data["events"].take()).unwrap()
    }

    fn call(&self, seat: &str, lead: &str, verb: &str, args: Value, name: Option<&str>) -> Value {
        let root = self.tmp.path();
        let mut cmd = Command::new(&self.program);
        cmd.current_dir(root).env_clear();
        if seat == "owner" {
            cmd.env("ONEIRON_DOOR", root.join("a.keys/door"));
        } else {
            cmd.env("ONEIRON_DOOR", root.join("a.seat"))
                .arg("--as")
                .arg(root.join(seat));
        }
        cmd.args([
            "call",
            verb,
            "--place",
            &self.field(lead, "place"),
            &args.to_string(),
        ]);
        if let Some(call) = name {
            cmd.args(["--call", call]);
        }
        let result = cmd.output().unwrap();
        serde_json::from_slice(&result.stdout).expect("door answer")
    }

    fn room(&self, lead: &str) -> Value {
        let args = json!({"room":self.field(lead,"room"),"rows":100,"after":null});
        let reply = self.call("owner", lead, "talk.read.room", args, None);
        assert_eq!(reply["answer"], "done");
        reply["output"].clone()
    }

    fn wake(&self, lead: &str, call: Option<&str>) -> Value {
        let args = json!({"room":self.field(lead,"room"), "lead":self.field(lead,"person"),
            "page":64});
        let verb = if call.is_some() {
            "talk.wake.take"
        } else {
            "talk.wake.read"
        };
        self.call("carrier-P", lead, verb, args, call)
    }

    fn set_wake(&self, name: &str, title: &str) -> String {
        let args = json!({"kind":"plan","title":title,
            "text":format!("the next wake's reason: {name}"),
            "tags":["wake"],"about":[],"source":"Observed","written_from":[],"origin":null,
            "overrides":{"extraction":null,"level":null,"retention":null,
                "archive_after_days":null}});
        let made = self.call("lead-P", "lead-P", "notes.create", args, None);
        assert_eq!(
            made["answer"], "done",
            "notes.create: {}",
            made["data"]["word"]
        );
        made["output"]["note"].as_str().unwrap().into()
    }

    fn due(&self, name: &str) -> Request {
        // A genuinely due lead note. Injected clock instants never reach the vault.
        let due_token = self.set_wake(name, "wake not before 0");
        let read = self.wake("lead-P", None);
        let reason = format!("the wake the lead set: {name}");
        assert_eq!(read["output"]["line"], format!("due now: {reason}"));
        let carrier = self.field("carrier-P", "person");
        assert_eq!(read["receipt"]["actor"]["id"], carrier);
        Request {
            session: name.to_owned(),
            call: format!("take-{name}"),
            lead: self.field("lead-P", "person"),
            carrier,
            reason,
            due_token,
            prior_takes: read["output"]["takes"].as_u64().unwrap(),
            gap_s: 60,
            per_hour: 2,
            busy: false,
        }
    }

    fn refuse(&self, store: &mut Store, req: &Request, second: u64, decision: Decision) {
        assert_eq!(store.admit(req, at(second)).unwrap(), decision);
        let read = self.wake("lead-P", None);
        assert_eq!(read["output"]["takes"], req.prior_takes);
        assert_eq!(read["output"]["line"], format!("due now: {}", req.reason));
        assert_eq!(self.disk(), store.events());
    }
}

// A local Claude stand-in, with just the lead's seat, making the actual kit hook calls.
const CLAUDE: &str = r#"
import json, os, subprocess
s = os.environ['ONEIRON_SESSION']
for verb, event in [('start', 'UserPromptSubmit'), ('end', 'Stop')]:
    payload = dict(session_id=s, hook_event_name=event, prompt='check local ledger')
    if verb == 'end': payload['last_assistant_message'] = 'local check complete'
    p = subprocess.run([os.environ['ONEIRON_PROGRAM'], 'hook', verb], input=json.dumps(payload),
                       text=True, capture_output=True, check=True)
    if verb == 'end':
        kept = next(line for line in p.stdout.splitlines() if line.startswith('kept turn '))
        print(kept.split()[2])
"#;

fn at(second: u64) -> Time {
    Time {
        elapsed_ms: second * 1000,
        wall_ms: SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64,
        boot_id: fs::read_to_string("/proc/sys/kernel/random/boot_id")
            .unwrap()
            .trim()
            .to_owned(),
    }
}

fn run_lead(v: &Vault, store: &mut Store, req: &Request) {
    let root = v.tmp.path();
    let slot = store.slot().unwrap();
    let before = Instant::now();
    let output = Command::new("/usr/bin/python3")
        .args(["-I", "-c", CLAUDE])
        .current_dir(root.join("NEW"))
        .env_clear()
        .env("HOME", root.join("home"))
        .env("ONEIRON_AS", root.join("lead-P"))
        .env("ONEIRON_DOOR", root.join("a.seat"))
        .env("ONEIRON_PLACE", v.field("lead-P", "place"))
        .env("ONEIRON_ROOM", v.field("lead-P", "room"))
        .env("ONEIRON_SESSION", &req.session)
        .env("ONEIRON_PROGRAM", &v.program)
        .output()
        .unwrap();
    let elapsed_ms = before.elapsed().as_millis() as u64;
    drop(slot);
    assert!(output.status.success());
    let page = v.room("lead-P");
    let session = format!("session: {}", req.session);
    let turns: Vec<_> = page["turns"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["messages"].to_string().contains(&session))
        .collect();
    assert_eq!(turns.len(), 1);
    let kept = std::str::from_utf8(&output.stdout).unwrap().trim();
    assert_eq!(turns[0]["turn"], kept);
    assert_eq!(turns[0]["row"]["author"], req.lead);
    assert_eq!(turns[0]["end"], "Complete");
    assert_eq!(v.disk().last().unwrap()["kind"], "start");
    store
        .close(
            &req.session,
            "success",
            output.status.code(),
            None,
            Some(elapsed_ms),
        )
        .unwrap();
    let end = v.disk().pop().unwrap();
    assert_eq!(end["elapsed_ms"], elapsed_ms);
    assert_eq!(end["outcome"], "success");
    assert_eq!(end["code"], 0);
    assert!(end["signal"].is_null());
    eprintln!("{}: hooks and child reaped in {elapsed_ms} ms", req.session);
}

fn attempt(v: &Vault, store: &mut Store, req: &Request, second: u64) {
    let index = store.events().len();
    assert_eq!(store.admit(req, at(second)).unwrap(), Decision::Admit);
    let intent = &v.disk()[index];
    assert_eq!(intent["kind"], "intent");
    assert_eq!(intent["call"], req.call);
    assert_eq!(intent["prior_takes"], req.prior_takes);
    let reply = v.wake("lead-P", Some(&req.call));
    let receipt = &reply["receipt"];
    let call = CallId::of(&[req.call.as_bytes()]);
    assert_eq!(receipt["call"], call.id().to_hex());
    assert_eq!(receipt["actor"]["id"], req.carrier);
    let got = &reply["output"];
    assert_eq!(got["taken"], true);
    let takes = got["takes"].as_u64().unwrap();
    assert_eq!(takes, req.prior_takes + 1);
    let reason = got["line"]
        .as_str()
        .unwrap()
        .strip_prefix("taken: ")
        .unwrap();
    assert_eq!(reason, req.reason);
    store
        .won(&req.session, takes, receipt["id"].as_str().unwrap(), reason)
        .unwrap();
    store.start(&req.session, at(second)).unwrap();
    let log = v.disk();
    for event in &log[index + 1..] {
        assert_eq!(event["receipt"], receipt["id"]);
        assert_eq!(event["takes"], takes);
        assert_eq!(event["reason"], reason);
    }
    assert_eq!(log[index + 2]["kind"], "start");
    assert_eq!(log[index + 2]["elapsed_ms"], second * 1000);
    run_lead(v, store, req);
    let log = v.disk();
    let events = &log[index..];
    assert!(events.iter().all(|e| e["session"] == req.session));
    let kinds: Vec<_> = events.iter().map(|e| e["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["intent", "won", "start", "end"]);
    assert_eq!(v.wake("lead-P", None)["output"]["takes"], takes);
}

fn check_block(
    store: &Store,
    count: usize,
    rule: &str,
    observed: u64,
    bound: u64,
    at: Option<u64>,
) {
    let refused: Vec<_> = store
        .events()
        .iter()
        .filter(|e| e["kind"] == "refused")
        .collect();
    assert_eq!(refused.len(), count);
    let last = refused.last().unwrap();
    assert_eq!(last["rule"], rule);
    assert_eq!(last["observed"], observed);
    assert_eq!(last["bound"], bound);
    assert_eq!(last["eligible_ms"], json!(at));
}

#[test]
fn clock_attempts() {
    let v = Vault::new();
    let control = v.room("lead-Q");
    assert_ne!(v.field("lead-P", "place"), v.field("lead-Q", "place"));
    assert_eq!(
        v.wake("lead-Q", None)["data"]["word"],
        "grant.missing_power"
    );
    let mut store = v.controller();
    assert!(store.recover(None).unwrap());
    contend(v.tmp.path());
    attempt(&v, &mut store, &v.due("first"), 0);
    let mut next = v.due("waiting");
    v.refuse(&mut store, &next, 55, Decision::Gap);
    let cleanup = store.slot().unwrap();
    drop(store);
    contend(v.tmp.path());
    drop(cleanup);
    let mut store = v.controller();
    assert!(store.recover(None).unwrap());
    next.session = "poll-again".into();
    next.call = "different-call".into();
    v.refuse(&mut store, &next, 59, Decision::Gap);
    check_block(&store, 1, "gap", 55000, 60000, Some(60000));
    let changed = v.due("second");
    v.refuse(&mut store, &changed, 59, Decision::Gap);
    check_block(&store, 2, "gap", 59000, 60000, Some(60000));
    assert_eq!(
        store.events().last().unwrap()["due_token"],
        changed.due_token
    );
    attempt(&v, &mut store, &changed, 60);
    let mut third = v.due("third");
    third.busy = true;
    v.refuse(&mut store, &third, 119, Decision::Busy);
    check_block(&store, 3, "busy", 1, 0, None);
    third.busy = false;
    v.refuse(&mut store, &third, 119, Decision::Gap);
    check_block(&store, 4, "gap", 59000, 60000, Some(120000));
    v.refuse(&mut store, &third, 120, Decision::Cap);
    v.refuse(&mut store, &third, 3599, Decision::Cap);
    check_block(&store, 5, "cap", 3, 2, Some(3600000));
    attempt(&v, &mut store, &third, 3600);
    lost_reply(&v, store);
    assert_eq!(v.room("lead-Q"), control);
}

// Crash after the door committed the take but before won. No replay, attribution or exit.
fn lost_reply(v: &Vault, mut store: Store) {
    let req = v.due("lost");
    assert_eq!(store.admit(&req, at(3660)).unwrap(), Decision::Admit);
    let reply = v.wake("lead-P", Some(&req.call));
    assert_eq!(reply["output"]["taken"], true);
    drop(store);
    let mut store = v.controller();
    assert!(!store.recover(None).unwrap());
    assert!(store.start(&req.session, at(3660)).is_err());
    assert!(store.admit(&req, at(7260)).is_err());
    let pending = store.events().last().unwrap();
    assert_eq!(pending["kind"], "uncertain");
    assert_eq!(pending["call"], req.call);
    let held = store.events().len();
    drop(store);
    let mut store = v.controller();
    assert!(!store.recover(Some(req.prior_takes)).unwrap());
    assert_eq!(store.events().len(), held);
    let read = v.wake("lead-P", None);
    let takes = read["output"]["takes"].as_u64().unwrap();
    assert_eq!(takes, req.prior_takes + 1);
    assert!(store.recover(Some(takes)).unwrap());
    assert!(store.admit(&req, at(7260)).is_err());
    assert!(
        store
            .events()
            .iter()
            .filter(|e| e["session"] == req.session)
            .all(|e| e["kind"] == "intent" || e["kind"] == "uncertain")
    );
    let later = v.due("later");
    assert_eq!(store.admit(&later, at(7260)).unwrap(), Decision::Admit);
    // The lead defers the wake between read and take. A no-take cannot authorize a start.
    v.set_wake("deferred", "wake on a turn in the room");
    let no = v.wake("lead-P", Some(&later.call));
    assert_eq!(no["output"]["taken"], false);
    store
        .close(&later.session, "no-take", None, None, None)
        .unwrap();
    assert!(store.start(&later.session, at(7260)).is_err());
    assert_eq!(v.disk(), store.events());
}

fn request(name: &str, prior_takes: u64) -> Request {
    Request {
        session: name.into(),
        call: format!("take-{name}"),
        lead: "L".into(),
        carrier: "C".into(),
        reason: "due".into(),
        due_token: name.into(),
        prior_takes,
        gap_s: 60,
        per_hour: 1,
        busy: false,
    }
}

#[test]
fn recovery_spends_a_win_and_counts_an_unfinished_start_once() {
    let root = tempfile::tempdir().unwrap();
    let open = || Store::open(root.path(), "vault", "P").unwrap();
    let mut store = open();
    let a = request("a", 0);
    assert_eq!(store.admit(&a, at(1)).unwrap(), Decision::Admit);
    assert!(store.start("a", at(1)).is_err());
    assert!(store.won("a", 2, "receipt", "wrong count").is_err());
    store.won("a", 1, "one", "actual").unwrap();
    drop(store);
    let mut store = open();
    assert!(store.start("a", at(1)).is_err());
    assert!(store.recover(None).unwrap());
    assert_eq!(
        store.events().last().unwrap()["outcome"],
        "stopped-before-run"
    );
    let b = request("b", 1);
    assert_eq!(store.admit(&b, at(2)).unwrap(), Decision::Admit);
    store.won("b", 2, "two", "changed").unwrap();
    store.start("b", at(10)).unwrap();
    assert!(
        store
            .close("b", "success", Some(1), None, Some(20))
            .is_err()
    );
    drop(store);
    let mut store = open();
    let c = request("c", 2);
    assert!(store.admit(&c, at(20)).is_err());
    assert!(store.recover(None).unwrap());
    assert!(store.recover(None).unwrap());
    let end = store.events().last().unwrap();
    assert_eq!(end["outcome"], "unknown");
    assert!(end["code"].is_null() && end["signal"].is_null() && end["elapsed_ms"].is_null());
    assert_eq!(
        store
            .events()
            .iter()
            .filter(|e| e["outcome"] == "unknown")
            .count(),
        1
    );
    let reboot = |s| Time {
        boot_id: "another".into(),
        wall_ms: u64::MAX,
        ..at(s)
    };
    assert_eq!(store.admit(&c, reboot(59)).unwrap(), Decision::Gap);
    assert_eq!(store.admit(&c, reboot(3599)).unwrap(), Decision::Cap);
    assert_eq!(store.admit(&c, reboot(3600)).unwrap(), Decision::Admit);
    store.won("c", 3, "three", "due").unwrap();
    store
        .close("c", "stopped-before-run", None, None, None)
        .unwrap();
    assert!(
        store
            .close("c", "stopped-before-run", None, None, None)
            .is_err()
    );
}

#[test]
fn a_failed_commit_or_lost_journal_cannot_reset_the_slot() {
    let root = tempfile::tempdir().unwrap();
    let open = || Store::open(root.path(), "vault", "P");
    let mut store = open().unwrap();
    let file = journal(root.path());
    let stage = file.with_file_name("events.next");
    let a = request("a", 0);
    fs::create_dir(&stage).unwrap();
    assert!(store.admit(&a, at(0)).is_err());
    assert!(store.events().is_empty());
    fs::remove_dir(stage).unwrap();
    assert!(store.admit(&a, at(0)).is_err());
    drop(store);
    let mut store = open().unwrap();
    assert_eq!(store.admit(&a, at(0)).unwrap(), Decision::Admit);
    let mut data: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    data["events"] = json!([]);
    fs::write(&file, data.to_string()).unwrap();
    assert!(store.recover(None).is_err());
    drop(store);
    assert!(open().is_err());
    fs::remove_file(file).unwrap();
    assert!(open().is_err());
    assert!(Store::open(root.path(), "vault", "Q").is_ok());
    assert!(Store::open(root.path(), "vault2", "P").is_ok());
}
