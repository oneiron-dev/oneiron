//! End-to-end checks of `jg-one-day-from-the-resident-kit` against a live `oneiron` home: the pack's one added
//! Setting key (`agentdef.skill_limits`), the Owner's override through `setting.set`/`setting.read`, and the host
//! entry `python3 -I tools/house/jobs_grants/day.py` (plan, run, resume, serve-once) driving local typed peers.
//! The peers sit beside a byte-identical copy of day.py, as the fixed siblings it alone may load.

use core_pack_api::Declaration;
use core_pack_api::base::hex;
use core_pack_api::decls::setting::{
    CompareRule, PlaceKind, SetBy, Value as SettingValue, ValueType,
};
use host_node::door::{self, OwnKey};
use pack_agent_definitions::{DEFAULT_SEAT, declaration, keys};
use proofs_host::{Machine, output_of};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DEFAULTS_REL: &str = "tools/house/jobs_grants/defaults.json";
const DAY_REL: &str = "tools/house/jobs_grants/day.py";
/// The fixed operations of day.py's REGISTRY, in stage order.
const OPS: [&str; 17] = [
    "index.refresh",
    "index.import",
    "index.export",
    "index.query",
    "index.decide",
    "listings.build",
    "listings.open",
    "research.readings",
    "research.assign",
    "research.file",
    "digest.compose",
    "digest.accept",
    "digest.recover",
    "feedback.votes",
    "feedback.task-change",
    "desk.table",
    "desk.track",
];
/// The stage files, their limits group in defaults.json and their operations.
const STAGES: [(&str, &str); 6] = [
    ("index", "source"),
    ("listings", "source"),
    ("research", "assignments"),
    ("digest", "digest"),
    ("feedback", "assignments"),
    ("desk", "assignments"),
];
/// 2028-06-18 23:55 and 2028-06-19 00:05 JST, and the 08:30 JST openings of 19 to 23 June 2028 (unix seconds).
const JUN18_2355: i64 = 1_844_952_900;
const JUN19_0005: i64 = 1_844_953_500;
const JUN19_0700: i64 = 1_844_978_400;
const JUN19_0830: i64 = 1_844_983_800;
const JUN20_0830: i64 = 1_845_070_200;
const JUN21_0830: i64 = 1_845_156_600;
const JUN22_0830: i64 = 1_845_243_000;
const JUN23_0830: i64 = 1_845_329_400;

/// A typed peer: it checks the port it is handed against the contract, logs what it saw, and does its stage's part.
const PEER: &str = r#"import json, os, time

OWN = @OWN@
LIMITS = @LIMITS@
LOG = @LOG@
KIT = @KIT@
MODE = json.loads(@MODE@)
CONTEXT = ['event_id', 'lead', 'limits', 'now_ms', 'place', 'policy_revision', 'principal', 'rights', 'room',
           'route', 'stop_revision', 'vault']


def wait_for_go(op):
    ready, go = os.path.join(KIT, 'peer-ready'), os.path.join(KIT, 'peer-go')
    with open(ready, 'w') as f:
        f.write(op)
    for _ in range(1200):
        if os.path.exists(go):
            os.remove(go)
            os.remove(ready)
            return
        time.sleep(0.05)
    raise RuntimeError('no go')


def done(reason, outputs, data):
    return {'status': 'done', 'reason': reason, 'outputs': outputs, 'data': data}


def run(op, args, port):
    assert not isinstance(port, dict) and not hasattr(port, 'door') and not hasattr(port, 'bound')
    assert all(callable(getattr(port, name)) for name in ('context', 'read', 'commit', 'handoff', 'lookup'))
    assert sorted(args) == ['body', 'cutoff_ms', 'day', 'inputs', 'mode'], args
    assert op in OWN, op
    ctx = port.context()
    assert sorted(ctx) == CONTEXT, ctx
    rights = ctx['rights']
    assert rights['paused'] is False and rights.get(op) is True, rights
    assert set(rights) - {'paused'} <= set(OWN) and all(v is True for k, v in rights.items() if k != 'paused')
    assert sorted(ctx['limits']) == sorted(LIMITS), ctx['limits']
    route = ctx['route']
    assert sorted(route) == ['from', 'kind', 'to'] and route['from'] == ctx['principal'], route
    assert route['kind'] in ('bus', 'addressed') and isinstance(ctx['event_id'], str), ctx
    seen = {'op': op, 'mode': args['mode'], 'day': args['day'], 'cutoff_ms': args['cutoff_ms'],
            'body': args['body'], 'inputs': args['inputs'], **ctx}
    with open(LOG, 'a') as f:
        f.write(json.dumps(seen) + '\n')
    if MODE.get('hold_at') == op:
        wait_for_go(op)
    return behave(op, args, port, ctx)


def behave(op, args, port, ctx):
    if op == 'index.refresh':
        seen = port.read('index', 'items')
        wrote = port.commit('index', 'items', seen['rev'], {'items': ['grant-a', 'grant-b'], 'day': args['day']})
        assert 'rev' in wrote, wrote
        return done('refreshed', ['index:refresh'], {})
    if op == 'listings.build':
        if MODE.get('quiet'):
            return done('quiet day', ['listings:quiet'], {'quiet': True, 'assignments': []})
        items = (port.read('index', 'items')['data'] or {}).get('items') or ['grant-a', 'grant-b']
        return done('built', ['listings:build'], {'assignments': items})
    if op == 'research.assign':
        missing = args['inputs']['missing']
        take = missing[:1] if MODE.get('partial') and len(missing) > 1 else missing
        for item in take:
            event = ctx['event_id'] + '-' + item
            first = port.handoff('research.supervisor', event, {'assignment': item})
            if args['mode'] == 'preview':
                assert first['status'] == 'held', first
                continue
            again = port.handoff('research.supervisor', event, {'assignment': item})
            proof = port.lookup('research.supervisor', event)
            assert first['status'] == 'done' and again == first, (first, again)
            assert proof['status'] == 'done' and proof['receipt'] == first['receipt'], proof
        assert port.lookup('research.supervisor', 'never-handed-off')['status'] == 'unknown'
        return done('assigned', ['research:' + item for item in take], {'assigned': take})
    if op == 'desk.track':
        seen = port.read('desk', 'table')
        inputs = args['inputs']
        record = {'day': args['day'], 'accepted': inputs['accepted'], 'assigned': inputs['assigned'],
                  'quiet': inputs['quiet']}
        wrote = port.commit('desk', 'table', seen['rev'], record)
        assert port.commit('desk', 'table', seen['rev'], record)['status'] == 'conflict'
        return done('tracked', ['desk:track'], {'rev': wrote['rev']})
    if op == 'desk.table':
        seen = port.read('desk', 'table')
        return done('desk read', ['desk:table'], {'desk': seen['data'], 'to': ctx['route']['to']})
    return done(op, [op], {})
"#;

/// The enrolled kit's side of serve-once: one connected socket pair, the child's end passed as ONEIRON_CONTROL_FD,
/// the request on stdin and, to "go <op>", the reply given (an event id as a JSON string, or a refusal).
const KIT_STUB: &str = r#"import json, os, socket, subprocess, sys
day, reply = sys.argv[1], sys.argv[2]
host, child = socket.socketpair()
env = dict(os.environ, ONEIRON_CONTROL_FD=str(child.fileno()))
proc = subprocess.Popen([sys.executable, '-I', day, 'serve-once'], env=env, stdin=subprocess.PIPE,
                        stdout=subprocess.PIPE, pass_fds=(child.fileno(),))
child.close()
proc.stdin.write(sys.stdin.buffer.read())
proc.stdin.close()
host.settimeout(60)
asked = b''
try:
    while b'\n' not in asked:
        part = host.recv(512)
        if not part:
            break
        asked += part
    if asked:
        host.sendall((reply + '\n').encode())
except OSError:
    pass
out = proc.stdout.read()
print(json.dumps({'asked': asked.decode(), 'code': proc.wait(), 'out': out.decode()}))
"#;

struct Home {
    machine: Machine,
    program: PathBuf,
    host: Child,
    seats: PathBuf,
    place: Value,
    status: Value,
    room: Value,
    kit: PathBuf,
    state_dir: PathBuf,
    peer_log: PathBuf,
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = self.host.kill();
        let _ = self.host.wait();
    }
}

struct Seat {
    id: Value,
    folder: PathBuf,
}

#[derive(Debug)]
struct DayReply {
    code: i32,
    body: Value,
}

impl DayReply {
    fn reason(&self) -> &str {
        self.body["reason"].as_str().unwrap_or_default()
    }

    fn expect(&self, code: i32, status: &str) -> &Self {
        assert_eq!(
            (self.code, self.body["status"].as_str()),
            (code, Some(status)),
            "{self:?}"
        );
        self
    }
}

fn repo_root() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn unix_ms_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

/// An opening (JST "HH:MM") about twelve hours from `now_ms`: a wake planned against the wall clock is then neither
/// due nor passed by a commitment an hour ahead while the test runs.
fn opening_far_from(now_ms: i64) -> String {
    format!("{:02}:30", ((now_ms / 1000 + 9 * 3600) / 3600 + 12) % 24)
}

