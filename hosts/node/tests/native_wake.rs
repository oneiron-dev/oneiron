//! End-to-end native wake delivery on disposable local vaults (no model, no network).

use core_base::fingerprint::{Id, Purpose};
use core_gate_bodies::core_body::part_b::vault::{ReceiptsOrder, ReceiptsPage, ReceiptsRecordAsk};
use core_rows::scope::Moment;
use host_door_client::{OwnKey, ask, call_as, fresh_name};
use host_node::clock::native::{
    AssignmentReference, Delivery, NativeHost, NativeReference, NativeTicket, Outcome, Permission,
    ResidentReference,
};
use host_node::clock::{ClockError, main as clock_main, main_with_native, read_profile, returns};
use serde_json::{Value, json};
use std::env;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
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
    move_company_in Q "$T/isolation" || exit 3
} >/dev/null
printf '%s\n' "$A_VAULT"
read -r line
"#;

const ATTACHED_HARNESS: &str = r#"#!/usr/bin/python3 -I
import json, os, pathlib, subprocess, sys
root = pathlib.Path(__file__).parent
session = os.environ['ONEIRON_SESSION']
server = json.loads(pathlib.Path('.mcp.json').read_text())['mcpServers']['oneiron']
p = subprocess.Popen([server['command']] + server['args'], env={**os.environ, **server['env']},
                     stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
def rpc(method, params, i=None):
    msg = dict(jsonrpc='2.0', method=method, params=params)
    if i: msg['id'] = i
    print(json.dumps(msg), file=p.stdin, flush=True)
    if i: return json.loads(p.stdout.readline())['result']
rpc('initialize', dict(protocolVersion='2025-06-18', capabilities={},
                       clientInfo=dict(name='attached-test', version='1')), 1)
rpc('notifications/initialized', {})
args = dict(kind='decision', title='attached-ok', text='attached '+session, tags=['audit'], about=[],
            overrides=dict(extraction=None, level=None, retention=None, archive_after_days=None),
            source='Observed', written_from=[], origin=None)
result = rpc('tools/call', dict(name='notes_create', arguments=dict(args=args)), 2)
assert not result.get('isError')
p.stdin.close()
assert p.wait() == 0
(root / 'attached_ran').write_text(session)
print('attached finished ' + session, flush=True)
"#;

const ANSWER: &str = "an answer in the room";
const JOB: &str = "a job's end in the room";
const TIMER: &str = "the wake the lead set: check the ledger";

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
            "timed out waiting for {what}"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

fn rows(path: &Path) -> Vec<Value> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn field(root: &Path, seat: &str, key: &str) -> String {
    let text = fs::read_to_string(root.join(format!("{seat}.made"))).unwrap();
    text.lines()
        .find_map(|line| line.strip_prefix(&format!("{key}=")))
        .unwrap()
        .into()
}

fn synthetic_id(tag: &str) -> String {
    Id::of(Purpose::new("test.native_wake"), &[tag.as_bytes()]).to_hex()
}

fn write_protected(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
}

struct HomeGuard {
    prev: Option<std::ffi::OsString>,
}

impl HomeGuard {
    fn set(path: &Path) -> Self {
        let prev = env::var_os("HOME");
        // SAFETY: integration test runs with --test-threads=1 and holds HomeGuard per scenario.
        unsafe { env::set_var("HOME", path) };
        Self { prev }
    }
}

impl Drop for HomeGuard {
    fn drop(&mut self) {
        // SAFETY: restoring HOME on test teardown.
        unsafe {
            match &self.prev {
                Some(v) => env::set_var("HOME", v),
                None => env::remove_var("HOME"),
            }
        }
    }
}

type BeforeTakeHook = Arc<dyn Fn(&Value) + Send + Sync>;
type AfterTakeHook = Arc<dyn Fn(&Value) -> bool + Send + Sync>;

struct SeatProxy {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl SeatProxy {
    fn start(
        socket_path: PathBuf,
        upstream: PathBuf,
        before_take: Option<BeforeTakeHook>,
        after_take: Option<AfterTakeHook>,
    ) -> Self {
        if socket_path.exists() {
            let _ = fs::remove_file(&socket_path);
        }
        let listener = UnixListener::bind(&socket_path).unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let before_fired = Arc::new(AtomicBool::new(false));
        let after_fired = Arc::new(AtomicBool::new(false));
        let handle = thread::spawn(move || {
            while !stop_bg.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let upstream = upstream.clone();
                        let before_take = before_take.clone();
                        let after_take = after_take.clone();
                        let before_fired = Arc::clone(&before_fired);
                        let after_fired = Arc::clone(&after_fired);
                        thread::spawn(move || {
                            handle_proxy_conn(
                                stream,
                                &upstream,
                                before_take.as_ref(),
                                after_take.as_ref(),
                                &before_fired,
                                &after_fired,
                            );
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            path: socket_path,
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for SeatProxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = UnixStream::connect(&self.path);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        let _ = fs::remove_file(&self.path);
    }
}

fn handle_proxy_conn(
    mut client: UnixStream,
    upstream: &Path,
    before_take: Option<&BeforeTakeHook>,
    after_take: Option<&AfterTakeHook>,
    before_fired: &AtomicBool,
    after_fired: &AtomicBool,
) {
    let _ = client.set_nonblocking(false);
    let mut reader = BufReader::new(client.try_clone().unwrap());
    let mut req_line = String::new();
    if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
        return;
    }
    let req: Value = serde_json::from_str(&req_line).unwrap_or(Value::Null);
    let is_take =
        req["method"] == "call" && req.pointer("/params/verb") == Some(&json!("talk.wake.take"));
    if is_take
        && let Some(hook) = before_take
        && before_fired
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    {
        hook(&req["params"]);
    }
    let Ok(mut backend) = UnixStream::connect(upstream) else {
        return;
    };
    if backend.write_all(req_line.as_bytes()).is_err() {
        return;
    }
    let mut back_reader = BufReader::new(backend);
    let mut resp_line = String::new();
    if back_reader.read_line(&mut resp_line).unwrap_or(0) == 0 {
        return;
    }
    let resp: Value = serde_json::from_str(&resp_line).unwrap_or(Value::Null);
    let took = is_take
        && resp.pointer("/result/answer") == Some(&json!("done"))
        && resp.pointer("/result/output/taken") == Some(&json!(true));
    if took
        && let Some(hook) = after_take
        && after_fired
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    {
        let drop_reply = hook(&resp);
        if drop_reply {
            return;
        }
    }
    let _ = client.write_all(resp_line.as_bytes());
}

struct NativeHouse {
    root: TempDir,
    vault: Child,
    program: PathBuf,
    vault_id: String,
    place: Value,
    room: String,
    lead: String,
    carrier: String,
    native_dir: PathBuf,
    ticket_path: PathBuf,
    resident_path: PathBuf,
    assignment_path: PathBuf,
    profile_path: PathBuf,
    log: PathBuf,
    slot_dir: PathBuf,
    _home: HomeGuard,
}

impl Drop for NativeHouse {
    fn drop(&mut self) {
        drop(self.vault.stdin.take());
        let _ = self.vault.wait();
    }
}

impl NativeHouse {
    fn new(convert_lead_role_free: bool) -> Self {
        let root = tempfile::tempdir().unwrap();
        let d = root.path();
        for dir in ["owner", "home", "OLD", "isolation", "native"] {
            fs::create_dir(d.join(dir)).unwrap();
        }
        fs::set_permissions(d.join("home"), fs::Permissions::from_mode(0o700)).unwrap();
        fs::set_permissions(d.join("native"), fs::Permissions::from_mode(0o700)).unwrap();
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
        let vault_id = id.trim().to_owned();
        assert_eq!(vault_id.len(), 66, "fixture did not start");

        let place: Value = serde_json::from_str(&field(d, "lead-P", "place")).unwrap();
        let room = field(d, "lead-P", "room");
        let lead = field(d, "lead-P", "person");
        let carrier = field(d, "carrier-P", "person");
        let world = place["world"].as_str().unwrap().to_owned();

        let native_dir = d.join("native");
        let ticket_path = native_dir.join("ticket.json");
        let resident_path = native_dir.join("resident.json");
        let assignment_path = native_dir.join("assignment.json");
        let profile_path = native_dir.join("profile.json");
        let slot_dir = d.join("home/.oneiron/clock").join(&vault_id).join(&world);
        let log = slot_dir.join("events.jsonl");

        let home = HomeGuard::set(&d.join("home"));
        let house = Self {
            root,
            vault,
            program,
            vault_id,
            place,
            room,
            lead,
            carrier,
            native_dir,
            ticket_path,
            resident_path,
            assignment_path,
            profile_path,
            log,
            slot_dir,
            _home: home,
        };
        let seat_path = house.root.path().join("a.seat");
        house.write_native_files(&seat_path, false);
        if convert_lead_role_free {
            house.convert_lead_to_role_free();
        }
        house
    }

    fn entries_json() -> Value {
        json!([
            {"name": "run", "when": "execute fast", "args": ["--model", "fixture-slate"]},
            {"name": "plan", "when": "decide carefully", "args": ["--model", "fixture-amber"]},
        ])
    }

    fn write_native_files(&self, seats: &Path, with_assignment: bool) {
        let ticket = json!({
            "vault": self.vault_id,
            "place": self.place,
            "room": self.room,
            "lead": self.lead,
            "carrier": self.carrier,
            "role": "native",
            "entries": ["run", "plan"],
        });
        write_protected(&self.ticket_path, &ticket.to_string());

        let resident = json!({
            "vault": self.vault_id,
            "place": self.place,
            "person": self.lead,
            "definition": synthetic_id("resident-def"),
            "version": 1,
            "digest": "a".repeat(64),
        });
        write_protected(&self.resident_path, &resident.to_string());

        let mut native_ref = json!({
            "ticket": self.ticket_path,
            "resident": self.resident_path,
        });
        if with_assignment {
            let assignment = json!({
                "table": self.place,
                "task": synthetic_id("task-id"),
                "builder": self.lead,
                "revision": 1,
                "digest": "b".repeat(64),
            });
            write_protected(&self.assignment_path, &assignment.to_string());
            native_ref["assignment"] = json!(self.assignment_path);
        }

        // Deliberately omit program, harness, resume, and .mcp.json: native branch has no kit.
        let profile = json!({
            "vault": self.vault_id,
            "place": self.place,
            "room": self.room,
            "lead": self.lead,
            "carrier": self.carrier,
            "seats": seats,
            "carrier_key": self.root.path().join("carrier-P"),
            "new": self.root.path().join("NEW"),
            "lead_key": self.root.path().join("lead-P"),
            "entries": Self::entries_json(),
            "native": native_ref,
        });
        write_protected(&self.profile_path, &profile.to_string());
    }

    fn owner(&self, params: Value) -> Value {
        owner_call_at(&self.root.path().join("a.keys/door"), params)
    }

    fn call(&self, seat: &str, verb: &str, args: Value) -> Value {
        let params = json!({"place": self.place, "verb": verb, "args": args});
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

    fn convert_lead_to_role_free(&self) {
        let shown = self.call("owner", "grant.show", Value::Null);
        let mut removed = 0;
        for pair in shown["grants"].as_array().unwrap() {
            let grant = &pair[0];
            let state = pair[1].as_str().unwrap_or_default();
            if state == "Standing"
                && grant["holder"]["id"].as_str() == Some(self.lead.as_str())
                && !grant["role"].is_null()
            {
                self.call("owner", "grant.take_back", json!({"grant": grant["id"]}));
                removed += 1;
            }
        }
        assert!(removed > 0, "expected initial member role grant on lead");
        self.call(
            "owner",
            "grant.give",
            json!({
                "holder": {"kind": "Person", "id": self.lead},
                "role": null,
                "powers": [
                    "memory.read",
                    "memory.write",
                    "talk.read.room",
                    "talk.turn.post",
                    "notes.create",
                    "notes.list",
                    "notes.find"
                ],
                "reach": {"At": self.place},
                "kind": "Ordinary",
                "line_maxima": {},
                "widens": null,
            }),
        );
        self.call(
            "owner",
            "checkin.write_mode_row",
            json!({
                "Put": {
                    "id": synthetic_id(&format!("lead-mode-{}", fresh_name())),
                    "about": {"Class": "checkin.class.reversible_work"},
                    "at": "Vault",
                    "whom": {"Person": self.lead},
                    "mode": "NeverAsk",
                    "author": {"PolicyHolder": self.owner_person_id()},
                }
            }),
        );
    }

    fn owner_person_id(&self) -> String {
        let shown = self.call("owner", "grant.show", Value::Null);
        for pair in shown["grants"].as_array().unwrap() {
            let grant = &pair[0];
            if pair[1] == "Standing" && grant["role"] == "owner" {
                return grant["holder"]["id"].as_str().unwrap().to_owned();
            }
        }
        panic!("no standing owner grant found");
    }

    fn limits(&self, gap: u64, cap: u64, deadline: u64) {
        let world = self.place["world"].as_str().unwrap();
        let fields = json!({"gap_s": {"Int": gap}, "per_hour": {"Int": cap}, "deadline_s": {"Int": deadline}});
        self.call(
            "owner",
            "setting.set",
            json!({
                "key": "talk.wake.clock",
                "place": "Vault",
                "value": {"Map": {(world): {"Map": fields}}},
            }),
        );
    }

    fn control(&self, title: &str) {
        note_as_owner(
            &self.root.path().join("a.keys/door"),
            &self.place,
            "wake-pause",
            title,
        );
    }

    fn timer_with_tags(&self, at: u64, extra_tags: &[&str]) {
        let mut tags = vec!["wake".to_owned()];
        tags.extend(extra_tags.iter().map(|s| (*s).to_owned()));
        self.call(
            "lead-P",
            "notes.create",
            json!({
                "kind": "plan",
                "title": format!("wake not before {at}"),
                "tags": tags,
                "about": [],
                "text": "the next wake's reason: check the ledger",
                "source": "Observed",
                "overrides": {
                    "extraction": null,
                    "level": null,
                    "retention": null,
                    "archive_after_days": null
                },
                "written_from": [],
                "origin": null,
            }),
        );
    }

    fn wake(&self) -> Value {
        self.call(
            "owner",
            "talk.wake.read",
            json!({"room": self.room, "lead": self.lead, "page": 64}),
        )
    }

    fn room(&self) -> Value {
        self.call(
            "owner",
            "talk.read.room",
            json!({"room": self.room, "after": null, "rows": 64}),
        )
    }

    fn other_room(&self) -> Value {
        let d = self.root.path();
        let place: Value = serde_json::from_str(&field(d, "lead-Q", "place")).unwrap();
        self.owner(json!({
            "place": place,
            "verb": "talk.read.room",
            "args": {"room": field(d, "lead-Q", "room"), "after": null, "rows": 64},
        }))["output"]
            .clone()
    }

    fn post_lead_turn(&self, text: &str) -> String {
        let head = self.room()["head"].clone();
        let posted = self.call(
            "lead-P",
            "talk.turn.post",
            json!({
                "placing": {
                    "room": self.room,
                    "thread": null,
                    "head": head,
                    "answers": null,
                    "addressed": [],
                    "once_for": null,
                    "continues": null,
                    "regenerates": null,
                    "started_session": null,
                },
                "parts": [{"text": text, "quote": null}],
                "end": "Complete",
            }),
        );
        posted["turn"].as_str().unwrap().to_owned()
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
            json!({
                "placing": {
                    "room": self.room,
                    "thread": null,
                    "head": head,
                    "answers": null,
                    "addressed": [],
                    "once_for": null,
                    "continues": null,
                    "regenerates": null,
                    "started_session": null,
                },
                "parts": [{"text": "proceed", "quote": null}],
                "end": "Complete",
            }),
        );
    }

    fn events(&self, kind: &str) -> Vec<Value> {
        rows(&self.log)
            .into_iter()
            .filter(|e| e["kind"] == kind)
            .collect()
    }

    fn receipts(&self) -> Vec<Value> {
        let mut all = Vec::new();
        let mut after = None;
        loop {
            let ask_req = ReceiptsRecordAsk {
                from: Moment(0),
                to: Moment(u64::MAX),
                after,
                under: None,
                order: ReceiptsOrder::Oldest,
                size: Some(32),
            };
            let raw = core_base::hex::encode(&postcard::to_allocvec(&ask_req).unwrap());
            let got = self.owner(json!({"verb": "vault.receipts", "args_raw": raw}));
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

    fn run_native_until_one(
        &self,
        mut on_deliver: impl FnMut(Delivery) -> Outcome,
    ) -> (ExitCode, usize) {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_cb = Arc::clone(&stop);
        let mut count = 0usize;
        let mut deliver = |d: Delivery| {
            count += 1;
            let outcome = on_deliver(d);
            stop_cb.store(true, Ordering::Release);
            outcome
        };
        let profile = self.profile_path.to_str().unwrap();
        let rc = main_with_native(&[profile], Some(NativeHost::with_stop(&mut deliver, stop)));
        (rc, count)
    }
}

fn owner_call_at(owner_door: &Path, params: Value) -> Value {
    let reply = ask(owner_door, "call", &params).unwrap();
    assert_eq!(
        reply["result"]["answer"], "done",
        "{}: {}",
        params["verb"], reply["error"]["data"]["word"]
    );
    reply["result"].clone()
}

fn note_as_owner(owner_door: &Path, place: &Value, tag: &str, title: &str) {
    owner_call_at(
        owner_door,
        json!({
            "place": place,
            "verb": "notes.create",
            "args": {
                "kind": "plan",
                "title": title,
                "tags": [tag],
                "about": [],
                "text": "the next wake's reason: control change",
                "source": "Observed",
                "overrides": {
                    "extraction": null,
                    "level": null,
                    "retention": null,
                    "archive_after_days": null
                },
                "written_from": [],
                "origin": null,
            },
        }),
    );
}

fn timer_as_lead(seat_door: &Path, lead_key: &Path, place: &Value, at: u64, entry_tag: &str) {
    let key = OwnKey::open(lead_key).unwrap();
    let params = json!({
        "place": place,
        "verb": "notes.create",
        "args": {
            "kind": "plan",
            "title": format!("wake not before {at}"),
            "tags": ["wake", entry_tag],
            "about": [],
            "text": "the next wake's reason: check the ledger",
            "source": "Observed",
            "overrides": {
                "extraction": null,
                "level": null,
                "retention": null,
                "archive_after_days": null
            },
            "written_from": [],
            "origin": null,
        },
    });
    let (reply, _) = call_as(seat_door, &key, &params.to_string()).unwrap();
    assert_eq!(
        reply["result"]["answer"], "done",
        "timer_as_lead failed: {reply}"
    );
}

fn revoke_lead_grants_at(owner_door: &Path, place: &Value, lead: &str) {
    let shown = owner_call_at(
        owner_door,
        json!({"place": place, "verb": "grant.show", "args": null}),
    )["output"]
        .clone();
    let mut taken = 0;
    for pair in shown["grants"].as_array().unwrap() {
        let grant = &pair[0];
        if pair[1] == "Standing" && grant["holder"]["id"].as_str() == Some(lead) {
            owner_call_at(
                owner_door,
                json!({"place": place, "verb": "grant.take_back", "args": {"grant": grant["id"]}}),
            );
            taken += 1;
        }
    }
    assert!(taken > 0, "expected standing grant for lead to revoke");
}

fn test_preflight_and_contract_refusals() {
    let h = NativeHouse::new(false);
    h.limits(1, 20, 60);
    h.control("resumed");
    let d = h.root.path();

    // Verify public type deserialization and round-trip.
    let ticket: NativeTicket =
        serde_json::from_str(&fs::read_to_string(&h.ticket_path).unwrap()).unwrap();
    assert_eq!(ticket.role, "native");
    let resident: ResidentReference =
        serde_json::from_str(&fs::read_to_string(&h.resident_path).unwrap()).unwrap();
    assert_eq!(resident.version, 1);

    // Valid native profile with optional assignment parses cleanly and has no .mcp.json.
    assert!(!d.join("NEW/.mcp.json").exists());
    h.write_native_files(&d.join("a.seat"), true);
    let parsed = read_profile(&h.profile_path).unwrap();
    assert_eq!(
        parsed.native,
        Some(NativeReference {
            ticket: h.ticket_path.clone(),
            resident: h.resident_path.clone(),
            assignment: Some(h.assignment_path.clone()),
        })
    );
    let assignment: AssignmentReference =
        serde_json::from_str(&fs::read_to_string(&h.assignment_path).unwrap()).unwrap();
    assert_eq!(assignment.revision, 1);
    h.write_native_files(&d.join("a.seat"), false);

    // 1. clock::main refuses any native profile with exit 2.
    assert_eq!(
        clock_main(&[h.profile_path.to_str().unwrap()]),
        ExitCode::from(2)
    );

    // 2. main_with_native refuses host: None with exit 2.
    assert_eq!(
        main_with_native(&[h.profile_path.to_str().unwrap()], None),
        ExitCode::from(2)
    );

    // 3. main_with_native refuses ordinary profile even when entries: Some(_) is present.
    let harness = d.join("ordinary-harness");
    fs::write(&harness, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&harness, fs::Permissions::from_mode(0o700)).unwrap();
    let ordinary_path = h.native_dir.join("ordinary.json");
    let ordinary = json!({
        "vault": h.vault_id,
        "place": h.place,
        "room": h.room,
        "lead": h.lead,
        "carrier": h.carrier,
        "seats": d.join("a.seat"),
        "carrier_key": d.join("carrier-P"),
        "new": d.join("NEW"),
        "lead_key": d.join("lead-P"),
        "program": h.program,
        "harness": harness,
        "resume": "fixed-resume",
        "entries": NativeHouse::entries_json(),
    });
    write_protected(&ordinary_path, &ordinary.to_string());
    assert!(read_profile(&ordinary_path).unwrap().native.is_none());
    let called = AtomicUsize::new(0);
    let mut deliver = |_: Delivery| {
        called.fetch_add(1, Ordering::AcqRel);
        Outcome::Success
    };
    assert_eq!(
        main_with_native(
            &[ordinary_path.to_str().unwrap()],
            Some(NativeHost::new(&mut deliver)),
        ),
        ExitCode::from(2)
    );
    assert_eq!(called.load(Ordering::Acquire), 0);

    // 4. Schema and protected-file rejections in read_profile.
    let base_profile: Value =
        serde_json::from_str(&fs::read_to_string(&h.profile_path).unwrap()).unwrap();
    let check_bad_profile = |name: &str, body: &str| {
        let p = h.native_dir.join(name);
        write_protected(&p, body);
        assert_eq!(
            read_profile(&p),
            Err(ClockError::InvalidProfile),
            "expected InvalidProfile for {name}"
        );
    };
    let mut null_native = base_profile.clone();
    null_native["native"] = Value::Null;
    check_bad_profile("null_native.json", &null_native.to_string());

    let mut null_assignment = base_profile.clone();
    null_assignment["native"]["assignment"] = Value::Null;
    check_bad_profile("null_assignment.json", &null_assignment.to_string());

    let mut missing_entries = base_profile.clone();
    missing_entries.as_object_mut().unwrap().remove("entries");
    check_bad_profile("missing_entries.json", &missing_entries.to_string());

    // Symlink ticket rejected.
    let sym_ticket = h.native_dir.join("ticket_link.json");
    symlink(&h.ticket_path, &sym_ticket).unwrap();
    let mut sym_prof = base_profile.clone();
    sym_prof["native"]["ticket"] = json!(sym_ticket);
    check_bad_profile("sym_ticket.json", &sym_prof.to_string());

    // Hardlink (nlink == 2) rejected.
    let hl_src = h.native_dir.join("ticket_hl_src.json");
    let hl_dst = h.native_dir.join("ticket_hl_dst.json");
    write_protected(&hl_src, &fs::read_to_string(&h.ticket_path).unwrap());
    fs::hard_link(&hl_src, &hl_dst).unwrap();
    let mut hl_prof = base_profile.clone();
    hl_prof["native"]["ticket"] = json!(hl_src);
    check_bad_profile("hl_ticket.json", &hl_prof.to_string());

    // Group-writable ticket (mode 0620) rejected.
    let gw_ticket = h.native_dir.join("ticket_gw.json");
    fs::write(&gw_ticket, fs::read(&h.ticket_path).unwrap()).unwrap();
    fs::set_permissions(&gw_ticket, fs::Permissions::from_mode(0o620)).unwrap();
    let mut gw_prof = base_profile.clone();
    gw_prof["native"]["ticket"] = json!(gw_ticket);
    check_bad_profile("gw_ticket.json", &gw_prof.to_string());

    // Ticket inside NEW rejected.
    let in_new = d.join("NEW/ticket.json");
    write_protected(&in_new, &fs::read_to_string(&h.ticket_path).unwrap());
    let mut new_prof = base_profile.clone();
    new_prof["native"]["ticket"] = json!(in_new);
    check_bad_profile("in_new.json", &new_prof.to_string());

    // Ticket inside clock store directory rejected.
    let in_store_dir = d.join("home/.oneiron/clock");
    fs::create_dir_all(&in_store_dir).unwrap();
    fs::set_permissions(d.join("home/.oneiron"), fs::Permissions::from_mode(0o700)).unwrap();
    fs::set_permissions(&in_store_dir, fs::Permissions::from_mode(0o700)).unwrap();
    let in_store = in_store_dir.join("ticket.json");
    write_protected(&in_store, &fs::read_to_string(&h.ticket_path).unwrap());
    let mut store_prof = base_profile.clone();
    store_prof["native"]["ticket"] = json!(in_store);
    check_bad_profile("in_store.json", &store_prof.to_string());
    fs::remove_file(&in_store).unwrap();

    // Path containing `..` rejected.
    let mut dotdot = base_profile.clone();
    dotdot["native"]["ticket"] = json!(h.native_dir.join("../native/ticket.json"));
    check_bad_profile("dotdot.json", &dotdot.to_string());

    // Ticket and resident pointing to same file rejected.
    let mut same_file = base_profile.clone();
    same_file["native"]["resident"] = json!(h.ticket_path);
    check_bad_profile("same_file.json", &same_file.to_string());

    // Duplicate JSON key inside ticket rejected.
    let dup_ticket = h.native_dir.join("ticket_dup.json");
    let mut dup_text = fs::read_to_string(&h.ticket_path).unwrap();
    dup_text.pop();
    dup_text.push_str(r#","role":"native"}"#);
    write_protected(&dup_ticket, &dup_text);
    let mut dup_prof = base_profile.clone();
    dup_prof["native"]["ticket"] = json!(dup_ticket);
    check_bad_profile("dup_ticket.json", &dup_prof.to_string());

    // Wrong ticket entry order rejected.
    let order_ticket = h.native_dir.join("ticket_order.json");
    let mut order_val: Value =
        serde_json::from_str(&fs::read_to_string(&h.ticket_path).unwrap()).unwrap();
    order_val["entries"] = json!(["plan", "run"]);
    write_protected(&order_ticket, &order_val.to_string());
    let mut order_prof = base_profile.clone();
    order_prof["native"]["ticket"] = json!(order_ticket);
    check_bad_profile("order_ticket.json", &order_prof.to_string());

    // Entry-only profile (entries present, no native binding, no harness/kit) refused everywhere.
    let mut entry_only = base_profile.clone();
    entry_only.as_object_mut().unwrap().remove("native");
    let entry_only_path = h.native_dir.join("entry_only.json");
    write_protected(&entry_only_path, &entry_only.to_string());
    assert_eq!(
        read_profile(&entry_only_path),
        Err(ClockError::InvalidProfile)
    );
    assert_eq!(
        clock_main(&[entry_only_path.to_str().unwrap()]),
        ExitCode::from(2)
    );
    assert_eq!(
        main_with_native(
            &[entry_only_path.to_str().unwrap()],
            Some(NativeHost::new(&mut deliver)),
        ),
        ExitCode::from(2)
    );
    assert_eq!(called.load(Ordering::Acquire), 0);

    // Swapped lead_key / carrier_key in profile refused by both read_profile and main_with_native.
    let mut swapped_keys = base_profile.clone();
    swapped_keys["lead_key"] = base_profile["carrier_key"].clone();
    swapped_keys["carrier_key"] = base_profile["lead_key"].clone();
    let swapped_keys_path = h.native_dir.join("swapped_keys.json");
    write_protected(&swapped_keys_path, &swapped_keys.to_string());
    assert_eq!(
        read_profile(&swapped_keys_path),
        Err(ClockError::InvalidProfile)
    );
    assert_eq!(
        main_with_native(
            &[swapped_keys_path.to_str().unwrap()],
            Some(NativeHost::new(&mut deliver)),
        ),
        ExitCode::from(2)
    );
    assert_eq!(called.load(Ordering::Acquire), 0);

    // 5. Lead still holds `role: "member"` from move_resident_in -> refused before take!
    h.timer_with_tags(1, &["wake-entry:plan"]);
    assert_eq!(
        main_with_native(
            &[h.profile_path.to_str().unwrap()],
            Some(NativeHost::new(&mut deliver)),
        ),
        ExitCode::from(2)
    );
    assert_eq!(called.load(Ordering::Acquire), 0);
    assert_eq!(h.wake()["takes"], 0);

    // Convert lead to role-free, then add a Vault-wide standing grant -> refused before take!
    h.convert_lead_to_role_free();
    h.call(
        "owner",
        "grant.give",
        json!({
            "holder": {"kind": "Person", "id": h.lead},
            "role": null,
            "powers": ["memory.read"],
            "reach": "Vault",
            "kind": "Ordinary",
            "line_maxima": {},
            "widens": null,
        }),
    );
    assert_eq!(
        main_with_native(
            &[h.profile_path.to_str().unwrap()],
            Some(NativeHost::new(&mut deliver)),
        ),
        ExitCode::from(2)
    );
    assert_eq!(called.load(Ordering::Acquire), 0);
    assert_eq!(h.wake()["takes"], 0);

    // Take back the Vault-wide grant so lead is cleanly scoped to profile.place.
    let take_back_matching = |holder: &str, only_vault: bool, only_role: bool| {
        let shown = h.call("owner", "grant.show", Value::Null);
        for pair in shown["grants"].as_array().unwrap() {
            let grant = &pair[0];
            if pair[1] == "Standing"
                && grant["holder"]["id"].as_str() == Some(holder)
                && (!only_vault || grant["reach"] == "Vault")
                && (!only_role || !grant["role"].is_null())
            {
                h.call("owner", "grant.take_back", json!({"grant": grant["id"]}));
            }
        }
    };
    take_back_matching(&h.lead, true, false);

    // Carrier holding an extra role at profile.place -> refused before take!
    h.call(
        "owner",
        "grant.give_role",
        json!({
            "holder": {"kind": "Person", "id": h.carrier},
            "role": "member",
            "reach": {"At": h.place},
        }),
    );
    assert_eq!(
        main_with_native(
            &[h.profile_path.to_str().unwrap()],
            Some(NativeHost::new(&mut deliver)),
        ),
        ExitCode::from(2)
    );
    assert_eq!(called.load(Ordering::Acquire), 0);
    assert_eq!(h.wake()["takes"], 0);
    take_back_matching(&h.carrier, false, true);

    // Carrier holding an extra role at Vault (beyond lead's place reach) -> refused before take!
    h.call(
        "owner",
        "grant.give_role",
        json!({
            "holder": {"kind": "Person", "id": h.carrier},
            "role": "member",
            "reach": "Vault",
        }),
    );
    assert_eq!(
        main_with_native(
            &[h.profile_path.to_str().unwrap()],
            Some(NativeHost::new(&mut deliver)),
        ),
        ExitCode::from(2)
    );
    assert_eq!(called.load(Ordering::Acquire), 0);
    assert_eq!(h.wake()["takes"], 0);
    take_back_matching(&h.carrier, false, true);

    // 6. Swapped .made records refused before take!
    let lead_made = d.join("lead-P.made");
    let carrier_made = d.join("carrier-P.made");
    let lead_saved = fs::read_to_string(&lead_made).unwrap();
    let carrier_saved = fs::read_to_string(&carrier_made).unwrap();
    fs::write(&lead_made, &carrier_saved).unwrap();
    fs::write(&carrier_made, &lead_saved).unwrap();
    assert_eq!(
        read_profile(&h.profile_path),
        Err(ClockError::InvalidProfile)
    );
    assert_eq!(
        main_with_native(
            &[h.profile_path.to_str().unwrap()],
            Some(NativeHost::new(&mut deliver)),
        ),
        ExitCode::from(2)
    );
    assert_eq!(called.load(Ordering::Acquire), 0);
    assert_eq!(h.wake()["takes"], 0);
    fs::write(&lead_made, &lead_saved).unwrap();
    fs::write(&carrier_made, &carrier_saved).unwrap();

    // Extra role granted to lead AFTER arming -> blocks taking and stays alive until stopped!
    h.control("paused");
    let profile_role = h.profile_path.to_str().unwrap().to_owned();
    let stop_role = Arc::new(AtomicBool::new(false));
    let stop_role_bg = Arc::clone(&stop_role);
    let cb_role = Arc::new(Mutex::new(0usize));
    let cb_role_bg = Arc::clone(&cb_role);
    let before_reads = h
        .receipts()
        .iter()
        .filter(|r| r["verb"] == "talk.wake.read" && r["actor"]["id"] == h.carrier)
        .count();
    let role_handle = thread::spawn(move || {
        let mut cb = |_: Delivery| {
            *cb_role_bg.lock().unwrap() += 1;
            Outcome::Success
        };
        main_with_native(
            &[&profile_role],
            Some(NativeHost::with_stop(&mut cb, stop_role_bg)),
        )
    });
    until("armed carrier wake read before extra role", 10, || {
        h.receipts()
            .iter()
            .filter(|r| r["verb"] == "talk.wake.read" && r["actor"]["id"] == h.carrier)
            .count()
            > before_reads
    });
    thread::sleep(Duration::from_millis(100));
    h.call(
        "owner",
        "grant.give_role",
        json!({
            "holder": {"kind": "Person", "id": h.lead},
            "role": "member",
            "reach": {"At": h.place},
        }),
    );
    let before_grant_shows = h
        .receipts()
        .iter()
        .filter(|r| r["verb"] == "grant.show" && r["actor"]["id"] == h.lead)
        .count();
    h.control("resumed");
    until("post-arming grant check after extra role", 10, || {
        h.receipts()
            .iter()
            .filter(|r| r["verb"] == "grant.show" && r["actor"]["id"] == h.lead)
            .count()
            > before_grant_shows
    });
    thread::sleep(Duration::from_millis(300));
    assert!(
        !role_handle.is_finished(),
        "post-arming extra role must keep serve loop alive until stopped"
    );
    assert_eq!(*cb_role.lock().unwrap(), 0);
    assert_eq!(h.wake()["takes"], 0);
    assert!(h.events("intent").is_empty());
    stop_role.store(true, Ordering::Release);
    let role_rc = role_handle.join().unwrap();
    assert_eq!(
        role_rc,
        ExitCode::SUCCESS,
        "post-arming extra role must exit SUCCESS on stop"
    );
    assert_eq!(*cb_role.lock().unwrap(), 0);
    assert_eq!(h.wake()["takes"], 0);
    take_back_matching(&h.lead, false, true);

    // 7. Protected ticket mutated AFTER arming -> blocks taking and stays alive until stopped!
    h.control("paused");
    let before_reads_ticket = h
        .receipts()
        .iter()
        .filter(|r| r["verb"] == "talk.wake.read" && r["actor"]["id"] == h.carrier)
        .count();
    let profile_str = h.profile_path.to_str().unwrap().to_owned();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);
    let cb_count = Arc::new(Mutex::new(0usize));
    let cb_bg = Arc::clone(&cb_count);
    let handle = thread::spawn(move || {
        let mut cb = |_: Delivery| {
            *cb_bg.lock().unwrap() += 1;
            Outcome::Success
        };
        main_with_native(
            &[&profile_str],
            Some(NativeHost::with_stop(&mut cb, stop_bg)),
        )
    });
    until("armed carrier wake read", 10, || {
        h.receipts()
            .iter()
            .filter(|r| r["verb"] == "talk.wake.read" && r["actor"]["id"] == h.carrier)
            .count()
            > before_reads_ticket
    });
    thread::sleep(Duration::from_millis(100));
    let reads_after_arm = h
        .receipts()
        .iter()
        .filter(|r| r["verb"] == "talk.wake.read" && r["actor"]["id"] == h.carrier)
        .count();
    // Mutate ticket bytes (still valid JSON, different digest) before resuming!
    let orig_ticket = fs::read_to_string(&h.ticket_path).unwrap();
    write_protected(&h.ticket_path, &format!("{orig_ticket}\n"));
    h.control("resumed");
    thread::sleep(Duration::from_millis(4500));
    assert!(
        !handle.is_finished(),
        "post-arming ticket mutation must keep serve loop alive until stopped"
    );
    assert_eq!(*cb_count.lock().unwrap(), 0);
    assert_eq!(h.wake()["takes"], 0);
    assert!(h.events("intent").is_empty());
    let reads_after_mutation = h
        .receipts()
        .iter()
        .filter(|r| r["verb"] == "talk.wake.read" && r["actor"]["id"] == h.carrier)
        .count();
    assert_eq!(
        reads_after_mutation, reads_after_arm,
        "mutated ticket must block wake reads after arming"
    );
    stop.store(true, Ordering::Release);
    let rc = handle.join().unwrap();
    assert_eq!(
        rc,
        ExitCode::SUCCESS,
        "post-arming ticket mutation must exit SUCCESS on stop"
    );
    assert_eq!(*cb_count.lock().unwrap(), 0);
    assert_eq!(h.wake()["takes"], 0);
}

fn test_listed_unnamed_typo_codue_and_malformed_deliveries() {
    let h = NativeHouse::new(true);
    h.limits(1, 20, 60);
    h.control("resumed");
    let q_turns_before = h.other_room()["turns"].as_array().unwrap().len();

    // 1a. Listed second entry ("plan"): delivers second entry with no default notice,
    //     pre-persisted intent/won/start, slot lock held, live revocable permission.
    h.timer_with_tags(1, &["wake-entry:plan"]);
    let mut captured_perm: Option<Permission> = None;
    let mut captured: Option<Delivery> = None;
    let mut kept_turn = String::new();
    let (rc, n) = h.run_native_until_one(|d| {
        assert!(d.permission.is_live());
        assert!(!d.permission.revoked());
        assert!(d.permission.remaining() > Duration::ZERO);
        assert!(d.permission.remaining() <= d.deadline);

        // Durable intent, won, and start are ALREADY persisted before callback runs.
        let kinds: Vec<String> = rows(&h.log)
            .into_iter()
            .map(|e| e["kind"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(kinds, ["intent", "won", "start"]);

        // Slot lock is held through the callback: another native clock gets Busy (exit 1).
        let lock_probe = File::open(&h.slot_dir).unwrap();
        assert!(lock_probe.try_lock().is_err(), "slot lock must be held");
        let mut dummy = |_: Delivery| Outcome::Success;
        assert_eq!(
            main_with_native(
                &[h.profile_path.to_str().unwrap()],
                Some(NativeHost::new(&mut dummy)),
            ),
            ExitCode::from(1)
        );

        kept_turn = h.post_lead_turn("completed listed plan entry");
        captured_perm = Some(d.permission.clone());
        captured = Some(d);
        Outcome::Complete {
            turn: kept_turn.clone(),
        }
    });
    assert_eq!(rc, ExitCode::SUCCESS);
    assert_eq!(n, 1);
    let d1 = captured.unwrap();
    assert_eq!(d1.takes, 1);
    assert_eq!(d1.requested.as_deref(), Some("plan"));
    assert_eq!(d1.entry, "plan");
    assert_eq!(d1.model, "fixture-amber");
    assert_eq!(d1.default_reason, None);
    assert_eq!(d1.default_notice, None);
    assert_eq!(
        d1.when_lines,
        vec![
            "Wake entry run: execute fast",
            "Wake entry plan: decide carefully",
        ]
    );
    assert!(d1.carried_holds.is_empty());
    assert_eq!(d1.task, TIMER);
    assert_eq!(d1.deadline, Duration::from_secs(60));
    assert_eq!(d1.receipt.len(), 66);
    // Cloned permission is revoked after callback completes.
    let perm_after = captured_perm.unwrap();
    assert!(perm_after.revoked());
    assert!(!perm_after.is_live());
    assert_eq!(perm_after.remaining(), Duration::ZERO);

    let starts = h.events("start");
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0]["requested"], "plan");
    assert_eq!(starts[0]["entry"], "plan");
    assert_eq!(starts[0]["model"], "fixture-amber");
    assert!(starts[0]["default_reason"].is_null());
    let ends = h.events("end");
    assert_eq!(ends.len(), 1);
    assert_eq!(ends[0]["outcome"], "complete");
    assert_eq!(ends[0]["code"], 0);
    assert_eq!(ends[0]["turn"], kept_turn);

    // Unentitled peer Q cannot read P's room and Q's room is untouched.
    let q_key = OwnKey::open(&h.root.path().join("lead-Q")).unwrap();
    let (q_probe, _) = call_as(
        &h.root.path().join("a.seat"),
        &q_key,
        &json!({
            "place": h.place,
            "verb": "talk.read.room",
            "args": {"room": h.room, "after": null, "rows": 1},
        })
        .to_string(),
    )
    .unwrap();
    assert_ne!(q_probe["result"]["answer"], "done");
    assert_eq!(
        h.other_room()["turns"].as_array().unwrap().len(),
        q_turns_before
    );

    // 1b. Unnamed (null) entry: delivers first entry without default notice.
    h.timer_with_tags(1, &[]);
    let mut d2_opt = None;
    let (rc, n) = h.run_native_until_one(|d| {
        d2_opt = Some(d);
        Outcome::Success
    });
    assert_eq!(rc, ExitCode::SUCCESS);
    assert_eq!(n, 1);
    let d2 = d2_opt.unwrap();
    assert_eq!(d2.takes, 2);
    assert_eq!(d2.requested, None);
    assert_eq!(d2.entry, "run");
    assert_eq!(d2.model, "fixture-slate");
    assert_eq!(d2.default_reason, None);
    assert_eq!(d2.default_notice, None);
    assert_eq!(h.events("end").last().unwrap()["outcome"], "success");

    // 2a. Unknown/typo entry PLUS co-due room answer: raw expectation matches,
    //     single take/start with first entry, distinct room-answer reason, one notice,
    //     and none again on restart.
    h.control("paused");
    h.timer_with_tags(1, &["wake-entry:plam"]);
    h.answer(false);
    h.control("resumed");
    let mut d3_opt = None;
    let (rc, n) = h.run_native_until_one(|d| {
        d3_opt = Some(d);
        Outcome::Success
    });
    assert_eq!(rc, ExitCode::SUCCESS);
    assert_eq!(n, 1);
    let d3 = d3_opt.unwrap();
    assert_eq!(d3.takes, 3);
    assert_eq!(d3.requested.as_deref(), Some("plam"));
    assert_eq!(d3.entry, "run");
    assert_eq!(d3.model, "fixture-slate");
    assert_eq!(d3.default_reason.as_deref(), Some("entry-not-listed"));
    assert_eq!(
        d3.default_notice.as_deref(),
        Some("Wake entry \"plam\" is not on your list; running \"run\".")
    );
    assert_eq!(d3.task, ANSWER);
    let start3 = h.events("start").last().unwrap().clone();
    assert_eq!(start3["requested"], "plam");
    assert_eq!(start3["entry"], "run");
    assert_eq!(start3["default_reason"], "entry-not-listed");

    // Restart check: nothing fires again after that combined take.
    assert_quiet_restart(&h, 3);

    // 2b. Unknown/typo entry PLUS co-due job end: distinct job-end reason, one notice, none on restart.
    h.control("paused");
    h.timer_with_tags(1, &["wake-entry:plam2"]);
    h.answer(true);
    h.control("resumed");
    let mut d4_opt = None;
    let (rc, n) = h.run_native_until_one(|d| {
        d4_opt = Some(d);
        Outcome::Success
    });
    assert_eq!(rc, ExitCode::SUCCESS);
    assert_eq!(n, 1);
    let d4 = d4_opt.unwrap();
    assert_eq!(d4.takes, 4);
    assert_eq!(d4.requested.as_deref(), Some("plam2"));
    assert_eq!(d4.entry, "run");
    assert_eq!(d4.default_reason.as_deref(), Some("entry-not-listed"));
    assert_eq!(
        d4.default_notice.as_deref(),
        Some("Wake entry \"plam2\" is not on your list; running \"run\".")
    );
    assert_eq!(d4.task, JOB);
    assert_quiet_restart(&h, 4);

    // 2c. Malformed timer entry (invalid name): raw `""` matches, first entry, invalid-entry notice,
    //     none again on restart.
    h.timer_with_tags(1, &["wake-entry:-bad"]);
    let mut d5_opt = None;
    let (rc, n) = h.run_native_until_one(|d| {
        d5_opt = Some(d);
        Outcome::Failed { code: Some(7) }
    });
    assert_eq!(rc, ExitCode::SUCCESS);
    assert_eq!(n, 1);
    let d5 = d5_opt.unwrap();
    assert_eq!(d5.takes, 5);
    assert_eq!(d5.requested.as_deref(), Some(""));
    assert_eq!(d5.entry, "run");
    assert_eq!(d5.model, "fixture-slate");
    assert_eq!(d5.default_reason.as_deref(), Some("invalid-entry"));
    assert_eq!(
        d5.default_notice.as_deref(),
        Some("Wake entry <invalid> is not on your list; running \"run\".")
    );
    let start5 = h.events("start").last().unwrap().clone();
    assert_eq!(start5["requested"], "");
    assert_eq!(start5["default_reason"], "invalid-entry");
    let end5 = h.events("end").last().unwrap().clone();
    assert_eq!(end5["outcome"], "failed");
    assert_eq!(end5["code"], 7);
    assert_quiet_restart(&h, 5);

    // 2d. Carried cap holds delivered and cleared by Outcome::Complete { turn },
    //     plus mid-run pause + immediate resume revokes Permission within one tick!
    h.limits(1, 5, 60); // 5 starts already happened in this hour -> cap triggers on next answer!
    h.answer(false);
    let stop_cap = Arc::new(AtomicBool::new(false));
    let stop_cap_bg = Arc::clone(&stop_cap);
    let profile_cap = h.profile_path.to_str().unwrap().to_owned();
    let cap_handle = thread::spawn(move || {
        let mut cb = |_: Delivery| Outcome::Success;
        main_with_native(
            &[&profile_cap],
            Some(NativeHost::with_stop(&mut cb, stop_cap_bg)),
        )
    });
    until("cap refusal recorded", 10, || {
        h.events("refused").iter().any(|e| e["rule"] == "cap")
    });
    stop_cap.store(true, Ordering::Release);
    assert_eq!(cap_handle.join().unwrap(), ExitCode::SUCCESS);
    let prof_for_holds = read_profile(&h.profile_path).unwrap();
    let holds = returns::read_holds(&prof_for_holds).unwrap();
    assert_eq!(holds.len(), 1);
    let expected_hold_line = format!("Carrying held: cap ({})", holds[0].suspension);

    // Raise cap and deliver: carried_holds carries the hold, and mid-run pause+resume revokes permission!
    h.limits(1, 20, 60);
    let mut d6_opt = None;
    let mut saw_revoked = false;
    let (rc, n) = h.run_native_until_one(|d| {
        assert_eq!(d.carried_holds, vec![expected_hold_line.clone()]);
        assert!(d.permission.is_live());
        // Pause and immediately resume (changing stop_revision): original revision must still revoke!
        h.control("paused");
        h.control("resumed");
        until("permission revoked within one tick", 4, || {
            d.permission.revoked()
        });
        assert!(!d.permission.is_live());
        assert_eq!(d.permission.remaining(), Duration::ZERO);
        saw_revoked = true;
        d6_opt = Some(d);
        Outcome::Stopped
    });
    assert_eq!(rc, ExitCode::SUCCESS);
    assert_eq!(n, 1);
    assert!(saw_revoked);
    assert_eq!(d6_opt.unwrap().takes, 6);
    assert_eq!(h.events("end").last().unwrap()["outcome"], "stopped");

    // Next wake completes with a turn and clears the carried hold!
    h.timer_with_tags(1, &["wake-entry:plan"]);
    let mut d7_opt = None;
    let (rc, n) = h.run_native_until_one(|d| {
        assert_eq!(d.carried_holds, vec![expected_hold_line.clone()]);
        let turn = h.post_lead_turn("clear carried hold");
        d7_opt = Some(d);
        Outcome::Complete { turn }
    });
    assert_eq!(rc, ExitCode::SUCCESS);
    assert_eq!(n, 1);
    assert_eq!(d7_opt.unwrap().takes, 7);
    assert!(returns::read_holds(&prof_for_holds).unwrap().is_empty());
}

fn assert_quiet_restart(h: &NativeHouse, expected_takes: u64) {
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);
    let profile = h.profile_path.to_str().unwrap().to_owned();
    let calls = Arc::new(Mutex::new(0usize));
    let calls_bg = Arc::clone(&calls);
    let before_reads = h
        .receipts()
        .iter()
        .filter(|r| r["verb"] == "talk.wake.read" && r["actor"]["id"] == h.carrier)
        .count();
    let handle = thread::spawn(move || {
        let mut cb = |_: Delivery| {
            *calls_bg.lock().unwrap() += 1;
            Outcome::Success
        };
        main_with_native(&[&profile], Some(NativeHost::with_stop(&mut cb, stop_bg)))
    });
    until("restart read tick", 10, || {
        h.receipts()
            .iter()
            .filter(|r| r["verb"] == "talk.wake.read" && r["actor"]["id"] == h.carrier)
            .count()
            > before_reads
    });
    thread::sleep(Duration::from_millis(250));
    stop.store(true, Ordering::Release);
    assert_eq!(handle.join().unwrap(), ExitCode::SUCCESS);
    assert_eq!(*calls.lock().unwrap(), 0);
    assert_eq!(h.wake()["takes"], expected_takes);
}

fn test_changed_selector_between_read_and_take() {
    let h = NativeHouse::new(true);
    h.limits(1, 20, 60);
    h.control("resumed");
    let d = h.root.path();

    // Write first typo timer ("typo_one"), which would map to first entry "run".
    h.timer_with_tags(1, &["wake-entry:typo_one"]);

    // Proxy intercepts talk.wake.take and writes a DIFFERENT typo ("typo_two") mapping to the same
    // first entry "run" right before forwarding the take request to the vault.
    let seat_door = d.join("a.seat");
    let lead_key = d.join("lead-P");
    let place = h.place.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let saw_raw_expect = Arc::new(AtomicBool::new(false));
    let saw_bg = Arc::clone(&saw_raw_expect);
    let before: BeforeTakeHook = Arc::new(move |params: &Value| {
        assert_eq!(
            params.pointer("/args/expect_entry").and_then(Value::as_str),
            Some("typo_one"),
            "clock must send raw selector typo_one in expect_entry"
        );
        saw_bg.store(true, Ordering::Release);
        timer_as_lead(&seat_door, &lead_key, &place, 1, "wake-entry:typo_two");
    });
    let proxy = SeatProxy::start(d.join("proxy.seat"), d.join("a.seat"), Some(before), None);
    h.write_native_files(&proxy.path, false);

    let stop_bg = Arc::clone(&stop);
    let profile = h.profile_path.to_str().unwrap().to_owned();
    let callbacks = Arc::new(Mutex::new(0usize));
    let cb_bg = Arc::clone(&callbacks);
    let handle = thread::spawn(move || {
        let mut cb = |_: Delivery| {
            *cb_bg.lock().unwrap() += 1;
            Outcome::Success
        };
        main_with_native(&[&profile], Some(NativeHost::with_stop(&mut cb, stop_bg)))
    });

    until("no-take recorded after selector change", 12, || {
        h.events("end").iter().any(|e| e["outcome"] == "no-take")
    });
    stop.store(true, Ordering::Release);
    assert_eq!(handle.join().unwrap(), ExitCode::SUCCESS);

    assert!(saw_raw_expect.load(Ordering::Acquire));
    assert_eq!(*callbacks.lock().unwrap(), 0, "no callback on refused take");
    assert_eq!(h.wake()["takes"], 0, "mark and count must stay unchanged");
    assert_eq!(h.wake()["entry"], "typo_two");
    assert!(h.events("won").is_empty());
    assert!(h.events("start").is_empty());
}

fn test_lost_take_and_reopen_reconcile() {
    let h = NativeHouse::new(true);
    h.limits(1, 20, 60);
    h.control("resumed");
    let d = h.root.path();

    h.timer_with_tags(1, &["wake-entry:plan"]);

    // Proxy lets talk.wake.take commit on vault (moving mark and takes 0 -> 1), then drops reply.
    let dropped = Arc::new(AtomicBool::new(false));
    let dropped_bg = Arc::clone(&dropped);
    let after: AfterTakeHook = Arc::new(move |resp: &Value| {
        assert_eq!(resp.pointer("/result/output/takes"), Some(&json!(1)));
        dropped_bg.store(true, Ordering::Release);
        true
    });
    let proxy = SeatProxy::start(d.join("proxy.seat"), d.join("a.seat"), None, Some(after));
    h.write_native_files(&proxy.path, false);

    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);
    let profile = h.profile_path.to_str().unwrap().to_owned();
    let callbacks = Arc::new(Mutex::new(0usize));
    let cb_bg = Arc::clone(&callbacks);
    let handle = thread::spawn(move || {
        let mut cb = |_: Delivery| {
            *cb_bg.lock().unwrap() += 1;
            Outcome::Success
        };
        main_with_native(&[&profile], Some(NativeHost::with_stop(&mut cb, stop_bg)))
    });
    until("unresolved uncertain recorded", 12, || {
        h.events("uncertain")
            .iter()
            .any(|e| e["prior_takes"] == 0 && e["resolved"] == false)
    });
    stop.store(true, Ordering::Release);
    assert_eq!(handle.join().unwrap(), ExitCode::SUCCESS);
    drop(proxy);

    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(*callbacks.lock().unwrap(), 0);
    assert_eq!(h.wake()["takes"], 1, "vault mark moved on lost take");
    assert!(h.events("won").is_empty());
    assert!(h.events("start").is_empty());

    // Reopen directly against a.seat: must reconcile uncertain (resolved: true) without inferring a
    // win or invoking callback!
    h.write_native_files(&d.join("a.seat"), false);
    let stop2 = Arc::new(AtomicBool::new(false));
    let stop2_bg = Arc::clone(&stop2);
    let profile2 = h.profile_path.to_str().unwrap().to_owned();
    let callbacks2 = Arc::new(Mutex::new(0usize));
    let cb2_bg = Arc::clone(&callbacks2);
    let handle2 = thread::spawn(move || {
        let mut cb = |_: Delivery| {
            *cb2_bg.lock().unwrap() += 1;
            Outcome::Success
        };
        main_with_native(&[&profile2], Some(NativeHost::with_stop(&mut cb, stop2_bg)))
    });
    until("reconciled uncertain on reopen", 12, || {
        h.events("uncertain")
            .iter()
            .any(|e| e["prior_takes"] == 0 && e["observed_takes"] == 1 && e["resolved"] == true)
    });
    thread::sleep(Duration::from_millis(300));
    stop2.store(true, Ordering::Release);
    assert_eq!(handle2.join().unwrap(), ExitCode::SUCCESS);
    assert_eq!(*callbacks2.lock().unwrap(), 0);
    assert!(h.events("won").is_empty());
    assert!(h.events("start").is_empty());

    // After reconciliation, a fresh due wake delivers cleanly once with takes == 2.
    h.timer_with_tags(1, &["wake-entry:plan"]);
    let mut delivered = None;
    let (rc, n) = h.run_native_until_one(|d| {
        delivered = Some(d);
        Outcome::Success
    });
    assert_eq!(rc, ExitCode::SUCCESS);
    assert_eq!(n, 1);
    let d_new = delivered.unwrap();
    assert_eq!(d_new.takes, 2);
    assert_eq!(d_new.entry, "plan");
}

fn test_pre_release_pause_and_withdrawal_stops() {
    // 1. Pre-release pause (and immediate resume changing stop_revision) after win, before release read.
    {
        let h = NativeHouse::new(true);
        h.limits(1, 20, 60);
        h.control("resumed");
        let d = h.root.path();
        h.timer_with_tags(1, &["wake-entry:plan"]);

        let owner_door = d.join("a.keys/door");
        let place = h.place.clone();
        let after: AfterTakeHook = Arc::new(move |_| {
            note_as_owner(&owner_door, &place, "wake-pause", "paused");
            note_as_owner(&owner_door, &place, "wake-pause", "resumed");
            false
        });
        let proxy = SeatProxy::start(d.join("proxy.seat"), d.join("a.seat"), None, Some(after));
        h.write_native_files(&proxy.path, false);

        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let profile = h.profile_path.to_str().unwrap().to_owned();
        let callbacks = Arc::new(Mutex::new(0usize));
        let cb_bg = Arc::clone(&callbacks);
        let handle = thread::spawn(move || {
            let mut cb = |_: Delivery| {
                *cb_bg.lock().unwrap() += 1;
                Outcome::Success
            };
            main_with_native(&[&profile], Some(NativeHost::with_stop(&mut cb, stop_bg)))
        });
        until("stopped-before-run after pre-release pause", 12, || {
            h.events("end")
                .iter()
                .any(|e| e["outcome"] == "stopped-before-run")
        });
        stop.store(true, Ordering::Release);
        assert_eq!(handle.join().unwrap(), ExitCode::SUCCESS);
        drop(proxy);

        assert_eq!(*callbacks.lock().unwrap(), 0, "callback must not run");
        assert_eq!(h.wake()["takes"], 1, "win was spent");
        assert_eq!(h.events("won").len(), 1);
        assert!(h.events("start").is_empty());

        h.write_native_files(&d.join("a.seat"), false);
        assert_quiet_restart(&h, 1);
    }

    // 2. Pre-release withdrawal (lead grant taken back after win, before fresh release read).
    {
        let h = NativeHouse::new(true);
        h.limits(1, 20, 60);
        h.control("resumed");
        let d = h.root.path();
        h.timer_with_tags(1, &["wake-entry:plan"]);

        let owner_door = d.join("a.keys/door");
        let place = h.place.clone();
        let lead = h.lead.clone();
        let after: AfterTakeHook = Arc::new(move |_| {
            revoke_lead_grants_at(&owner_door, &place, &lead);
            false
        });
        let proxy = SeatProxy::start(d.join("proxy.seat"), d.join("a.seat"), None, Some(after));
        h.write_native_files(&proxy.path, false);

        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let profile = h.profile_path.to_str().unwrap().to_owned();
        let callbacks = Arc::new(Mutex::new(0usize));
        let cb_bg = Arc::clone(&callbacks);
        let handle = thread::spawn(move || {
            let mut cb = |_: Delivery| {
                *cb_bg.lock().unwrap() += 1;
                Outcome::Success
            };
            main_with_native(&[&profile], Some(NativeHost::with_stop(&mut cb, stop_bg)))
        });
        until(
            "stopped-before-run after pre-release withdrawal",
            12,
            || {
                h.events("end")
                    .iter()
                    .any(|e| e["outcome"] == "stopped-before-run")
            },
        );
        stop.store(true, Ordering::Release);
        assert_eq!(handle.join().unwrap(), ExitCode::SUCCESS);
        drop(proxy);

        assert_eq!(*callbacks.lock().unwrap(), 0, "callback must not run");
        assert_eq!(h.wake()["takes"], 1, "win was spent");
        assert_eq!(h.events("won").len(), 1);
        assert!(h.events("start").is_empty());

        // Confirm lead truly lost access and cannot re-arm native clock while withdrawn.
        h.write_native_files(&d.join("a.seat"), false);
        let mut cb = |_: Delivery| Outcome::Success;
        assert_eq!(
            main_with_native(
                &[h.profile_path.to_str().unwrap()],
                Some(NativeHost::new(&mut cb)),
            ),
            ExitCode::from(2)
        );
        // Re-granting lead does NOT replay the already-spent win on restart.
        h.call(
            "owner",
            "grant.give",
            json!({
                "holder": {"kind": "Person", "id": h.lead},
                "role": null,
                "powers": ["memory.read", "talk.read.room"],
                "reach": {"At": h.place},
                "kind": "Ordinary",
                "line_maxima": {},
                "widens": null,
            }),
        );
        assert_quiet_restart(&h, 1);
    }
}

fn test_attached_legacy_path_unchanged() {
    let h = NativeHouse::new(false);
    let d = h.root.path();
    // Write .mcp.json and ordinary profile (native: None) just like the attached kit path.
    let kit_txt = fs::read_to_string(d.join("NEW/.oneiron/kit.txt")).unwrap();
    let mcp = kit_txt
        .lines()
        .find(|line| line.starts_with(r#"{"mcpServers""#))
        .unwrap();
    fs::write(d.join("NEW/.mcp.json"), mcp).unwrap();
    let harness = d.join("attached-harness");
    fs::write(&harness, ATTACHED_HARNESS).unwrap();
    fs::set_permissions(&harness, fs::Permissions::from_mode(0o700)).unwrap();

    let profile_path = d.join("attached-profile.json");
    let profile = json!({
        "vault": h.vault_id,
        "place": h.place,
        "room": h.room,
        "lead": h.lead,
        "carrier": h.carrier,
        "seats": d.join("a.seat"),
        "carrier_key": d.join("carrier-P"),
        "new": d.join("NEW"),
        "lead_key": d.join("lead-P"),
        "program": h.program,
        "harness": harness,
        "resume": "attached-fixed",
    });
    write_protected(&profile_path, &profile.to_string());
    assert!(read_profile(&profile_path).unwrap().native.is_none());

    h.limits(1, 20, 60);
    h.control("resumed");
    h.timer_with_tags(epoch().saturating_sub(1), &[]);

    let mut child = Command::new(&h.program)
        .env_clear()
        .env("HOME", d.join("home"))
        .args(["host", "clock", profile_path.to_str().unwrap()])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    until("attached legacy turn completes", 20, || {
        h.events("end").iter().any(|e| e["outcome"] == "complete")
    });
    assert!(d.join("attached_ran").exists());
    assert_eq!(h.wake()["takes"], 1);
    assert!(
        Command::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .status()
            .unwrap()
            .success()
    );
    until("attached clock exits cleanly", 5, || {
        child.try_wait().unwrap().is_some()
    });
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success() && out.stderr.is_empty() && out.stdout.is_empty(),
        "attached clock exit {:?} stderr={}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn native_wake() {
    test_preflight_and_contract_refusals();
    test_listed_unnamed_typo_codue_and_malformed_deliveries();
    test_changed_selector_between_read_and_take();
    test_lost_take_and_reopen_reconcile();
    test_pre_release_pause_and_withdrawal_stops();
    test_attached_legacy_path_unchanged();
}
