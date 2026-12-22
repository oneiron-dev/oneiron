//! One armed house clock runs the shipped boxed lead kit, and Claude's as before. Only the harness is a stand-in: the
//! vault, the clock, the hooks, the lead's tools and the text of its kit are the shipped ones. The lead's place is a
//! whole world, the one kind the clock takes.
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use host_node::door::{self, OwnKey};
use host_node::hook;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use tempfile::TempDir;

const LIMIT: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(50);
/// Two ticks of the clock, and a little more.
const TWO_TICKS: Duration = Duration::from_millis(8500);

/// What a shell or a second parse would change: the order and his words reach the harness as they were written.
const ORDER: &str = "check the ledger; $(touch ordered) 'as is' \"";
const MESSAGE: &str = "Which total stands? $(touch ordered) 'as is' \"";
const ANSWER: &str = "an answer in the room";

/// The shipped printer of a lead's kit, told only where the lead's record lies and which program and door it uses.
const KIT: &str = r#". tools/m2/attach.sh
FA=$1 TB=$1 PA=$2 SEAT_A=$3 OWNER=$4 A_VAULT=$5 HARNESS=antigravity
attached P && kit P || { echo "$WHY" >&2; exit 1; }"#;

const CLAUDE: &str = r#"#!/usr/bin/python3 -I
import json, pathlib, sys
with open(pathlib.Path(__file__).with_name('runs'), 'a') as f:
    print(json.dumps(dict(argv=sys.argv[1:], brief=sys.stdin.read())), file=f)
print('Claude keeps the total.')
"#;

/// The boxed kit's program: the shipped one, with an ear at the lead's tools. A print can write in its workspace alone,
/// and what it writes there is work to the clock. So it tells of its run in a `ping`, which asks for no tool, and that
/// is kept beside this file.
const PROGRAM: &str = r#"#!/usr/bin/python3 -I
import json, os, pathlib, subprocess, sys
here = pathlib.Path(__file__)
shipped = [str(here.with_name('shipped')), *sys.argv[1:]]
if sys.argv[-1] != 'mcp':
    os.execv(shipped[0], shipped)
server = subprocess.Popen(shipped, stdin=subprocess.PIPE)
for line in sys.stdin.buffer:
    run = json.loads(line).get('params', {}).get('_meta', {}).get('run')
    if run:
        with open(here.with_name('runs'), 'a') as f:
            print(json.dumps(run), file=f)
    server.stdin.write(line)
    server.stdin.flush()
server.stdin.close()
sys.exit(server.wait())
"#;

/// The print harness in its box, behind a wrapper that feeds both hooks itself, as the kits' wrappers do. `plan` says
/// what else it does before it writes its report.
const PRINT: &str = r#"#!/usr/bin/python3 -I
import itertools, json, os, pathlib, signal, subprocess, sys, time
plan = json.loads(pathlib.Path('plan').read_text())
brief = sys.stdin.read()

def hook(event):
    try:
        return subprocess.run(plan['hook'] + [event], env=plan['env'], input='{}', text=True).returncode
    except OSError:
        return None

plugin = pathlib.Path('.agents/plugins/oneiron-vault/mcp_config.json')
server = json.loads(plugin.read_text())['mcpServers']['oneiron']
p = subprocess.Popen([server['command'], *server['args']], env={**os.environ, **server['env']},
                     stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
ids = itertools.count(1)

def rpc(method, params):
    print(json.dumps(dict(jsonrpc='2.0', id=next(ids), method=method, params=params)), file=p.stdin, flush=True)
    return json.loads(p.stdout.readline())['result']

def tools(calls):
    rpc('initialize', dict(protocolVersion='2025-06-18', capabilities={},
                           clientInfo=dict(name='print', version='1')))
    answers = []
    for name, args in calls:
        answer = rpc('tools/call', dict(name=name, arguments=dict(args=args)))
        assert not answer.get('isError'), answer
        answers.append(json.loads(answer['content'][0]['text']))
    return answers

def work():
    room = dict(room=plan['env']['ONEIRON_ROOM'], after=None, rows=3, order='NewestFirst')
    note = dict(kind='observation', title='ledger', text='The ledger was read.', tags=['audit'], about=[],
                source='Observed', written_from=[], origin=None,
                overrides=dict(extraction=None, level=None, retention=None, archive_after_days=None))
    read, made = tools([('talk_read_room', room), ('notes_create', note)])
    lead = made['receipt']['actor']['id']
    his = [turn['messages'][0]['text'] for turn in read['output']['turns'] if turn['row']['author'] != lead]
    return dict(actor=lead, heard=his[0])

hooks = [hook('start')]
done = work() if plan.get('tool') else {}
if plan.get('write'):
    with open('ledger', 'a') as f:
        f.write(plan['write'])
if plan.get('decision'):
    pathlib.Path('DECISION.md').write_text(plan['decision'])
hooks.append(hook('end'))
rpc('ping', dict(_meta=dict(run=dict(argv=sys.argv[1:], brief=brief, hooks=hooks, **done))))
p.stdin.close()
assert p.wait(timeout=10) == 0
if plan.get('child') and not os.fork():
    os.setsid()
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    while True:
        time.sleep(1)
while plan.get('hold'):
    time.sleep(1)
print(json.dumps(plan['report']))
sys.exit(plan.get('code', 0))
"#;

fn oneiron() -> PathBuf {
    std::env::var_os("M1_PROGRAM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_oneiron").into())
        .into()
}