fn to_setting_value(v: &Value) -> Value {
    match v {
        Value::Bool(b) => json!({"Bool": b}),
        Value::Number(n) => json!({"Int": n.as_i64().expect("integer value")}),
        Value::String(s) => json!({"Text": s}),
        Value::Array(items) => {
            json!({"List": items.iter().map(to_setting_value).collect::<Vec<_>>()})
        }
        Value::Object(map) => {
            let inner: Map<String, Value> = map
                .iter()
                .map(|(k, val)| (k.clone(), to_setting_value(val)))
                .collect();
            json!({"Map": Value::Object(inner)})
        }
        Value::Null => panic!("null is not a Setting Value"),
    }
}

fn defaults_json() -> Value {
    let raw = fs::read_to_string(repo_root().join(DEFAULTS_REL)).expect("defaults.json reads");
    serde_json::from_str(&raw).expect("defaults.json parses")
}

/// The defaults enabled by the Owner, opening at `daily_at` (JST).
fn enabled_profile(daily_at: &str) -> Value {
    let mut prof = defaults_json();
    prof["enabled"] = json!(true);
    prof["daily_at"] = json!(daily_at);
    prof
}

/// The value of agentdef.skill_limits: keyed by exact place, then skill; another skill's entry rides along.
fn skill_limits_map(place_key: &str, listings: &Value) -> Value {
    json!({"Map": {place_key: {"Map": {
        "listings": to_setting_value(listings),
        "other_skill": {"Map": {"ignored": {"Int": 7}}},
    }}}})
}

fn ops(entries: &[Value]) -> Vec<String> {
    entries
        .iter()
        .map(|e| e["op"].as_str().unwrap().to_string())
        .collect()
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

impl Home {
    fn start() -> Self {
        let program = std::env::var_os("M1_PROGRAM")
            .map(PathBuf::from)
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_oneiron").into());
        let machine = Machine::new();
        let made = output_of(
            Command::new(&program)
                .arg("make")
                .arg(machine.data())
                .arg(machine.keys())
                .args(["--first-person", "Morgan"]),
        );
        assert!(made.status.success(), "make failed: {made:?}");
        let seats = machine.folder().join("seats");
        let owner = door::door_in(&machine.keys());
        let host = Command::new(&program)
            .arg("run")
            .arg(machine.data())
            .arg(machine.keys())
            .arg("--seats")
            .arg(&seats)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let kit = machine.folder().join("jobs_grants");
        let state_dir = machine.folder().join("jg-state");
        let peer_log = machine.folder().join("peer-log.jsonl");
        fs::create_dir_all(&kit).unwrap();
        fs::create_dir_all(&state_dir).unwrap();
        for rel in [DAY_REL, DEFAULTS_REL] {
            let name = Path::new(rel).file_name().unwrap();
            fs::copy(repo_root().join(rel), kit.join(name)).unwrap();
        }
        let mut home = Home {
            machine,
            program,
            host,
            seats,
            place: serde_json::from_str(&door::new_world_place()).unwrap(),
            status: Value::Null,
            room: Value::Null,
            kit,
            state_dir,
            peer_log,
        };
        let start = Instant::now();
        while UnixStream::connect(&home.seats).is_err() || UnixStream::connect(&owner).is_err() {
            assert!(home.host.try_wait().unwrap().is_none());
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(20));
        }
        for pack in ["notes", "talk", "agentdef"] {
            let installed = output_of(
                Command::new(&home.program)
                    .args(["install", pack])
                    .env(door::DOOR_VAR, &owner),
            );
            assert!(installed.status.success(), "install {pack}: {installed:?}");
        }
        home.status = door::ask(&owner, "status", &json!({})).unwrap()["result"].take();
        home.room = home.owner(
            "scope.make_room",
            json!({"kind": "group", "title": "Listings return room"}),
        );
        home
    }

    fn owner_socket(&self) -> PathBuf {
        door::door_in(&self.machine.keys())
    }

    fn owner_id(&self) -> Value {
        let reply = self.owner_raw("vault.read", Value::Null, None);
        reply["result"]["receipt"]["actor"]["id"].clone()
    }

    fn owner_raw(&self, verb: &str, args: Value, place: Option<&Value>) -> Value {
        let socket = self.owner_socket();
        let mut params = json!({
            "verb": verb,
            "args": args,
            "call": format!("{verb} {:?}", Instant::now()),
        });
        if let Some(p) = place {
            params["place"] = p.clone();
        }
        let call = || door::ask(&socket, "call", &params).unwrap();
        let mut reply = call();
        if reply["result"]["answer"] == "held" {
            let asks = self.owner_at_vault("checkin.open_asks", Value::Null);
            let [ask] = asks.as_array().unwrap().as_slice() else {
                panic!("expected one ask: {asks}");
            };
            self.owner_at_vault(
                "checkin.answer",
                json!({
                    "ask": ask["ask"],
                    "effect": ask["effect"],
                    "reply": "ApproveOnce",
                    "proof": "ConfirmByHand",
                }),
            );
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(start.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(100));
                reply = call();
            }
        }
        reply
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        let mut reply = self.owner_raw(verb, args, Some(&self.place));
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].take()
    }

    fn owner_at_vault(&self, verb: &str, args: Value) -> Value {
        let mut reply = self.owner_raw(verb, args, None);
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].take()
    }

    /// The Owner's override, through `setting.set` at the vault.
    fn set_skill_limits(&self, value: Value) {
        self.owner_at_vault(
            "setting.set",
            json!({"key": "agentdef.skill_limits", "place": "Vault", "value": value}),
        );
    }

    fn enable(&self, listings: &Value) {
        self.set_skill_limits(skill_limits_map(&self.place.to_string(), listings));
    }

    fn wake_pause_note(&self, title: &str) {
        self.owner(
            "notes.create",
            json!({
                "kind": "observation",
                "title": title,
                "text": format!("the Owner {title} the lead"),
                "tags": ["wake-pause"],
                "about": [],
                "overrides": {
                    "extraction": null,
                    "level": null,
                    "retention": null,
                    "archive_after_days": null,
                },
                "source": "Observed",
                "written_from": [],
                "origin": null,
            }),
        );
    }

    fn wake_notes(&self) -> usize {
        let notes = self.owner("notes.list", json!({"tag": "wake"}));
        notes.as_array().unwrap().len()
    }

    fn enrol_seat(&self, label: &str, add_member: bool, in_room: bool) -> Seat {
        let invite = self.owner(
            "people.invite",
            json!({
                "kind": "Agent",
                "label": label,
                "lasts": 86_400_000,
                "by_link": false,
                "asks_account": false,
            }),
        );
        let id = invite["person"].clone();
        self.owner("people.accept", json!({"invitation": invite["invitation"]}));
        if add_member {
            self.owner(
                "grant.give_role",
                json!({
                    "holder": {"kind": "Person", "id": id},
                    "role": "member",
                    "reach": {"At": self.place},
                }),
            );
        }
        self.owner(
            "machine.name_agent",
            json!({"agent": id, "machine": self.status["machine"], "moved_from": null}),
        );
        let folder = self.machine.folder().join(label);
        let args = OwnKey::make(&folder).unwrap().enrol_args(
            serde_json::from_value(self.status["vault"].clone()).unwrap(),
            serde_json::from_value(id.clone()).unwrap(),
        );
        self.owner("people.enrol_key", json!(args));
        if in_room {
            self.owner(
                "scope.add_to_room",
                json!({"room": self.room, "who": id, "history": "Full", "role": null}),
            );
        }
        Seat { id, folder }
    }

    /// The lead: a member at the place, in the return room, reading its room's wake.
    fn lead(&self) -> Seat {
        let lead = self.enrol_seat("lead", true, true);
        self.give_powers(&lead, &["talk.wake.read"], json!({"At": self.place}));
        lead
    }

    /// A carrier seat that reads (and, when told to, takes) the room's wake.
    fn carrier(&self) -> Seat {
        let carrier = self.enrol_seat("carrier", false, true);
        self.give_powers(
            &carrier,
            &["talk.wake.read", "talk.wake.take", "talk.read.place_asks"],
            json!({"At": self.place}),
        );
        carrier
    }

    fn give_powers(&self, seat: &Seat, powers: &[&str], reach: Value) {
        self.owner_at_vault(
            "grant.give",
            json!({
                "holder": {"kind": "Person", "id": seat.id},
                "powers": powers,
                "reach": reach,
                "kind": "Ordinary",
                "line_maxima": {},
            }),
        );
    }

    fn seat_call_raw(&self, seat: &Seat, verb: &str, args: Value, place: Option<&Value>) -> Value {
        let mut params = json!({"verb": verb, "args": args});
        if let Some(p) = place {
            params["place"] = p.clone();
        }
        let key = OwnKey::open(&seat.folder).unwrap();
        let (reply, _) = door::call_as(&self.seats, &key, &params.to_string()).unwrap();
        reply
    }

    fn seat_call(&self, seat: &Seat, verb: &str, args: Value) -> Value {
        let mut reply = self.seat_call_raw(seat, verb, args, Some(&self.place));
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].take()
    }

    fn carrier_read(&self, carrier: &Seat, lead: &Seat) -> Value {
        self.seat_call(
            carrier,
            "talk.wake.read",
            json!({"room": self.room, "lead": lead.id, "page": 64}),
        )
    }

    fn post_in_room(&self, text: &str, to: &Value) -> Value {
        let page = self.owner(
            "talk.read.room",
            json!({"room": self.room, "after": null, "rows": 1, "order": "NewestFirst", "limit": 0}),
        );
        self.owner(
            "talk.turn.post",
            json!({
                "placing": {
                    "room": self.room,
                    "thread": null,
                    "head": page["head"],
                    "answers": null,
                    "addressed": [{"Person": to}],
                    "once_for": null,
                    "continues": null,
                    "regenerates": null,
                    "started_session": null,
                },
                "parts": [{"text": text, "quote": null}],
                "end": "Complete",
            }),
        )
    }

    /// `python3 -I <script> <args>` with the launch binding of `caller` (None: the Owner's door) for `lead`.
    fn day_command(
        &self,
        script: &Path,
        caller: Option<&Seat>,
        lead: &Seat,
        args: &[&str],
        env: &[(&str, String)],
    ) -> Command {
        let mut cmd = Command::new("python3");
        cmd.current_dir("/")
            .arg("-I")
            .arg(script)
            .args(args)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("ONEIRON_PROGRAM", &self.program)
            .env("ONEIRON_PLACE", self.place.to_string())
            .env("ONEIRON_ROOM", self.room.as_str().unwrap())
            .env("ONEIRON_LEAD", lead.id.as_str().unwrap())
            .env("ONEIRON_VAULT", self.status["vault"].as_str().unwrap())
            .env("JG_STATE_DIR", &self.state_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        match caller {
            Some(s) => cmd
                .env("ONEIRON_DOOR", &self.seats)
                .env("ONEIRON_AS", &s.folder),
            None => cmd.env("ONEIRON_DOOR", self.owner_socket()),
        };
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd
    }

    fn spawn(
        &self,
        caller: Option<&Seat>,
        lead: &Seat,
        args: &[&str],
        request: &Value,
        env: &[(&str, String)],
    ) -> Child {
        let script = self.kit.join("day.py");
        let mut child = self
            .day_command(&script, caller, lead, args, env)
            .spawn()
            .unwrap();
        let body = serde_json::to_vec(request).unwrap();
        child.stdin.take().unwrap().write_all(&body).unwrap();
        child
    }

    fn day(
        &self,
        caller: Option<&Seat>,
        lead: &Seat,
        args: &[&str],
        request: &Value,
        env: &[(&str, String)],
    ) -> DayReply {
        finish(self.spawn(caller, lead, args, request, env))
    }

    /// The lead's own call, its launch clock pinned at `at_s` (unix seconds; 0: the system's clock).
    fn lead_day(&self, lead: &Seat, args: &[&str], request: &Value, at_s: i64) -> DayReply {
        let clock = if at_s > 0 {
            vec![("JG_NOW_MS", (at_s * 1000).to_string())]
        } else {
            vec![]
        };
        self.day(Some(lead), lead, args, request, &clock)
    }

    /// serve-once through the kit's channel: `reply` answers the "go <op>" line. Returns the line asked too.
    fn serve(
        &self,
        caller: Option<&Seat>,
        lead: &Seat,
        request: &Value,
        reply: &str,
        env: &[(&str, String)],
    ) -> (String, DayReply) {
        let script = self.kit.join("day.py");
        let mut cmd = self.day_command(Path::new("-c"), caller, lead, &[], env);
        cmd.arg(KIT_STUB).arg(&script).arg(reply);
        let mut child = cmd.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&serde_json::to_vec(request).unwrap())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        let stdout = String::from_utf8(out.stdout).unwrap();
        let kit: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
            panic!(
                "bad kit stub json ({e}): {stdout:?} {}",
                String::from_utf8_lossy(&out.stderr)
            )
        });
        let body = serde_json::from_str(kit["out"].as_str().unwrap().trim()).unwrap();
        let code = kit["code"].as_i64().unwrap() as i32;
        (
            kit["asked"].as_str().unwrap().to_string(),
            DayReply { code, body },
        )
    }

    fn install_peers(&self, mode: &Value) {
        let defaults = defaults_json();
        for (stage, group) in STAGES {
            let own: Vec<&str> = OPS
                .iter()
                .copied()
                .filter(|op| op.split('.').next() == Some(stage))
                .collect();
            let limits: Vec<&String> = defaults["limits"][group]
                .as_object()
                .unwrap()
                .keys()
                .collect();
            let text = PEER
                .replace("@OWN@", &serde_json::to_string(&own).unwrap())
                .replace("@LIMITS@", &serde_json::to_string(&limits).unwrap())
                .replace("@LOG@", &format!("{:?}", self.peer_log.to_str().unwrap()))
                .replace("@KIT@", &format!("{:?}", self.kit.to_str().unwrap()))
                .replace("@MODE@", &format!("{:?}", mode.to_string()));
            fs::write(self.kit.join(format!("{stage}.py")), text).unwrap();
        }
    }

    fn peer_log(&self) -> Vec<Value> {
        let text = fs::read_to_string(&self.peer_log).unwrap_or_default();
        let lines = text.lines().filter(|l| !l.trim().is_empty());
        lines.map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    fn take_peer_log(&self) -> Vec<Value> {
        let log = self.peer_log();
        let _ = fs::remove_file(&self.peer_log);
        log
    }

    /// Wait until a held peer says it is at `op`; `act` runs while it waits; then let it go on.
    fn while_peer_holds(&self, op: &str, act: impl FnOnce()) {
        let ready = self.kit.join("peer-ready");
        let start = Instant::now();
        while fs::read_to_string(&ready).ok().as_deref() != Some(op) {
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "peer never reached {op}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        act();
        fs::write(self.kit.join("peer-go"), "go").unwrap();
    }

    /// The files of this place's home state (checkpoints, plan, records, hand-offs), lock left out.
    fn state_files(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack = vec![self.state_dir.clone()];
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.file_name().unwrap() != "writer.lock" {
                    out.push(
                        path.strip_prefix(&self.state_dir)
                            .unwrap()
                            .display()
                            .to_string(),
                    );
                }
            }
        }
        out.sort();
        out
    }

    fn state_json(&self, file_name: &str) -> Value {
        let rel = self
            .state_files()
            .into_iter()
            .find(|f| Path::new(f).file_name().and_then(|n| n.to_str()) == Some(file_name))
            .unwrap_or_else(|| panic!("missing state file {file_name}"));
        let raw = fs::read_to_string(self.state_dir.join(rel)).unwrap();
        serde_json::from_str(&raw).unwrap()
    }
}

fn finish(child: Child) -> DayReply {
    let out = child.wait_with_output().unwrap();
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8(out.stdout).unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    let body: Value = serde_json::from_str(stdout.trim())
        .unwrap_or_else(|e| panic!("bad day.py json ({e}): stdout={stdout:?} stderr={stderr}"));
    DayReply { code, body }
}

#[test]
fn declaration_defaults_and_an_owner_override_of_the_added_key() {
    let decl = declaration();
    assert_eq!(decl.keys.len(), 2);
    let default_seat = decl
        .keys
        .iter()
        .find(|k| k.name == keys::DEFAULT_SEAT)
        .unwrap();
    assert_eq!(default_seat.set_by, SetBy::Normal);
    assert_eq!(default_seat.default, SettingValue::Name(DEFAULT_SEAT));
    assert_eq!(
        default_seat.places,
        vec![PlaceKind::Vault, PlaceKind::Project]
    );
    let skill_limits = decl
        .keys
        .iter()
        .find(|k| k.name == keys::SKILL_LIMITS)
        .unwrap();
    assert_eq!(skill_limits.name.as_str(), "agentdef.skill_limits");
    assert_eq!(skill_limits.value_type, ValueType::Map);
    assert_eq!(skill_limits.default, SettingValue::Map(BTreeMap::new()));
    assert_eq!(skill_limits.strictest, SettingValue::Map(BTreeMap::new()));
    assert_eq!(skill_limits.rule, CompareRule::NotComparable);
    assert_eq!(skill_limits.places, vec![PlaceKind::Vault]);
    assert_eq!(skill_limits.set_by, SetBy::Risky);
    assert!(skill_limits.refuses_work.is_none());

    // No house constant in the pack: its declaration and its sources name no schedule, skill folder or host path.
    let decl_debug = format!("{decl:?}");
    let mut folders = vec![repo_root().join("packs/pack-agent-definitions")];
    let mut files = 0;
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            files += 1;
            let text = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
            for word in [
                "Asia/Tokyo",
                "08:30",
                "jobs_grants",
                concat!("/", "home", "/"),
                "tools/house",
                "day.py",
            ] {
                assert!(
                    !text.contains(word),
                    "house constant {word} in {}",
                    path.display()
                );
                assert!(
                    !decl_debug.contains(word),
                    "house constant {word} in the declaration"
                );
            }
        }
    }
    assert!(files > 10, "the pack's files were read");

    // defaults.json: strict JSON (no duplicate key, float or null), inactive, spending off, the BOUNDS values.
    let strict = output_of(
        Command::new("python3")
            .args(["-I", "-c"])
            .arg(
                "import json,sys\ndef pairs(p):\n    d=dict(p)\n    assert len(d)==len(p)\n    return d\n\
                 def bad(x):\n    raise ValueError(x)\n\
                 json.load(open(sys.argv[1]),object_pairs_hook=pairs,parse_float=bad,parse_constant=bad)",
            )
            .arg(repo_root().join(DEFAULTS_REL)),
    );
    assert!(
        strict.status.success(),
        "defaults.json is not strict: {strict:?}"
    );
    let defaults = defaults_json();
    let text = defaults.to_string();
    assert!(!text.contains("null"), "null in defaults.json");
    assert!(
        !text.contains("\"/") && !text.contains("tools/"),
        "a house path in defaults.json"
    );
    for word in [
        "secret",
        "token",
        "password",
        "credential",
        "filter",
        "program",
        "route",
        "python",
        "home",
    ] {
        assert!(
            !text.to_lowercase().contains(word),
            "{word} in defaults.json"
        );
    }
    let source = json!({
        "open_check_top": 20, "model_pass": 400, "board_requests_per_run": 500,
        "board_requests_per_board_day": 1, "vendor_spacing_s": 1, "new_probe_share_percent": 20,
        "discovery_searches_per_day": 300, "alexandria_credits_per_day": 30,
        "spend": false, "offers": false, "paid_lookup": false,
    });
    let assignments = json!({
        "new_examples_per_person_day": 5, "pages_per_person_day": 15, "companies_per_person_day": 10,
        "field_filings_per_day": 60, "company_filings_per_day": 40, "finds_per_client_day": 100,
        "grouped_verdict_keys": 12, "filings_per_minute_session": 10, "filings_per_hour_session": 30,
        "filings_per_hour_relayer": 30, "filings_per_day_relayer": 100, "task_list": 200,
        "recent_titles_days": 7, "stale_warning_s": 60,
    });
    let digest = json!({
        "preference_batch": 3, "phone_matches": 10, "phone_finds": 5, "initial_finds_window_h": 24,
        "recent_page_exception_h": 48, "recent_page_usual": 60,
    });
    assert_eq!(
        defaults,
        json!({
            "enabled": false, "timezone": "Asia/Tokyo", "daily_at": "08:30",
            "limits": {"source": source, "assignments": assignments, "digest": digest},
        })
    );

    // The live home links the pack with this declaration; installing it starts nothing.
    let home = Home::start();
    let linked = door::ask(&home.owner_socket(), "linked", &json!({})).unwrap();
    let agentdef = linked["result"]["packs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|pack| pack["name"] == "agentdef")
        .expect("agentdef linked");
    let raw = hex::decode_vec(agentdef["declaration_raw"].as_str().unwrap()).unwrap();
    assert_eq!(Declaration::decode(&raw).unwrap(), decl.canonical());
    let lead = home.lead();
    home.install_peers(&json!({}));
    assert_eq!(home.wake_notes(), 0);

    // The old default-seat behaviour is unchanged.
    let read_seat = home.owner_at_vault("setting.read", json!("agentdef.default_seat"));
    assert_eq!(read_seat["value"], json!({"Name": "loop"}));
    assert_eq!(read_seat["source"], json!("Default"));
    assert_eq!(read_seat["mark"], json!("Normal"));
    let saved = home.owner_at_vault(
        "agentdef.save",
        json!({
            "definition": null,
            "after": null,
            "fields": {
                "name": "Listings lead",
                "description": "listings recipe",
                "instructions": "follow listings skill",
                "skills": [{"name": "listings", "min_version": null}],
                "connectors": [],
                "models": [],
                "voice": null,
                "persona_hole": null,
                "seat": null,
                "bound": {"verbs": ["memory.read"], "places": [], "propose_only": false},
                "dials": [],
            },
        }),
    );
    let def_id = saved["made"]["definition"].clone();
    let admitted = home.owner_at_vault(
        "agentdef.admit",
        json!({"definition": def_id, "version": 1}),
    );
    let seat_of =
        |home: &Home| home.owner_at_vault("agentdef.seat_of", json!({"agent": admitted["agent"]}));
    assert_eq!(seat_of(&home)["seat"], json!("loop"));
    home.owner_at_vault(
        "setting.set",
        json!({"key": "agentdef.default_seat", "place": "Vault", "value": {"Name": "custom_seat"}}),
    );
    assert_eq!(seat_of(&home)["seat"], json!("custom_seat"));
    let got = home.owner_at_vault("agentdef.get", json!({"definition": def_id, "version": 1}));
    assert!(got["fields"]["seat"].is_null());

    // The added key: empty, settled, risky; only the Owner sets it.
    let initial = home.owner_at_vault("setting.read", json!("agentdef.skill_limits"));
    assert_eq!(initial["value"], json!({"Map": {}}));
    assert_eq!(initial["source"], json!("Default"));
    assert_eq!(initial["standing"], json!("Settled"));
    assert_eq!(initial["mark"], json!("Risky"));
    let not_installed = home.lead_day(&lead, &["plan"], &json!({}), 0);
    not_installed.expect(3, "held");
    assert!(
        not_installed.reason().contains("not installed"),
        "{not_installed:?}"
    );
    home.give_powers(&lead, &["setting.set"], json!("Vault"));
    let place_key = home.place.to_string();
    let attempt = home.seat_call_raw(
        &lead,
        "setting.set",
        json!({
            "key": "agentdef.skill_limits",
            "place": "Vault",
            "value": skill_limits_map(&place_key, &enabled_profile("08:30")),
        }),
        None,
    );
    assert_ne!(attempt["result"]["answer"], "done");
    assert!(
        attempt.to_string().contains("setting.risky_needs_owner"),
        "{attempt}"
    );

    // Installed as shipped: inactive until the Owner enables it, so nothing plans or runs.
    home.enable(&defaults);
    let read_disabled = home.owner("setting.read", json!("agentdef.skill_limits"));
    assert_eq!(read_disabled["source"], json!({"Row": "Vault"}));
    assert_eq!(read_disabled["mark"], json!("Risky"));
    for args in [
        &["plan"][..],
        &["run"][..],
        &["run", "--mode", "one-off"][..],
    ] {
        let held = home.lead_day(&lead, args, &json!({}), 0);
        held.expect(3, "held");
        assert!(held.reason().starts_with("inactive"), "{held:?}");
    }
    assert_eq!(home.wake_notes(), 0);
    assert!(home.peer_log().is_empty());

    // The Owner's override, read back through setting.read, is what the host and its stages use.
    let mut owned = enabled_profile("09:45");
    owned["limits"]["assignments"]["pages_per_person_day"] = json!(9);
    owned["limits"]["digest"]["phone_finds"] = json!(2);
    home.enable(&owned);
    let read_override = home.owner("setting.read", json!("agentdef.skill_limits"));
    let entry = &read_override["value"]["Map"][&place_key]["Map"]["listings"]["Map"];
    assert_eq!(entry["daily_at"], json!({"Text": "09:45"}));
    assert_eq!(
        entry["limits"]["Map"]["assignments"]["Map"]["pages_per_person_day"],
        json!({"Int": 9})
    );
    let manual = home.lead_day(&lead, &["run", "--mode", "one-off"], &json!({}), 0);
    manual.expect(0, "done");
    let log = home.take_peer_log();
    assert_eq!(ops(&log), strings(&OPS));
    let research = log.iter().find(|e| e["op"] == "research.assign").unwrap();
    assert_eq!(research["limits"]["pages_per_person_day"], json!(9));
    let digest_seen = log.iter().find(|e| e["op"] == "digest.compose").unwrap();
    assert_eq!(digest_seen["limits"]["phone_finds"], json!(2));
    let jun19_0945_s = JUN19_0830 + 75 * 60;
    let planned = home.lead_day(&lead, &["plan"], &json!({}), JUN18_2355);
    planned.expect(0, "done");
    assert_eq!(planned.body["data"]["at_s"], json!(jun19_0945_s));
}