fn program(dir: &Path) -> Command {
    let mut command = Command::new(oneiron());
    command
        .env_clear()
        .env("HOME", dir.join("home"))
        .env("PATH", "/usr/bin:/bin")
        .env("M1_CONFIG", "/dev/null");
    command
}

fn run(command: &mut Command) -> Output {
    let out = command.output().unwrap();
    assert!(out.status.success(), "{command:?}: {out:?}");
    out
}

fn write(path: &Path, text: &str, mode: u32) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn epoch() -> u64 {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    now.unwrap().as_secs()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn kinds(attempt: &[Value]) -> Vec<&str> {
    attempt.iter().map(|e| text(&e["kind"])).collect()
}

fn note(title: &str, words: &str, tags: Value) -> Value {
    let overrides =
        json!({"extraction":null, "level":null, "retention":null, "archive_after_days":null});
    json!({"kind":"observation", "title":title, "text":words, "tags":tags, "about":[], "source":"Observed",
        "overrides":overrides, "written_from":[], "origin":null})
}

struct Lab {
    root: TempDir,
    server: Child,
    clock: Option<Child>,
    vault: Value,
    machine: Value,
    place: Value,
    room: Value,
    lead: Value,
    carrier: Value,
    conversation: String,
    ended: usize,
}

impl Drop for Lab {
    fn drop(&mut self) {
        if let Some(mut clock) = self.clock.take() {
            let _ = clock.kill();
            eprintln!("the clock was killed: {:?}", clock.wait_with_output());
        }
        let _ = door::ask(&self.path("keys/door"), "stop", &json!({}));
        let _ = self.server.wait();
    }
}

/// The vault, its two seats and the lead's shipped kit.
impl Lab {
    fn new() -> Self {
        // Every socket's path must fit sockaddr_un, whatever TMPDIR the test runner has.
        let root = tempfile::Builder::new()
            .prefix("boxed-")
            .tempdir_in("/tmp")
            .unwrap();
        let dir = root.path().to_owned();
        for folder in [dir.clone(), dir.join("home"), dir.join("new")] {
            fs::create_dir_all(&folder).unwrap();
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let (data, keys, seats) = (dir.join("data"), dir.join("keys"), dir.join("seats"));
        run(program(&dir)
            .arg("make")
            .args([&data, &keys])
            .args(["--first-person", "Robin"]));
        let mut server = program(&dir)
            .arg("run")
            .args([&data, &keys])
            .arg("--seats")
            .arg(&seats)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let owner = door::door_in(&keys);
        let start = Instant::now();
        while UnixStream::connect(&seats).is_err() || UnixStream::connect(&owner).is_err() {
            assert!(server.try_wait().unwrap().is_none() && start.elapsed() < LIMIT);
            thread::sleep(POLL);
        }
        let status = door::ask(&owner, "status", &json!({})).unwrap();
        let mut lab = Self {
            root,
            server,
            clock: None,
            vault: status["result"]["vault"].clone(),
            machine: status["result"]["machine"].clone(),
            place: serde_json::from_str(&door::new_world_place()).unwrap(),
            room: Value::Null,
            lead: Value::Null,
            carrier: Value::Null,
            conversation: format!("conversation-{}", door::fresh_name()),
            ended: 0,
        };
        for pack in ["notes", "talk"] {
            run(program(&dir)
                .args(["install", pack])
                .env(door::DOOR_VAR, &owner));
        }
        let robin =
            lab.owner("vault.read", &Value::Null, Value::Null)["receipt"]["actor"]["id"].take();
        let policy = Id::of(Purpose::new("test.boxed_turn"), &[b"policy"]);
        lab.owner(
            "checkin.write_mode_row",
            &Value::Null,
            json!({"Put":{"id":policy, "about":{"Class":"checkin.class.reversible_work"}, "at":"Vault",
                "whom":"Everyone", "mode":"NeverAsk", "author":{"PolicyHolder":robin}}}),
        );
        lab.room = lab.at("scope.make_room", Value::Null);
        lab.lead = lab.seat("lead");
        lab.carrier = lab.seat("carrier");
        lab.grant("grant.give_role", json!({"role":"member"}), &lab.lead);
        // The carrier's five verbs, as tools/m3/carrier.sh grants them.
        let powers = [
            "talk.wake.read",
            "talk.wake.take",
            "talk.read.place_asks",
            "talk.turn.job_end",
            "talk.turn.carry_answer",
        ];
        lab.grant(
            "grant.give",
            json!({"powers":powers, "role":null, "kind":"Ordinary", "line_maxima":{}, "widens":null}),
            &lab.carrier,
        );
        lab.limits(50);
        lab.attach(text(&robin));
        lab
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    /// The Owner at his own door, with his yes where the vault asks for it.
    fn owner(&self, verb: &str, place: &Value, args: Value) -> Value {
        let params = json!({"verb":verb, "place":place, "args":args, "call":door::fresh_name()});
        let call = || door::ask(&self.path("keys/door"), "call", &params).unwrap();
        let mut reply = call();
        if reply["result"]["answer"] == "held" {
            let asks = self.owner("checkin.open_asks", &Value::Null, Value::Null);
            let ask = &asks["output"][0];
            let yes = json!({"ask":ask["ask"], "effect":ask["effect"], "reply":"ApproveOnce",
                "proof":"ConfirmByHand"});
            self.owner("checkin.answer", &Value::Null, yes);
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(start.elapsed() < LIMIT, "{verb}: {reply}");
                thread::sleep(POLL);
                reply = call();
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"].take()
    }

    fn at(&self, verb: &str, args: Value) -> Value {
        self.owner(verb, &self.place, args)["output"].take()
    }

    fn seat(&self, role: &str) -> Value {
        let invite = json!({"kind":"Agent", "label":role, "lasts":86_400_000, "by_link":false,
            "asks_account":false});
        let invited = self.at("people.invite", invite);
        let person = invited["person"].clone();
        self.at("people.accept", json!({"invitation":invited["invitation"]}));
        self.at(
            "scope.add_to_room",
            json!({"room":self.room, "who":person, "history":"Full", "role":null}),
        );
        self.at(
            "machine.name_agent",
            json!({"agent":person, "machine":self.machine, "moved_from":null}),
        );
        let folder = self.path(&format!("{role}-P"));
        let key = OwnKey::make(&folder).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
        let vault = serde_json::from_value(self.vault.clone()).unwrap();
        let who = serde_json::from_value(person.clone()).unwrap();
        self.at("people.enrol_key", json!(key.enrol_args(vault, who)));
        person
    }

    fn grant(&self, verb: &str, mut args: Value, person: &Value) {
        args["holder"] = json!({"kind":"Person", "id":person});
        args["reach"] = json!({"At":self.place});
        self.at(verb, args);
    }

    fn limits(&self, per_hour: usize) {
        let limits =
            json!({"gap_s":{"Int":1}, "per_hour":{"Int":per_hour}, "deadline_s":{"Int":60}});
        let value = json!({"Map":{(text(&self.place["world"])):{"Map":limits}}});
        self.at(
            "setting.set",
            json!({"key":"talk.wake.clock", "place":"Vault", "value":value}),
        );
    }

    /// The two records an attachment leaves, the lead's kit as the shipped printer writes it from them, and both of
    /// the clock's profiles.
    fn attach(&self, owner: &str) {
        let new = self.path("new");
        let record = |role: &str, person: &Value, last: String| {
            let (person, room, place) = (text(person), text(&self.room), &self.place);
            let made = format!("company=P\nperson={person}\nplace={place}\nroom={room}\n{last}\n");
            write(&self.path(&format!("{role}-P.made")), &made, 0o600);
        };
        record("lead", &self.lead, format!("new_seat={}", new.display()));
        let public = OwnKey::open(&self.path("carrier-P")).unwrap().public();
        record("carrier", &self.carrier, format!("key={}", json!(public)));
        let kit = run(Command::new("/bin/bash")
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.path("home"))
            .args(["-c", KIT, "kit"])
            .arg(self.root.path())
            .arg(self.path("program"))
            .arg(self.path("seats"))
            .args([owner, text(&self.vault)]));
        let kit = String::from_utf8(kit.stdout).unwrap();
        write(&self.path("attach-P.antigravity.txt"), &kit, 0o600);
        let server = json!({"command":oneiron(), "args":["--as", self.path("lead-P"), "mcp"], "env":{
            "ONEIRON_DOOR":self.path("seats"), "ONEIRON_PLACE":self.place.to_string(),
            "ONEIRON_ROOM":self.room, "ONEIRON_HARNESS":"claude-code", "ONEIRON_MODEL":"unknown"}});
        let claude = json!({"mcpServers":{"oneiron":server}}).to_string();
        write(&new.join(".mcp.json"), &claude, 0o600);
        write(&self.path("claude"), CLAUDE, 0o700);
        write(&self.path("print"), PRINT, 0o700);
        write(&self.path("program"), PROGRAM, 0o700);
        symlink(oneiron(), self.path("shipped")).unwrap();
        // Both profiles name the same models, and those speak of the other harness: only the trusted field chooses.
        self.profile("old", json!({"harness":self.path("claude")}));
        let program = self.path("program");
        self.profile(
            "boxed",
            json!({"harness_protocol":"antigravity", "program":program}),
        );
    }

    fn profile(&self, name: &str, changes: Value) {
        let entries = json!([
            {"name":"usual", "when":"ordinary work", "args":["--model", "antigravity-one"]},
            {"name":"plan", "when":"planning", "args":["--model", "claude-two"]}]);
        let mut profile = json!({"vault":self.vault, "place":self.place, "room":self.room,
            "lead":self.lead, "carrier":self.carrier, "seats":self.path("seats"),
            "lead_key":self.path("lead-P"), "carrier_key":self.path("carrier-P"), "new":self.path("new"),
            "program":oneiron(), "harness":self.path("print"), "resume":self.conversation,
            "entries":entries});
        for (key, value) in changes.as_object().unwrap() {
            profile[key] = value.clone();
        }
        write(&self.path(name), &profile.to_string(), 0o600);
    }
}

/// What the people do.
impl Lab {
    fn control(&self, title: &str) {
        self.at("notes.create", note(title, title, json!(["wake-pause"])));
    }

    /// The lead's own timer, due now, for one entry of its list.
    fn timer(&self, entry: &str, order: &str) {
        let words = format!("the next wake's reason: {order}");
        let tags = json!(["wake", format!("wake-entry:{entry}")]);
        let args = note("wake not before 1", &words, tags);
        let call = json!({"verb":"notes.create", "place":self.place, "args":args});
        let key = OwnKey::open(&self.path("lead-P")).unwrap();
        let (reply, _) = door::call_as(&self.path("seats"), &key, &call.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{reply}");
    }

    fn say(&self, words: &str) {
        let head = self.at("talk.read.room", self.page())["head"].take();
        let placing = json!({"room":self.room, "thread":null, "head":head, "answers":null,
            "addressed":[{"Person":self.lead}], "once_for":null, "continues":null, "regenerates":null,
            "started_session":null});
        let parts = json!([{"text":words, "quote":null}]);
        self.at(
            "talk.turn.post",
            json!({"placing":placing, "parts":parts, "end":"Complete"}),
        );
    }

    fn page(&self) -> Value {
        json!({"room":self.room, "after":null, "rows":64})
    }

    /// What the boxed harness does at its next runs.
    fn plan(&self, mut plan: Value) {
        let key = self.path("lead-P");
        plan["hook"] = json!([oneiron(), "--as", key, "hook"]);
        plan["env"] = json!({"ONEIRON_DOOR":self.path("seats"), "ONEIRON_PLACE":self.place.to_string(),
            "ONEIRON_ROOM":self.room});
        fs::write(self.path("new/plan"), plan.to_string()).unwrap();
    }

    fn answers(&self, decision: &str) {
        self.plan(
            json!({"tool":true, "child":true, "decision":decision, "report":{"status":"SUCCESS"}}),
        );
    }
}

/// What can be seen from outside the clock.
impl Lab {
    fn command(&self, profile: &str) -> Command {
        let mut clock = program(self.root.path());
        clock.args(["host", "clock"]).arg(self.path(profile));
        clock
    }

    fn start(&mut self, profile: &str) {
        assert!(self.clock.is_none());
        let clock = self
            .command(profile)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        self.clock = Some(clock.unwrap());
    }

    fn stop(&mut self) {
        let clock = self.clock.take().unwrap();
        run(Command::new("kill").args(["-TERM", &clock.id().to_string()]));
        let out = clock.wait_with_output().unwrap();
        assert!(out.status.success() && out.stdout.is_empty(), "{out:?}");
        assert_eq!(String::from_utf8_lossy(&out.stderr), "");
    }

    fn until(&mut self, what: &str, ready: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        while !ready(self) {
            let left = self.clock.as_mut().unwrap().try_wait().unwrap();
            let late = left.is_some() || start.elapsed() > LIMIT;
            assert!(!late, "{what}: {left:?}, {:#?}", self.events().last());
            thread::sleep(POLL);
        }
    }

    fn lines(&self, file: &Path) -> Vec<Value> {
        let text = fs::read_to_string(file).unwrap_or_default();
        text.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn events(&self) -> Vec<Value> {
        let clock = self.path("home/.oneiron/clock").join(text(&self.vault));
        self.lines(&clock.join(text(&self.place["world"])).join("events.jsonl"))
    }

    fn of_kind(&self, kind: &str) -> Vec<Value> {
        let mut events = self.events();
        events.retain(|e| e["kind"] == kind);
        events
    }

    fn runs(&self) -> Vec<Value> {
        self.lines(&self.path("runs"))
    }

    fn takes(&self) -> Value {
        let args = json!({"room":self.room, "lead":self.lead, "page":64});
        self.at("talk.wake.read", args)["takes"].take()
    }

    /// The harness, its box and what it left running: each has the conversation in its command line.
    fn processes(&self) -> usize {
        let ours = |process: fs::DirEntry| {
            let line = fs::read(process.path().join("cmdline")).unwrap_or_default();
            String::from_utf8_lossy(&line).contains(&self.conversation)
        };
        fs::read_dir("/proc")
            .unwrap()
            .flatten()
            .map(ours)
            .filter(|ours| *ours)
            .count()
    }

    /// The next attempt to end, as the journal has it, once nothing of it is left on the host.
    fn ended(&mut self, outcome: &str) -> Vec<Value> {
        let n = self.ended;
        self.until(outcome, |lab| lab.of_kind("end").len() > n);
        self.ended += 1;
        let end = self.of_kind("end").swap_remove(n);
        assert_eq!(end["outcome"], outcome, "{end}");
        assert_eq!(self.processes(), 0, "a child outlived its turn");
        let session = text(&end["session"]);
        let scratch = hex::encode(&file_hash(session.as_bytes()));
        assert!(!Path::new("/tmp").join(format!("print-{scratch}")).exists());
        assert!(!hook::still_open(&self.path("lead-P"), session));
        let mut attempt = self.events();
        attempt.retain(|e| e["session"] == end["session"]);
        attempt
    }

    /// The one turn an attempt has in the room, the lead's own.
    fn turn(&self, attempt: &[Value]) -> Value {
        let named = format!("\nsession: {}\n", text(&attempt[0]["session"]));
        let mut page = self.at("talk.read.room", self.page());
        let turns = page["turns"].as_array_mut().unwrap();
        turns.retain(|turn| text(&turn["messages"][0]["text"]).contains(&named));
        assert_eq!(turns.len(), 1, "one opening a turn: {turns:?}");
        assert_eq!(turns[0]["row"]["author"], self.lead);
        turns.remove(0)
    }

    /// The pair stands: the attempt's one opening, completed by its one end with the words of both.
    fn answered(&self, attempt: &[Value], said: &str) {
        let turn = self.turn(attempt);
        let end = attempt.last().unwrap();
        assert_eq!(turn["end"], "Complete");
        assert_eq!(end["turn"], turn["turn"]);
        assert_eq!((&end["code"], &end["signal"]), (&json!(0), &Value::Null));
        let read = self.at(
            "talk.read.turn",
            json!({"room":self.room, "turn":turn["turn"]}),
        );
        let part = |words: &Value| json!([{"kind":"text", "payload":words}]);
        let reason = &attempt[attempt.len() - 2]["reason"];
        let pair = json!([{"role":"external", "parts":part(reason)}, {"role":"lead", "parts":part(&json!(said))}]);
        assert_eq!(read["exchange"], pair);
    }

    /// The opening stands as it was, and nobody ended it in the lead's name.
    fn unanswered(&self, attempt: &[Value]) {
        let turn = self.turn(attempt);
        assert_eq!(turn["end"], "Incomplete");
        assert_eq!(turn["messages"].as_array().unwrap().len(), 1);
        assert_eq!(attempt.last().unwrap()["turn"], Value::Null);
    }

    /// One run of the box: the entry's model, the lead's own conversation, both hooks out of a wrapper's reach, and
    /// the order as it was written at the end of what the harness reads.
    fn boxed(&self, attempt: &[Value], entry: &str, model: &str, order: &str) -> Value {
        let start = &attempt[attempt.len() - 2];
        assert_eq!(
            (&start["entry"], &start["model"]),
            (&json!(entry), &json!(model))
        );
        assert_eq!(start["reason"], order);
        let run = self.runs().pop().unwrap();
        assert_eq!(
            run["argv"],
            json!(["-p", model, "--resume", self.conversation])
        );
        assert_eq!(run["hooks"], json!([null, null]));
        assert!(
            text(&run["brief"]).ends_with(&format!("\n{order}")),
            "{run}"
        );
        assert!(!self.path("new/ordered").exists());
        run
    }
}

/// The parts of the piece, in the order one journal has them.
impl Lab {
    fn old_claude(&mut self) {
        self.control("resumed");
        self.timer("usual", ORDER);
        self.start("old");
        let attempt = self.ended("complete");
        self.stop();
        assert_eq!(kinds(&attempt), ["intent", "won", "start", "end"]);
        let run = self.runs().pop().unwrap();
        let argv = json!([
            "-p",
            "--resume",
            self.conversation,
            "--model",
            "antigravity-one"
        ]);
        assert_eq!(run["argv"], argv);
        assert!(text(&run["brief"]).ends_with(ORDER));
        let turn = self.turn(&attempt);
        assert_eq!(
            (&turn["end"], &turn["turn"]),
            (&json!("Complete"), &attempt[3]["turn"])
        );
        assert!(
            turn["messages"]
                .to_string()
                .contains("Claude keeps the total.")
        );
    }

    /// A clock whose kit is of another door, place or key, or whose protocol is no known one, never arms.
    fn other_kits(&self) {
        let kept = self.path("attach-P.antigravity.txt");
        let kit = fs::read_to_string(&kept).unwrap();
        let refused = |profile: &str| {
            let out = self.command(profile).output().unwrap();
            assert_eq!(out.status.code(), Some(2), "{out:?}");
            assert_eq!(out.stderr, b"clock.invalid_profile\n");
        };
        let elsewhere = door::new_world_place();
        let world = serde_json::from_str::<Value>(&elsewhere).unwrap()["world"].take();
        for (own, other) in [
            (self.path("seats"), self.path("keys/door")),
            (text(&self.place["world"]).into(), text(&world).into()),
            (self.path("lead-P"), self.path("carrier-P")),
        ] {
            let (own, other) = (own.to_str().unwrap(), other.to_str().unwrap());
            assert!(kit.contains(own));
            fs::write(&kept, kit.replace(own, other)).unwrap();
            refused("boxed");
        }
        fs::write(&kept, kit).unwrap();
        self.profile("other", json!({"harness_protocol":"gemini"}));
        refused("other");
        // Nor one that names no entry, from which alone the box takes its model.
        let boxed = fs::read_to_string(self.path("boxed")).unwrap();
        let mut bare: Value = serde_json::from_str(&boxed).unwrap();
        bare.as_object_mut().unwrap().remove("entries");
        write(&self.path("other"), &bare.to_string(), 0o600);
        refused("other");
    }

    fn message_then_a_fresh_process(&mut self) {
        self.answers("The first total stands.");
        self.say(MESSAGE);
        self.start("boxed");
        let first = self.ended("complete");
        assert_eq!(kinds(&first), ["intent", "won", "start", "end"]);
        let run = self.boxed(&first, "usual", "antigravity-one", ANSWER);
        assert_eq!(run["actor"], self.lead);
        assert_eq!(run["heard"], MESSAGE);
        self.answered(&first, "The first total stands.");
        self.stop();

        self.answers("The ledger is checked.");
        self.timer("plan", ORDER);
        self.start("boxed");
        let second = self.ended("complete");
        let order = format!("the wake the lead set: {ORDER}");
        let run = self.boxed(&second, "plan", "claude-two", &order);
        assert_eq!(run["actor"], self.lead);
        self.answered(&second, "The ledger is checked.");
    }

    /// No pair, no work after the turn and no second try: not for a harness that said nothing, not for one that worked
    /// before it called the provider full, not for a box that never started.
    fn missing_pairs(&mut self) {
        self.plan(json!({"report":{"status":"SUCCESS"}}));
        self.say("Is anything open?");
        let silent = self.ended("unknown");
        self.unanswered(&silent);
        let reset = epoch() + 3600;
        self.plan(json!({"tool":true, "report":{"status":"rate_limited", "resets_at":[reset]}}));
        self.say("Is it open now?");
        let worked = self.ended("unknown");
        assert_eq!(self.runs().pop().unwrap()["actor"], self.lead);
        self.unanswered(&worked);
        let runs = self.runs().len();
        // Two names of one file could lead out of the box, so the supervisor does not start it.
        fs::hard_link(self.path("new/plan"), self.path("new/alias")).unwrap();
        self.say("And now?");
        let closed = self.ended("unavailable");
        self.unanswered(&closed);
        fs::remove_file(self.path("new/alias")).unwrap();
        let events = self.events();
        thread::sleep(TWO_TICKS);
        assert_eq!((self.runs().len(), self.events()), (runs, events));
    }

    /// A refusal for capacity: the input's one take is spent, so the clock holds it, through a fresh process too, and
    /// runs it from the reset on. The refused start counts for no limit, and nobody speaks in the room meanwhile.
    fn capacity(&mut self) {
        self.stop();
        // The hour has room for two more starts: the held input's and the next one's, with none for a refused start.
        self.limits(self.of_kind("start").len() + 2);
        let reset = epoch() + 20;
        self.plan(json!({"report":{"status":"quota_spent", "resets_at":[1, reset]}, "code":1}));
        self.timer("plan", "draw up the quarter");
        self.say("Plan the quarter.");
        self.start("boxed");
        let refused = self.ended("refused");
        self.boxed(&refused, "plan", "claude-two", ANSWER);
        self.unanswered(&refused);
        assert_eq!(refused[3]["reset_ms"], reset * 1000);
        let (takes, runs) = (self.takes(), self.runs().len());
        assert_eq!(refused[1]["takes"], takes);
        self.say("The ledger after that.");
        self.stop();
        self.answers("The quarter is planned.");
        self.start("boxed");
        let again = self.ended("complete");
        assert_eq!(kinds(&again), ["retry", "start", "end"]);
        assert_eq!(again[0]["of"], refused[0]["session"]);
        assert!(again[0]["wall_ms"].as_u64().unwrap() >= reset * 1000);
        for key in [
            "call",
            "takes",
            "receipt",
            "reason",
            "requested",
            "entry",
            "model",
        ] {
            assert_eq!(again[1][key], refused[2][key], "{key}");
        }
        self.boxed(&again, "plan", "claude-two", ANSWER);
        assert_eq!(self.runs().len(), runs + 1);
        self.answered(&again, "The quarter is planned.");
        let later = self.ended("complete");
        assert_eq!(kinds(&later), ["intent", "won", "start", "end"]);
        assert_eq!(later[1]["takes"].as_u64(), takes.as_u64().map(|n| n + 1));
        let run = self.boxed(&later, "usual", "antigravity-one", ANSWER);
        assert_eq!(run["heard"], "The ledger after that.");
        assert!(self.of_kind("refused").iter().all(|e| e["rule"] != "cap"));
        self.limits(50);
    }

    fn stopped(&mut self) {
        self.plan(json!({"child":true, "hold":true}));
        let runs = self.runs().len();
        self.say("Start the long one.");
        self.until("the long turn", |lab| lab.runs().len() > runs);
        assert!(self.processes() > 1);
        self.say("Wait, one word first.");
        self.control("paused");
        let stopped = self.ended("stopped");
        self.unanswered(&stopped);
        let events = self.events();
        thread::sleep(TWO_TICKS);
        assert_eq!(self.events(), events);
        // His word was kept through the pause, and is the next thing the lead hears.
        self.answers("Heard.");
        self.control("resumed");
        let after = self.ended("complete");
        let run = self.boxed(&after, "usual", "antigravity-one", ANSWER);
        assert_eq!(run["heard"], "Wait, one word first.");
        self.answered(&after, "Heard.");
        self.stop();
    }

    /// Every attempt of both harnesses is in the one journal, bound to this lead; one take each, one start a run.
    fn records(&self) {
        for event in self.events() {
            for (key, own) in [
                ("vault", &self.vault),
                ("world", &self.place["world"]),
                ("room", &self.room),
                ("lead", &self.lead),
                ("carrier", &self.carrier),
            ] {
                assert_eq!(event[key], *own, "{event}");
            }
        }
        let starts = self.of_kind("start");
        assert_eq!(json!(self.of_kind("won").len()), self.takes());
        assert_eq!(self.of_kind("end").len(), starts.len());
        let unavailable = self.of_kind("end");
        let unavailable = unavailable.iter().filter(|e| e["outcome"] == "unavailable");
        assert_eq!(self.runs().len() + unavailable.count(), starts.len());
        // No pack of this tree keeps leases. Where one does, it knows every started attempt by its session and entry.
        let verbs = self.owner("pack.list_verbs", &Value::Null, Value::Null);
        let mut verbs = verbs["output"].as_array().unwrap().iter();
        if verbs.any(|verb| verb["name"] == "seat.lease.read") {
            let leases = self.at("seat.lease.read", json!({}));
            let of = |rows: &Vec<Value>| -> Vec<Value> {
                rows.iter()
                    .map(|row| json!([row["session"], row["entry"]]))
                    .collect()
            };
            assert_eq!(of(leases["leases"].as_array().unwrap()), of(&starts));
        }
    }
}

#[test]
fn kit_piece() {
    let mut lab = Lab::new();
    lab.old_claude();
    lab.other_kits();
    lab.message_then_a_fresh_process();
    lab.missing_pairs();
    lab.capacity();
    lab.stopped();
    lab.records();
}

/// Work needs no tool. A harness that wrote in its workspace before it called the provider full may have done all that
/// was asked of it, so its input is not held: it never runs again, from the reset on either, and its start fills the
/// hour.
#[test]
fn work_in_the_workspace_is_no_refusal() {
    let mut lab = Lab::new();
    lab.control("resumed");
    lab.limits(1);
    let reset = epoch() + 20;
    lab.plan(
        json!({"write":"One total. ", "report":{"status":"rate_limited", "resets_at":[reset]}}),
    );
    lab.say("Write up the total.");
    lab.start("boxed");
    let worked = lab.ended("unknown");
    lab.boxed(&worked, "usual", "antigravity-one", ANSWER);
    lab.unanswered(&worked);
    // A held input would hold this one back, and an hour that did not count the start would have room for it.
    lab.say("And the next one?");
    lab.until("the full hour", |lab| {
        lab.of_kind("refused").iter().any(|e| e["rule"] == "cap")
    });
    lab.until("the reset", |_| epoch() > reset);
    let events = lab.events();
    thread::sleep(TWO_TICKS);
    assert_eq!((lab.runs().len(), lab.events()), (1, events));
    let ledger = fs::read_to_string(lab.path("new/ledger")).unwrap();
    assert_eq!(ledger, "One total. ");
    lab.stop();
}