#[test]
fn holds_or_refuses_without_consuming() {
    let home = Home::start();
    let lead = home.lead();
    let outsider = home.enrol_seat("outsider", false, false);
    home.install_peers(&json!({}));
    let place_key = home.place.to_string();
    let run_at = |at_s| home.lead_day(&lead, &["run"], &json!({}), at_s);

    // A launch binding that lacks a part holds; a request that names authority or an unknown field is refused.
    let unbound = home.day(
        Some(&lead),
        &lead,
        &["run"],
        &json!({}),
        &[("ONEIRON_ROOM", String::new())],
    );
    unbound.expect(3, "held");
    assert!(
        unbound.reason().contains("missing launch binding"),
        "{unbound:?}"
    );
    home.enable(&enabled_profile("08:30"));
    for forged in [
        json!({"place": home.place}),
        json!({"route": {"kind": "bus", "from": "lead", "to": "Mika"}}),
        json!({"program": "/bin/sh"}),
        json!({"stage": "../../canary.py"}),
        json!({"principal": "ResidentA"}),
        json!({"now_ms": 1}),
        json!({"body": {}, "private-and-unknown": "secret-word-77"}),
        json!({"body": "not an object"}),
    ] {
        let reply = home.day(
            Some(&lead),
            &lead,
            &["run"],
            &forged,
            &[("JG_NOW_MS", ((JUN19_0830 + 60) * 1000).to_string())],
        );
        reply.expect(4, "refused");
        assert!(
            !reply.body.to_string().contains("secret-word-77")
                && !reply.body.to_string().contains("canary")
        );
        assert!(!reply.body.to_string().contains("/bin/sh"));
    }
    let wrong_mode = home.lead_day(
        &lead,
        &["run", "--mode", "interactive"],
        &json!({}),
        JUN19_0830 + 60,
    );
    wrong_mode.expect(4, "refused");
    let outsider_run = home.day(Some(&outsider), &lead, &["run"], &json!({}), &[]);
    assert_eq!(outsider_run.code, 4, "{outsider_run:?}");
    home.take_peer_log();
    let _ = fs::remove_dir_all(&home.state_dir);
    fs::create_dir_all(&home.state_dir).unwrap();

    // Unknown, incomplete or wrong-typed entries, no entry at this exact place, and spending switched on: held.
    let mut unknown = enabled_profile("08:30");
    unknown["extra_key"] = json!(true);
    let mut incomplete = enabled_profile("08:30");
    incomplete["limits"]["digest"]
        .as_object_mut()
        .unwrap()
        .remove("phone_finds");
    let mut wrong_type = enabled_profile("08:30");
    wrong_type["daily_at"] = json!(830);
    let mut bad_time = enabled_profile("08:30");
    bad_time["daily_at"] = json!("8.30");
    let mut spend = enabled_profile("08:30");
    spend["limits"]["source"]["spend"] = json!(true);
    let mut zero = enabled_profile("08:30");
    zero["limits"]["source"]["model_pass"] = json!(0);
    let mut narrower = home.place.clone();
    narrower["project"] = json!({"One": format!("01{}", "11".repeat(32))});
    let cases = [
        (
            skill_limits_map(&place_key, &unknown),
            "unknown, incomplete or wrong type",
        ),
        (
            skill_limits_map(&place_key, &incomplete),
            "unknown, incomplete or wrong type",
        ),
        (
            skill_limits_map(&place_key, &wrong_type),
            "unknown, incomplete or wrong type",
        ),
        (skill_limits_map(&place_key, &bad_time), "wrong type"),
        (
            skill_limits_map(&place_key, &spend),
            "no setting grants work",
        ),
        (skill_limits_map(&place_key, &zero), "wrong type"),
        (
            skill_limits_map(&door::new_world_place(), &enabled_profile("08:30")),
            "no matching place",
        ),
        (
            skill_limits_map(&narrower.to_string(), &enabled_profile("08:30")),
            "no matching place",
        ),
        (
            json!({"Map": {place_key.clone(): {"Map": {"other_skill": {"Map": {}}}}}}),
            "no listings entry",
        ),
    ];
    for (value, why) in cases {
        home.set_skill_limits(value);
        for args in [&["plan"][..], &["run"][..]] {
            let held = home.lead_day(&lead, args, &json!({}), JUN19_0830 + 60);
            held.expect(3, "held");
            assert!(held.reason().contains(why), "{why}: {held:?}");
        }
    }
    assert!(home.peer_log().is_empty());
    assert!(home.state_files().is_empty(), "{:?}", home.state_files());

    // Before the opening, a daily run is not due: held, nothing consumed.
    home.enable(&enabled_profile("08:30"));
    let early = run_at(JUN19_0700);
    early.expect(3, "held");
    assert!(early.reason().starts_with("not due"), "{early:?}");
    // A stale read: nothing to resume for this place, day and input revision.
    let stale = home.lead_day(
        &lead,
        &["resume"],
        &json!({"body": {"rev": 1}}),
        JUN19_0830 + 60,
    );
    stale.expect(3, "held");
    assert!(stale.reason().contains("stale read"), "{stale:?}");
    assert!(home.peer_log().is_empty());

    // A stale read mid-run: the Owner changes the profile while a stage works; the next stage is not called.
    home.install_peers(&json!({"hold_at": "listings.build"}));
    let child = home.spawn(
        Some(&lead),
        &lead,
        &["run"],
        &json!({}),
        &[("JG_NOW_MS", ((JUN19_0830 + 60) * 1000).to_string())],
    );
    home.while_peer_holds("listings.build", || {
        let mut changed = enabled_profile("08:30");
        changed["limits"]["digest"]["phone_matches"] = json!(4);
        home.enable(&changed);
    });
    let mid = finish(child);
    mid.expect(3, "held");
    assert!(mid.reason().contains("stale read"), "{mid:?}");
    assert_eq!(ops(&home.take_peer_log()), strings(&OPS[..6]));
    assert_eq!(home.wake_notes(), 0);
    home.install_peers(&json!({}));
    home.enable(&enabled_profile("08:30"));

    // Paused: held, and the carrier's read says paused; nothing is called or written.
    home.wake_pause_note("paused");
    for args in [
        &["plan"][..],
        &["run"][..],
        &["run", "--mode", "one-off"][..],
        &["run", "--mode", "preview"][..],
    ] {
        let paused = home.lead_day(&lead, args, &json!({}), JUN19_0830 + 60);
        paused.expect(3, "held");
        assert_eq!(paused.reason(), "paused");
    }
    let read = home.owner(
        "talk.wake.read",
        json!({"room": home.room, "lead": lead.id, "page": 64}),
    );
    assert_eq!(read["line"], "paused");
    home.wake_pause_note("resumed");

    // A changed scope: the lead left its room.
    home.owner(
        "scope.remove_from_room",
        json!({"room": home.room, "who": lead.id}),
    );
    let left = run_at(JUN19_0830 + 60);
    left.expect(3, "held");
    assert!(left.reason().contains("changed scope"), "{left:?}");

    // Missing peer: the shipped file, with no sibling stage beside it, holds and never succeeds.
    home.owner(
        "scope.add_to_room",
        json!({"room": home.room, "who": lead.id, "history": "Full", "role": null}),
    );
    let kit = home.machine.folder().join("no-peers");
    fs::create_dir(&kit).unwrap();
    let shipped = kit.join("day.py");
    fs::copy(repo_root().join(DAY_REL), &shipped).unwrap();
    fs::copy(repo_root().join(DEFAULTS_REL), kit.join("defaults.json")).unwrap();
    let clock = [("JG_NOW_MS", ((JUN19_0830 + 60) * 1000).to_string())];
    let mut cmd = home.day_command(
        &shipped,
        Some(&lead),
        &lead,
        &["run", "--mode", "one-off"],
        &clock,
    );
    let mut child = cmd.spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"{}").unwrap();
    let missing = finish(child);
    missing.expect(3, "held");
    assert_eq!(missing.reason(), "missing peer: index.py");
    assert_eq!(home.wake_notes(), 0);
    assert!(home.peer_log().is_empty());
}

#[test]
fn plan_one_wake_earlier_commitment_carrier_read_preempting_answer_and_midnight_jst() {
    let home = Home::start();
    let lead = home.lead();
    let carrier = home.carrier();
    let owner_id = home.owner_id();
    home.owner_at_vault(
        "checkin.write_mode_row",
        json!({
            "Put": {
                "id": format!("01{}", "aa".repeat(32)),
                "about": {"Class": "checkin.class.reversible_work"},
                "at": "Vault",
                "whom": {"Person": carrier.id},
                "mode": "NeverAsk",
                "author": {"PolicyHolder": owner_id},
            }
        }),
    );
    home.install_peers(&json!({}));
    let base_ms = unix_ms_now();
    home.enable(&enabled_profile(&opening_far_from(base_ms)));

    // One timed wake: the next opening, written as the resident's wake note and checked by the carrier's read.
    let p1 = home.lead_day(&lead, &["plan"], &json!({}), 0);
    p1.expect(0, "done");
    let daily_at_s = p1.body["data"]["at_s"].as_i64().unwrap();
    let daily_reason = p1.body["data"]["next"]["reason"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(p1.body["data"]["next"]["kind"], "daily");
    assert!(daily_at_s * 1000 > base_ms && daily_at_s * 1000 < base_ms + 86_400_000);
    let daily_line = format!("not before {daily_at_s}: {daily_reason}");
    assert_eq!(p1.body["data"]["carrier"], json!(daily_line));
    let read1 = home.carrier_read(&carrier, &lead);
    assert_eq!(read1["line"], json!(daily_line));
    assert_eq!(read1["takes"], 0);
    assert_eq!(home.wake_notes(), 1);
    let again = home.lead_day(&lead, &["plan"], &json!({}), 0);
    again.expect(0, "done");
    assert_eq!(
        home.wake_notes(),
        1,
        "an unchanged plan writes no second wake"
    );

    // An earlier commitment wins and every later reason is kept; completing it re-plans the opening.
    let early_ms = base_ms + 3_600_000;
    let late_ms = daily_at_s * 1000 + 10_800_000;
    let p2 = home.lead_day(
        &lead,
        &["plan"],
        &json!({"commitments": [
            {"id": "c-early", "at_ms": early_ms, "reason": "check urgent grant call"},
            {"id": "c-late", "at_ms": late_ms, "reason": "review next week shortlist"},
        ]}),
        0,
    );
    p2.expect(0, "done");
    assert_eq!(p2.body["data"]["next"]["id"], "c-early");
    let later: Vec<&Value> = p2.body["data"]["later"]
        .as_array()
        .unwrap()
        .iter()
        .collect();
    assert_eq!(
        later
            .iter()
            .map(|c| c["id"].as_str().unwrap())
            .collect::<Vec<_>>()
            .len(),
        2
    );
    assert!(
        later.iter().any(|c| c["kind"] == "daily") && later.iter().any(|c| c["id"] == "c-late")
    );
    let early_line = format!("not before {}: check urgent grant call", early_ms / 1000);
    assert_eq!(
        home.carrier_read(&carrier, &lead)["line"],
        json!(early_line)
    );
    let p3 = home.lead_day(
        &lead,
        &["plan"],
        &json!({"complete_commitments": ["c-early"]}),
        0,
    );
    p3.expect(0, "done");
    assert_eq!(p3.body["data"]["next"]["kind"], "daily");
    assert_eq!(p3.body["data"]["later"][0]["id"], "c-late");
    assert_eq!(
        home.carrier_read(&carrier, &lead)["line"],
        json!(daily_line)
    );

    // A pre-empting answer wakes the lead early: a daily run then is not due and spends no day; the answer stays
    // unanswered for the carrier (no take here) and, once taken, the planned opening is still the wake.
    home.post_in_room("quick question before tomorrow", &lead.id);
    assert_eq!(
        home.carrier_read(&carrier, &lead)["line"],
        "due now: an answer in the room"
    );
    // Both at the wall clock and a minute before the planned opening, the run holds not due at any hour.
    for at_s in [0, daily_at_s - 60] {
        let preempted = home.lead_day(&lead, &["run"], &json!({}), at_s);
        preempted.expect(3, "held");
        assert!(preempted.reason().starts_with("not due"), "{preempted:?}");
    }
    assert!(home.peer_log().is_empty());
    let replanned = home.lead_day(&lead, &["plan"], &json!({}), 0);
    replanned.expect(0, "done");
    assert_eq!(replanned.body["data"]["at_s"], json!(daily_at_s));
    assert_eq!(
        home.carrier_read(&carrier, &lead)["line"],
        "due now: an answer in the room"
    );
    let taken = home.seat_call(
        &carrier,
        "talk.wake.take",
        json!({"room": home.room, "lead": lead.id, "page": 64}),
    );
    assert_eq!(taken["taken"], true);
    let after_take = home.carrier_read(&carrier, &lead);
    assert_eq!(after_take["line"], json!(daily_line));
    assert_eq!(after_take["takes"], 1);

    // A commitment that came due is read as due from the structured wake, no model prose needed.
    let due = home.lead_day(
        &lead,
        &["plan"],
        &json!({"commitments": [{"id": "c-due", "at_ms": base_ms - 5_000, "reason": "open listings due now"}]}),
        0,
    );
    due.expect(0, "done");
    let due_line = "due now: the wake the lead set: open listings due now";
    assert_eq!(due.body["data"]["carrier"], json!(due_line));
    assert_eq!(home.carrier_read(&carrier, &lead)["line"], json!(due_line));
    let cleared = home.lead_day(
        &lead,
        &["plan"],
        &json!({"complete_commitments": ["c-due", "c-late"]}),
        0,
    );
    cleared.expect(0, "done");
    assert!(cleared.body["data"]["later"].as_array().unwrap().is_empty());

    // Midnight JST is passed once: 23:55 and 00:05 both plan the same 08:30 opening; at it, the next is a day on.
    home.enable(&enabled_profile("08:30"));
    for at_s in [JUN18_2355, JUN19_0005, JUN19_0700] {
        let p = home.lead_day(&lead, &["plan"], &json!({}), at_s);
        p.expect(0, "done");
        assert_eq!(
            p.body["data"]["at_s"],
            json!(JUN19_0830),
            "planned at {at_s}"
        );
        assert_eq!(p.body["data"]["next"]["day"], "2028-06-19");
    }
    // At the opening itself the armed, unconsumed opening stays the wake (due) until a run consumes it.
    let at_opening = home.lead_day(&lead, &["plan"], &json!({}), JUN19_0830);
    at_opening.expect(0, "done");
    assert_eq!(at_opening.body["data"]["at_s"], json!(JUN19_0830));

    // The due opening itself runs from the clock and the profile alone, then re-arms the next day once.
    let run = home.lead_day(&lead, &["run"], &json!({}), JUN19_0830);
    run.expect(0, "done");
    assert_eq!(run.body["data"]["day"], "2028-06-19");
    assert_eq!(run.body["data"]["executed"], json!(OPS));
    assert_eq!(run.body["data"]["plan"]["at_s"], json!(JUN20_0830));
    assert_eq!(
        home.carrier_read(&carrier, &lead)["line"],
        json!(format!(
            "not before {JUN20_0830}: the listings opening of 2028-06-20"
        ))
    );
}

#[test]
fn daily_stage_order_dry_no_sync_checkpoint_resume_research_and_one_writer() {
    let home = Home::start();
    let lead = home.lead();
    home.enable(&enabled_profile("08:30"));
    home.install_peers(&json!({}));
    let body = json!({"body": {"note": "the day's private input"}});

    // Preview is dry: no sync, no hand-off, no state, no wake.
    let preview = home.lead_day(&lead, &["run", "--mode", "preview"], &body, JUN19_0830 + 60);
    preview.expect(0, "done");
    assert_eq!(preview.body["data"]["dry"], true);
    assert_eq!(preview.body["data"]["skipped"], json!(["index.refresh"]));
    assert_eq!(preview.body["data"]["executed"], json!(OPS[1..]));
    assert!(
        !preview.body.to_string().contains("private input"),
        "the body is never echoed"
    );
    let log = home.take_peer_log();
    assert_eq!(ops(&log), strings(&OPS[1..]));
    assert!(
        log.iter()
            .all(|e| e["mode"] == "preview" && e["body"]["note"] == "the day's private input")
    );
    assert!(home.state_files().is_empty(), "{:?}", home.state_files());
    assert_eq!(home.wake_notes(), 0);

    // No-sync is distinct: no sync, but a live day, consumed and re-armed.
    let no_sync = home.lead_day(&lead, &["run", "--mode", "no-sync"], &body, JUN19_0830 + 60);
    no_sync.expect(0, "done");
    assert_eq!(no_sync.body["data"]["skipped"], json!(["index.refresh"]));
    assert_eq!(ops(&home.take_peer_log()), strings(&OPS[1..]));
    assert_eq!(no_sync.body["data"]["plan"]["at_s"], json!(JUN20_0830));
    assert_eq!(home.wake_notes(), 1);

    // Stage order, a stage-scoped context, and a yield on a missing peer: checkpointed before it yields.
    fs::remove_file(home.kit.join("digest.py")).unwrap();
    let yielded = home.lead_day(&lead, &["run"], &body, JUN20_0830 + 60);
    yielded.expect(3, "held");
    assert_eq!(yielded.reason(), "missing peer: digest.py");
    assert_eq!(yielded.body["data"]["yielded_at"], "digest.compose");
    assert_eq!(
        yielded.body["data"]["plan"]["at_s"],
        json!(JUN21_0830),
        "a yielded day re-arms"
    );
    let log = home.take_peer_log();
    assert_eq!(ops(&log), strings(&OPS[..10]));
    for entry in &log {
        assert_eq!(entry["principal"], "lead");
        assert_eq!(
            entry["route"],
            json!({"kind": "bus", "from": "lead", "to": "ResidentA"})
        );
        assert_eq!(entry["place"], home.place);
        assert_eq!(entry["room"], home.room);
        assert_eq!(entry["lead"], lead.id);
        assert_eq!(entry["vault"], home.status["vault"]);
        assert_eq!(entry["day"], "2028-06-20");
        assert_eq!(entry["now_ms"], json!((JUN20_0830 + 60) * 1000));
    }
    let index_rights = &log[0]["rights"];
    assert_eq!(index_rights.as_object().unwrap().len(), 6, "{index_rights}");
    assert!(index_rights.get("listings.build").is_none());
    home.install_peers(&json!({}));
    let resumed = home.lead_day(&lead, &["resume"], &body, JUN20_0830 + 600);
    resumed.expect(0, "done");
    assert_eq!(resumed.body["data"]["executed"], json!(OPS[10..]));
    assert_eq!(
        ops(&home.take_peer_log()),
        strings(&OPS[10..]),
        "no accepted operation repeated"
    );
    let again = home.lead_day(&lead, &["run"], &body, JUN20_0830 + 900);
    again.expect(0, "done");
    assert_eq!(again.reason(), "already accepted");
    assert!(home.take_peer_log().is_empty());

    // A partial day: research assigns one of two, the day is still accepted and re-armed; a later run of the same
    // day completes only the missing research assignment, handed to the named supervised handler once.
    home.install_peers(&json!({"partial": true}));
    let partial = home.lead_day(&lead, &["run"], &body, JUN21_0830 + 60);
    partial.expect(0, "done");
    assert_eq!(partial.body["data"]["partial"], true);
    assert_eq!(partial.body["data"]["missing"], json!(["grant-b"]));
    assert_eq!(partial.body["data"]["plan"]["at_s"], json!(JUN22_0830));
    assert_eq!(ops(&home.take_peer_log()), strings(&OPS));
    let completed = home.lead_day(&lead, &["run"], &body, JUN21_0830 + 7200);
    completed.expect(0, "done");
    assert_eq!(
        completed.body["data"]["executed"],
        json!(["research.assign"])
    );
    assert_eq!(completed.body["data"]["missing"], json!([]));
    let log = home.take_peer_log();
    assert_eq!(ops(&log), strings(&["research.assign"]));
    assert_eq!(log[0]["inputs"]["missing"], json!(["grant-b"]));
    let handoffs = home
        .state_files()
        .into_iter()
        .filter(|f| f.ends_with("handoffs.json"))
        .count();
    assert_eq!(handoffs, 1);

    // A quiet day still completes and re-arms the next opening.
    home.install_peers(&json!({"quiet": true}));
    let quiet = home.lead_day(&lead, &["run"], &body, JUN22_0830 + 60);
    quiet.expect(0, "done");
    assert_eq!(quiet.body["data"]["quiet"], true);
    assert_eq!(quiet.body["data"]["plan"]["at_s"], json!(JUN23_0830));
    home.take_peer_log();

    // One home writer: a second writer at the same place meets a conflict while the first holds it.
    home.install_peers(&json!({"hold_at": "index.import"}));
    let clock = [("JG_NOW_MS", ((JUN23_0830 + 60) * 1000).to_string())];
    let first = home.spawn(Some(&lead), &lead, &["run"], &body, &clock);
    home.while_peer_holds("index.import", || {
        let second = home.lead_day(&lead, &["run", "--mode", "one-off"], &body, JUN23_0830 + 61);
        second.expect(5, "conflict");
    });
    finish(first).expect(0, "done");
}

#[test]
fn manual_run_desk_read_serve_once_and_preserved_stop_and_unanswered_work() {
    let home = Home::start();
    let lead = home.lead();
    let carrier = home.carrier();
    let mika = home.enrol_seat("mika", true, true);
    home.give_powers(&mika, &["talk.wake.read"], json!({"At": home.place}));
    home.enable(&enabled_profile("08:30"));
    home.install_peers(&json!({}));
    let owner_id = home.owner_id();
    let principals = json!({"ResidentA": owner_id, "Mika": mika.id}).to_string();
    let rights = json!({"ResidentA": ["desk.table"], "Mika": ["feedback.votes"]}).to_string();
    let bound = [
        ("JG_PRINCIPALS", principals.clone()),
        ("JG_RIGHTS", rights.clone()),
    ];

    // An unanswered turn waits in the room; nothing here takes it.
    home.post_in_room("please look at grant-a", &lead.id);
    let unanswered = "due now: an answer in the room";
    assert_eq!(home.carrier_read(&carrier, &lead)["line"], unanswered);

    // A manual run: any time, all stages in order, no daily day spent and no wake moved.
    let manual = home.lead_day(&lead, &["run", "--mode", "one-off"], &json!({}), 0);
    manual.expect(0, "done");
    assert_eq!(manual.body["data"]["executed"], json!(OPS));
    assert!(manual.body["data"].get("plan").is_none());
    assert_eq!(ops(&home.take_peer_log()), strings(&OPS));
    assert_eq!(home.wake_notes(), 0);
    assert_eq!(home.carrier_read(&carrier, &lead)["line"], unanswered);

    // A direct, authorised desk read by ResidentA through the kit's channel: one operation, never repeated.
    let ask = json!({"op": "desk.table", "body": {}});
    let event = "\"01desk-read-1\"";
    let (asked, desk) = home.serve(None, &lead, &ask, event, &bound);
    assert_eq!(asked, "go desk.table\n");
    desk.expect(0, "done");
    assert_eq!(desk.body["data"]["principal"], "ResidentA");
    assert_eq!(
        desk.body["data"]["route"],
        json!({"kind": "addressed", "from": "ResidentA", "to": "ResidentA"})
    );
    assert_eq!(desk.body["data"]["event_id"], "01desk-read-1");
    let read = &desk.body["data"]["result"];
    assert_eq!(read["to"], "ResidentA");
    assert_eq!(read["desk"]["accepted"].as_array().unwrap().len(), 16);
    let log = home.take_peer_log();
    assert_eq!(ops(&log), strings(&["desk.table"]));
    assert_eq!(log[0]["mode"], "interactive");
    assert_eq!(
        log[0]["rights"],
        json!({"desk.table": true, "paused": false})
    );
    let (_, replay) = home.serve(None, &lead, &ask, event, &bound);
    assert_eq!(replay.body, desk.body);
    assert!(
        home.peer_log().is_empty(),
        "an accepted operation is not repeated"
    );

    // Mika holds no right to the desk; the kit can withhold; no channel or a forged request is refused.
    let (_, mika_desk) = home.serve(Some(&mika), &lead, &ask, "\"01mika-1\"", &bound);
    mika_desk.expect(4, "refused");
    let (_, mika_votes) = home.serve(
        Some(&mika),
        &lead,
        &json!({"op": "feedback.votes", "body": {"vote": 1}}),
        "\"01mika-2\"",
        &bound,
    );
    mika_votes.expect(0, "done");
    assert_eq!(mika_votes.body["data"]["principal"], "Mika");
    let (_, withheld) = home.serve(None, &lead, &ask, "stop", &bound);
    withheld.expect(4, "refused");
    let (asked, forged) = home.serve(
        None,
        &lead,
        &json!({"op": "desk.table", "route": {}}),
        event,
        &bound,
    );
    forged.expect(4, "refused");
    assert_eq!(asked, "");
    let (_, unknown_op) = home.serve(None, &lead, &json!({"op": "shell.exec"}), event, &bound);
    unknown_op.expect(4, "refused");
    let bare = home.day(None, &lead, &["serve-once"], &ask, &bound);
    bare.expect(4, "refused");
    assert!(
        bare.reason().contains("authenticated kit channel"),
        "{bare:?}"
    );
    assert_eq!(ops(&home.take_peer_log()), strings(&["feedback.votes"]));

    // The stop is kept: the Owner pauses mid-day, the next stage is not called and the day is not consumed;
    // after the Owner resumes, the run goes on from its checkpoint without repeating what was accepted.
    home.install_peers(&json!({"hold_at": "research.readings"}));
    let clock = [("JG_NOW_MS", ((JUN19_0830 + 60) * 1000).to_string())];
    let child = home.spawn(Some(&lead), &lead, &["run"], &json!({}), &clock);
    home.while_peer_holds("research.readings", || home.wake_pause_note("paused"));
    let stopped = finish(child);
    stopped.expect(3, "held");
    assert_eq!(stopped.reason(), "paused");
    assert_eq!(ops(&home.take_peer_log()), strings(&OPS[..8]));
    assert_eq!(
        home.wake_notes(),
        0,
        "a stopped day re-arms nothing while paused"
    );
    let still = home.lead_day(&lead, &["run"], &json!({}), JUN19_0830 + 120);
    still.expect(3, "held");
    home.wake_pause_note("resumed");
    home.install_peers(&json!({}));
    let went_on = home.lead_day(&lead, &["run"], &json!({}), JUN19_0830 + 180);
    went_on.expect(0, "done");
    assert_eq!(went_on.body["data"]["executed"], json!(OPS[8..]));
    assert_eq!(ops(&home.take_peer_log()), strings(&OPS[8..]));
    assert_eq!(
        home.carrier_read(&carrier, &lead)["line"],
        unanswered,
        "the unanswered turn is still due"
    );
}

#[test]
fn consumed_day_holds_after_owner_profile_change_without_rerunning_or_double_consuming() {
    let home = Home::start();
    let lead = home.lead();
    let carrier = home.carrier();
    home.install_peers(&json!({}));
    let mut profile = enabled_profile("08:30");
    home.enable(&profile);

    // Day D completes cleanly, emitting its handoffs, consuming day D once, and arming D+1.
    let first = home.lead_day(&lead, &["run"], &json!({}), JUN19_0830);
    first.expect(0, "done");
    assert_eq!(first.body["data"]["day"], "2028-06-19");
    assert_eq!(first.body["data"]["executed"], json!(OPS));
    assert_eq!(first.body["data"]["plan"]["at_s"], json!(JUN20_0830));
    assert_eq!(ops(&home.take_peer_log()), strings(&OPS));

    let files_after_first = home.state_files();
    let handoffs_after_first = home.state_json("handoffs.json");
    assert_eq!(handoffs_after_first.as_object().unwrap().len(), 2);
    let plan_after_first = home.state_json("plan.json");
    assert_eq!(plan_after_first["consumed"], json!(["2028-06-19"]));
    assert_eq!(home.wake_notes(), 1);

    // The Owner edits the profile after day D completed, changing policy_revision and input_revision,
    // and a pre-empting answer wakes the lead later the same day.
    profile["limits"]["assignments"]["pages_per_person_day"] = json!(10);
    home.enable(&profile);
    home.post_in_room("follow-up after today's opening", &lead.id);
    assert_eq!(
        home.carrier_read(&carrier, &lead)["line"],
        "due now: an answer in the room"
    );

    // A later daily or no-sync run on day D must hold without re-running index.refresh or
    // research.assign, emitting duplicate handoffs, or consuming day D twice.
    for (args, at_s) in [
        (&["run"][..], JUN19_0830 + 600),
        (&["run", "--mode", "no-sync"][..], JUN19_0830 + 660),
    ] {
        let later = home.lead_day(&lead, args, &json!({}), at_s);
        later.expect(3, "held");
        assert!(
            later.reason().starts_with("not due") && later.reason().contains("already consumed"),
            "{later:?}"
        );
        assert_eq!(later.body["data"]["due"], false);
        assert_eq!(later.body["data"]["consumed"], true);
    }

    // Even if the Owner also edits daily_at later on day D, day D stays consumed and holds.
    profile["daily_at"] = json!("08:35");
    home.enable(&profile);
    let after_schedule_edit = home.lead_day(&lead, &["run"], &json!({}), JUN19_0830 + 900);
    after_schedule_edit.expect(3, "held");
    assert!(
        after_schedule_edit.reason().starts_with("not due")
            && after_schedule_edit.reason().contains("already consumed"),
        "{after_schedule_edit:?}"
    );

    assert!(
        home.peer_log().is_empty(),
        "held runs must invoke zero peers: {:?}",
        home.peer_log()
    );
    assert_eq!(home.state_files(), files_after_first);
    assert_eq!(home.state_json("handoffs.json"), handoffs_after_first);
    assert_eq!(
        home.state_json("plan.json")["consumed"],
        json!(["2028-06-19"])
    );
    assert_eq!(home.wake_notes(), 1);

    // Day D+1 is unconsumed and runs once at its opening under the Owner's updated profile.
    profile["daily_at"] = json!("08:30");
    home.enable(&profile);
    let next_day = home.lead_day(&lead, &["run"], &json!({}), JUN20_0830);
    next_day.expect(0, "done");
    assert_eq!(next_day.body["data"]["day"], "2028-06-20");
    assert_eq!(next_day.body["data"]["executed"], json!(OPS));
    assert_eq!(next_day.body["data"]["plan"]["at_s"], json!(JUN21_0830));
    let next_log = home.take_peer_log();
    assert_eq!(ops(&next_log), strings(&OPS));
    let assign = next_log
        .iter()
        .find(|e| e["op"] == "research.assign")
        .unwrap();
    assert_eq!(assign["limits"]["pages_per_person_day"], json!(10));
    assert_eq!(
        home.state_json("plan.json")["consumed"],
        json!(["2028-06-19", "2028-06-20"])
    );
}

fn assert_held_day_repeats_nothing(
    home: &Home,
    reply: &DayReply,
    expected_handoffs: &Value,
    expected_files: &[String],
) {
    reply.expect(3, "held");
    assert!(reply.reason().contains("stale read"), "{reply:?}");
    assert!(
        home.peer_log().is_empty(),
        "held day after profile/body change must invoke zero peers: {:?}",
        home.peer_log()
    );
    assert_eq!(home.state_json("handoffs.json"), *expected_handoffs);
    assert_eq!(home.state_files(), expected_files);
}

#[test]
fn held_day_profile_change_does_not_repeat_accepted_ops() {
    let home = Home::start();
    let lead = home.lead();
    let mut profile = enabled_profile("08:30");
    home.enable(&profile);

    // Path 1: mid-day paused hold after index.refresh + research.assign have been accepted,
    // followed by an Owner profile change (without reverting!) and resume.
    home.install_peers(&json!({"hold_at": "research.assign"}));
    let paused_clock = [("JG_NOW_MS", ((JUN19_0830 + 60) * 1000).to_string())];
    let child = home.spawn(Some(&lead), &lead, &["run"], &json!({}), &paused_clock);
    home.while_peer_holds("research.assign", || home.wake_pause_note("paused"));
    let paused = finish(child);
    paused.expect(3, "held");
    assert_eq!(paused.reason(), "paused");
    assert_eq!(ops(&home.take_peer_log()), strings(&OPS[..9]));
    assert_eq!(home.wake_notes(), 0);
    let handoffs_after_pause = home.state_json("handoffs.json");
    assert_eq!(handoffs_after_pause.as_object().unwrap().len(), 2);
    let files_after_pause = home.state_files();

    // Edit profile (keeping the new value!) and resume; subsequent runs on day D repeat nothing.
    profile["limits"]["assignments"]["pages_per_person_day"] = json!(10);
    home.enable(&profile);
    home.wake_pause_note("resumed");
    home.install_peers(&json!({}));
    for (args, req, at_s) in [
        (&["run"][..], json!({}), JUN19_0830 + 180),
        (
            &["run"][..],
            json!({"body": {"note": "changed-body"}}),
            JUN19_0830 + 240,
        ),
        (
            &["run", "--mode", "no-sync"][..],
            json!({}),
            JUN19_0830 + 300,
        ),
    ] {
        let after = home.lead_day(&lead, args, &req, at_s);
        assert_held_day_repeats_nothing(&home, &after, &handoffs_after_pause, &files_after_pause);
    }
    assert_eq!(home.wake_notes(), 0);

    // Path 2: mid-day stale read hold (Owner edits profile while research.assign runs),
    // followed by day.py run on day D WITHOUT reverting the profile back.
    home.install_peers(&json!({"hold_at": "research.assign"}));
    let stale_clock = [("JG_NOW_MS", ((JUN20_0830 + 60) * 1000).to_string())];
    let batch_a = json!({"body": {"batch": "a"}});
    let child = home.spawn(Some(&lead), &lead, &["run"], &batch_a, &stale_clock);
    home.while_peer_holds("research.assign", || {
        profile["limits"]["assignments"]["pages_per_person_day"] = json!(8);
        home.enable(&profile);
    });
    let stale = finish(child);
    stale.expect(3, "held");
    assert!(stale.reason().contains("stale read"), "{stale:?}");
    assert_eq!(ops(&home.take_peer_log()), strings(&OPS[..9]));
    assert_eq!(home.wake_notes(), 0);
    let handoffs_after_stale = home.state_json("handoffs.json");
    assert_eq!(handoffs_after_stale.as_object().unwrap().len(), 4);
    let files_after_stale = home.state_files();

    home.install_peers(&json!({}));
    for (req, at_s) in [
        (batch_a, JUN20_0830 + 180),
        (json!({"body": {"batch": "b"}}), JUN20_0830 + 240),
    ] {
        let after = home.lead_day(&lead, &["run"], &req, at_s);
        assert_held_day_repeats_nothing(&home, &after, &handoffs_after_stale, &files_after_stale);
    }
    assert_eq!(home.wake_notes(), 0);

    // Path 3: mid-day pause followed by a body-only change holds, while resuming with the
    // unchanged profile and body still finishes OPS[9..] without duplicating hand-offs.
    home.install_peers(&json!({"hold_at": "research.assign"}));
    let body_clock = [("JG_NOW_MS", ((JUN21_0830 + 60) * 1000).to_string())];
    let body_v1 = json!({"body": {"batch": "v1"}});
    let child = home.spawn(Some(&lead), &lead, &["run"], &body_v1, &body_clock);
    home.while_peer_holds("research.assign", || home.wake_pause_note("paused"));
    let paused_body = finish(child);
    paused_body.expect(3, "held");
    assert_eq!(paused_body.reason(), "paused");
    assert_eq!(ops(&home.take_peer_log()), strings(&OPS[..9]));
    let handoffs_after_body_pause = home.state_json("handoffs.json");
    assert_eq!(handoffs_after_body_pause.as_object().unwrap().len(), 6);
    let files_after_body_pause = home.state_files();

    home.wake_pause_note("resumed");
    home.install_peers(&json!({}));
    let changed_body = home.lead_day(
        &lead,
        &["run"],
        &json!({"body": {"batch": "v2"}}),
        JUN21_0830 + 180,
    );
    assert_held_day_repeats_nothing(
        &home,
        &changed_body,
        &handoffs_after_body_pause,
        &files_after_body_pause,
    );
    let resumed_same = home.lead_day(&lead, &["run"], &body_v1, JUN21_0830 + 240);
    resumed_same.expect(0, "done");
    assert_eq!(resumed_same.body["data"]["executed"], json!(OPS[9..]));
    assert_eq!(ops(&home.take_peer_log()), strings(&OPS[9..]));
    assert_eq!(home.state_json("handoffs.json"), handoffs_after_body_pause);

    // Next clean day still runs once under the updated profile (pages_per_person_day = 8).
    let next_day = home.lead_day(&lead, &["run"], &json!({}), JUN22_0830);
    next_day.expect(0, "done");
    assert_eq!(next_day.body["data"]["day"], "2028-06-22");
    assert_eq!(next_day.body["data"]["executed"], json!(OPS));
    let next_log = home.take_peer_log();
    assert_eq!(ops(&next_log), strings(&OPS));
    let assign = next_log
        .iter()
        .find(|e| e["op"] == "research.assign")
        .unwrap();
    assert_eq!(assign["limits"]["pages_per_person_day"], json!(8));
    assert_eq!(
        home.state_json("handoffs.json").as_object().unwrap().len(),
        8
    );
}
