//! The house clock runs a company's boxed turn on a fresh pair of machines. The pair, the company's lead and carrier, its
//! kit, the clock, the box, the hooks and the lead's tools are the shipped ones. The test's own are the harness, which
//! stands in for the boxed print, and the observer through which every host-side call of a turn passes.
use host_node::door::{self, OwnKey};
use host_node::hook;
use proofs_host::program::program;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use tempfile::TempDir;

/// The clock starts a turn only when the vault proves the lead's seat within a second (clock/mod.rs, `tick_with`). A busy
/// host can miss that for minutes; the clock asks again at each tick, and so long the test waits.
const LIMIT: Duration = Duration::from_secs(600);
const POLL: Duration = Duration::from_millis(50);
/// Two ticks of the clock, and a little more.
const TWO_TICKS: Duration = Duration::from_millis(8500);
/// The watcher's one tick and the lease of its last good read (clock/mod.rs), then the guard's grace (clock/guard.rs).
const ONE_TICK_STOP_MS: u64 = 4000;

/// What a shell or a second parse would change reaches the lead as it was written.
const ORDER: &str = "check the ledger; $(touch ordered) 'as is' \"";
const WORDS: [&str; 3] = [
    "Keep the first total.\n  $(touch ordered) 'as is' \"\n\nThen close page two.",
    "Wait: page three \\n comes first.",
    "Page four is mine; leave it.",
];
const NEXT: &str = "read page five";
const NEWS: &str = "the kestrel count is folded: 212 pages";
const ANSWER: &str = "an answer in the room";
const NO_TAKE: &str = "no-take";
const MENU: &str = "Wake entry usual: ordinary work\nWake entry plan: planning";
const NOTICE: &str = "Wake entry \"retired\" is not on your list; running \"usual\".";

/// The clock and the wake's policy take a whole world alone, so P's home is one, as it is for a company attached before a
/// home was a project (tools/m2/attach.sh, `attached`). Everything else about P is made by the tools as they stand.
const PAIR: &str = r#"
umask 077
. tools/m3/carrier.sh
. tools/m2/seat.sh
m1_config
trap 'stop_b; stop_a' EXIT
company_home() {
    PROJECT=""
    ask "P's place" "$T/home.place" oa id && COMPANY=$(head -n 1 "$T/home.place") || return 1
    ask "P's room" "$T/home.room" oa call scope.make_room --place "$COMPANY" "$M1_MAKE_ROOM" || return 1
    if ! ROOM=$(room_made "$T/home.room"); then
        WHY="P's place has no room"
        return 1
    fi
    ask "the lead's seat in it" "$T/home.seat" oa call scope.add_to_room --place "$COMPANY" \
        "$(fill "$M2_ROOM_ADD" ROOM "$ROOM" PERSON "$2")"
}
company() {
    need_a && need_pack notes && need_pack talk && need_b || return 1
    PA=$M1_PROGRAM DOOR_A=$T/a.keys/door PB=$TB/o DOOR_B=$TB/b.keys/door
    FA=$T SEAT_A=$T/a.seat SEAT_B=$TB/b.seat HARNESS=antigravity
    move_company_in P "$T/new" && carrier_make P || return 1
    PA=$T/observe kit P > "$FA/attach-P.antigravity.txt"
}
if ! company > /dev/null; then
    echo "the pair: $WHY" >&2
    exit 1
fi
printf '%s\n' "$A_VAULT"
read -r line
"#;

/// The link to the program in the lab's folder: `OBSERVE` passes every call on to it.
const LINK: &str = "oneiron";

/// Every host-side call of a turn, kept as it was made and passed on. While `hold` stands, a start that has opened its
/// turn does not return, so its harness is still to come.
const OBSERVE: &str = r#"#!/usr/bin/python3 -I
import json, os, pathlib, subprocess, sys, time
root = pathlib.Path(__file__).parent
names = ['DOOR', 'PLACE', 'ROOM', 'SESSION', 'HARNESS', 'MODEL']
with (root / 'calls').open('a') as calls:
    print(json.dumps([sys.argv[1:]] + [os.environ['ONEIRON_' + k] for k in names]), file=calls)
if sys.argv[-1] == 'start' and (root / 'hold').exists():
    code = subprocess.run([root / 'oneiron', *sys.argv[1:]]).returncode
    (root / 'held').touch()
    while (root / 'hold').exists():
        time.sleep(.02)
    sys.exit(code)
os.execv(root / 'oneiron', sys.argv)
"#;

/// The boxed print. It keeps what it was handed before anything else, then works through the box's one tool server. The
/// child it leaves will not end and holds the lock `alone`, so no lead can work while anything of another one is left. It
/// answers once `go` names it, with that server still open.
const PRINT: &str = r#"#!/usr/bin/python3 -I
import fcntl, json, os, pathlib, signal, subprocess, sys, time, traceback
P = pathlib.Path
sys.excepthook = lambda *error: P('error').write_text(''.join(traceback.format_exception(*error)))

def keep(file, /, **line):
    with open(file, 'a') as f:
        print(json.dumps(line), file=f)

keep('runs', argv=sys.argv[1:], brief=sys.stdin.read())
plan = json.loads(P('plan').read_text())
alone = open('alone', 'w')
fcntl.flock(alone, fcntl.LOCK_EX | fcntl.LOCK_NB)
server = json.loads(P('.agents/plugins/oneiron-vault/mcp_config.json').read_text())['mcpServers']['oneiron']
broker = subprocess.Popen([server['command'], *server['args']], env={**os.environ, **server['env']},
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)

def rpc(method, params):
    print(json.dumps(dict(jsonrpc='2.0', id=1, method=method, params=params)), file=broker.stdin, flush=True)
    return json.loads(broker.stdout.readline())['result']

def tool(name, args):
    answer = rpc('tools/call', dict(name=name, arguments=dict(args=args)))
    assert not answer.get('isError'), answer
    return json.loads(answer['content'][0]['text'])['output']

rpc('initialize', dict(protocolVersion='2025-06-18', capabilities={}, clientInfo=dict(name='print', version='1')))
room = tool('talk_read_room', dict(room=plan['room'], after=None, rows=2, order='NewestFirst'))
notes = [tool('notes_create', note)['note'] for note in plan['notes']]
if not os.fork():
    os.setsid()
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    while True:
        time.sleep(1)
keep('work', name=plan['name'], notes=notes, room=[turn['messages'][0]['text'] for turn in room['turns']])
while plan['name'] not in P('go').read_text().split():
    time.sleep(.02)
P('DECISION.md').write_text(plan['decision'])
print(json.dumps(dict(status='SUCCESS')))
"#;

fn write(path: &Path, text: &str, mode: u32) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn millis() -> u64 {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    now.unwrap().as_millis() as u64
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

/// The whole lines of a file that another process may be writing.
fn lines(file: &Path) -> Vec<Value> {
    let text = fs::read_to_string(file).unwrap_or_default();
    let whole = text.split_inclusive('\n').filter(|l| l.ends_with('\n'));
    whole.map(|l| serde_json::from_str(l).unwrap()).collect()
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

/// The lead's request and its next wake, as tools/m3/company_asks.sh and company_wake.sh write them.
fn request() -> Value {
    let words = "the ledger's next page";
    note(
        &format!("request fetch: {words}"),
        words,
        json!(["request", "request-fetch"]),
    )
}

fn wake(at: u64, entry: &str, order: &str) -> Value {
    note(
        &format!("wake not before {at}"),
        &format!("the next wake's reason: {order}"),
        json!(["wake", format!("wake-entry:{entry}")]),
    )
}

struct Lab {
    root: TempDir,
    pair: Child,
    clock: Option<Child>,
    vault: String,
    place: Value,
    conversation: String,
    ended: usize,
}

impl Drop for Lab {
    fn drop(&mut self) {
        if let Some(mut clock) = self.clock.take() {
            let _ = clock.kill();
            eprintln!("the clock was killed: {:?}", clock.wait_with_output());
        }
        if thread::panicking() {
            eprintln!("{}", fs::read_to_string(self.journal()).unwrap_or_default());
        }
        drop(self.pair.stdin.take());
        let _ = self.pair.wait();
    }
}

/// The pair, the company on it and the clock's profile.
impl Lab {
    fn new() -> Self {
        // Every socket's path must fit sockaddr_un, whatever TMPDIR the test runner has.
        let root = tempfile::Builder::new()
            .prefix("company-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")
            .unwrap();
        let dir = root.path();
        for folder in ["owner", "home", "new"] {
            fs::create_dir(dir.join(folder)).unwrap();
            fs::set_permissions(dir.join(folder), fs::Permissions::from_mode(0o700)).unwrap();
        }
        let program = program();
        std::os::unix::fs::symlink(&program, dir.join(LINK)).unwrap();
        write(&dir.join("observe"), OBSERVE, 0o700);
        write(&dir.join("print"), PRINT, 0o700);
        let mut pair = Command::new("/bin/bash")
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .args(["-c", PAIR])
            .env_clear()
            .env("M1_PROGRAM", &program)
            .env("M1_CONFIG", "/dev/null")
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", dir.join("owner"))
            .env("T", dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut vault = String::new();
        BufReader::new(pair.stdout.take().unwrap())
            .read_line(&mut vault)
            .unwrap();
        let mut lab = Self {
            root,
            pair,
            clock: None,
            vault: vault.trim().into(),
            place: Value::Null,
            conversation: format!("conversation-{}", door::fresh_name()),
            ended: 0,
        };
        assert!(!lab.vault.is_empty(), "the pair did not start");
        lab.place = serde_json::from_str(&lab.made("lead", "place")).unwrap();
        lab.profile();
        fs::write(lab.path("new/go"), "").unwrap();
        lab.limits(50);
        lab
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    /// What the tools' record of P's lead or carrier says.
    fn made(&self, role: &str, field: &str) -> String {
        let record = fs::read_to_string(self.path(&format!("{role}-P.made"))).unwrap();
        let field = format!("{field}=");
        let mut lines = record.lines();
        lines
            .find_map(|line| line.strip_prefix(&field))
            .unwrap()
            .into()
    }

    fn room(&self) -> String {
        self.made("lead", "room")
    }

    fn profile(&self) {
        let entries = json!([
            {"name":"usual", "when":"ordinary work", "args":["--model", "local-one"]},
            {"name":"plan", "when":"planning", "args":["--model", "local-two"]}]);
        let profile = json!({"vault":self.vault, "place":self.place, "room":self.room(),
            "lead":self.made("lead", "person"), "carrier":self.made("carrier", "person"),
            "seats":self.path("a.seat"), "lead_key":self.path("lead-P"), "carrier_key":self.path("carrier-P"),
            "new":self.path("new"), "program":self.path("observe"), "harness":self.path("print"),
            "harness_protocol":"antigravity", "resume":self.conversation, "entries":entries});
        write(&self.path("profile"), &profile.to_string(), 0o600);
    }
}

/// What the people do.
impl Lab {
    fn told(&self, verb: &str, args: Value, seat: Option<&str>) -> Value {
        let params = json!({"verb":verb, "place":self.place, "args":args});
        let mut reply = match seat {
            None => door::ask(&self.path("a.keys/door"), "call", &params).unwrap(),
            Some(seat) => {
                let key = OwnKey::open(&self.path(seat)).unwrap();
                let seats = self.path("a.seat");
                door::call_as(&seats, &key, &params.to_string()).unwrap().0
            }
        };
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].take()
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        self.told(verb, args, None)
    }

    fn limits(&self, per_hour: usize) {
        let limits =
            json!({"gap_s":{"Int":1}, "per_hour":{"Int":per_hour}, "deadline_s":{"Int":120}});
        let value = json!({"Map":{(text(&self.place["world"])):{"Map":limits}}});
        self.owner(
            "setting.set",
            json!({"key":"talk.wake.clock", "place":"Vault", "value":value}),
        );
    }

    fn control(&self, title: &str) {
        self.owner("notes.create", note(title, title, json!(["wake-pause"])));
    }

    fn post(&self, seat: Option<&str>, verb: &str, head: Value, to: Value, words: &str) {
        let placing = json!({"room":self.room(), "thread":null, "head":head, "answers":null, "addressed":to,
            "once_for":null, "continues":null, "regenerates":null, "started_session":null});
        let parts = json!([{"text":words, "quote":null}]);
        self.told(
            verb,
            json!({"placing":placing, "parts":parts, "end":"Complete"}),
            seat,
        );
    }

    /// The Owner answers the lead's newest request, as tools/m3/company_asks.sh writes his answer.
    fn say(&self, words: &str) {
        let work = lines(&self.path("new/work")).pop().unwrap();
        let words = format!(
            "answer to request {} (fetch): page\n\n{words}",
            text(&work["notes"][0])
        );
        let head = self.owner("talk.read.room", self.page())["head"].take();
        let lead = json!([{"Person":self.made("lead", "person")}]);
        self.post(None, "talk.turn.post", head, lead, &words);
    }

    fn page(&self) -> Value {
        json!({"room":self.room(), "after":null, "rows":64})
    }

    /// What the harness does at its next run.
    fn plan(&self, name: &str, notes: &[Value]) {
        let plan = json!({"name":name, "room":self.room(), "notes":notes, "decision":said(name)});
        fs::write(self.path("new/plan"), plan.to_string()).unwrap();
    }

    fn go(&self, name: &str) {
        let go = self.path("new/go");
        let names = fs::read_to_string(&go).unwrap();
        fs::write(go, format!("{names}{name}\n")).unwrap();
    }
}

/// The decision of the turn of that name.
fn said(name: &str) -> String {
    format!("The {name} turn is done.")
}

/// What can be seen from outside the clock.
impl Lab {
    fn command(&self) -> Command {
        let mut clock = Command::new(self.path(LINK));
        clock
            .env_clear()
            .env("HOME", self.path("home"))
            .args(["host", "clock"])
            .arg(self.path("profile"))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        clock
    }

    fn start(&mut self) {
        assert!(self.clock.is_none());
        self.clock = Some(self.command().spawn().unwrap());
    }

    fn stop(&mut self) {
        let clock = self.clock.take().unwrap();
        let sent = Command::new("kill")
            .args(["-TERM", &clock.id().to_string()])
            .status();
        assert!(sent.unwrap().success());
        let out = clock.wait_with_output().unwrap();
        assert!(out.status.success(), "{out:?}");
        assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{out:?}");
    }

    fn until(&mut self, what: &str, ready: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        while !ready(self) {
            let clock = self.clock.as_mut().map(|clock| clock.try_wait().unwrap());
            let late = clock.flatten().is_some() || start.elapsed() > LIMIT;
            let error = fs::read_to_string(self.path("new/error")).unwrap_or_default();
            assert!(
                !late && error.is_empty(),
                "{what}: {error} {:#?}",
                self.events().last()
            );
            thread::sleep(POLL);
        }
    }

    fn journal(&self) -> PathBuf {
        let clock = self.path("home/.oneiron/clock").join(&self.vault);
        let world = self.place["world"].as_str().unwrap_or_default();
        clock.join(world).join("events.jsonl")
    }

    fn events(&self) -> Vec<Value> {
        lines(&self.journal())
    }

    fn of_kind(&self, kind: &str) -> Vec<Value> {
        let mut events = self.events();
        events.retain(|e| e["kind"] == kind);
        events
    }

    fn refused(&self, rule: &str) -> bool {
        self.of_kind("refused").iter().any(|e| e["rule"] == rule)
    }

    fn runs(&self) -> Vec<Value> {
        lines(&self.path("new/runs"))
    }

    fn takes(&self) -> Value {
        let args = json!({"room":self.room(), "lead":self.made("lead", "person"), "page":64});
        self.owner("talk.wake.read", args)["takes"].take()
    }

    fn turns(&self) -> Vec<Value> {
        let mut page = self.owner("talk.read.room", self.page());
        assert!(page["next_after"].is_null());
        serde_json::from_value(page["turns"].take()).unwrap()
    }

    /// The host's processes with all of these words in their command line. The host sees every namespace of a turn.
    fn alive(&self, words: &[&str]) -> usize {
        let ours = |process: fs::DirEntry| {
            let line = fs::read(process.path().join("cmdline")).unwrap_or_default();
            let line = String::from_utf8_lossy(&line);
            words.iter().all(|word| line.contains(word))
        };
        let processes = fs::read_dir("/proc").unwrap().flatten();
        processes.map(ours).filter(|ours| *ours).count()
    }

    fn brokers(&self) -> usize {
        self.alive(&[self.path("lead-P").to_str().unwrap(), "mcp"])
    }

    /// Nothing of a turn is on the host: no box, no hook, no broker, and no process of the clock beside itself.
    fn nothing_left(&self) {
        assert_eq!(self.alive(&[&self.conversation]), 0);
        assert_eq!(self.alive(&[self.path("lead-P").to_str().unwrap()]), 0);
        assert_eq!(self.alive(&[self.path("profile").to_str().unwrap()]), 1);
    }

    /// The harness of that name has done its work and waits, its broker still open.
    fn working(&mut self, name: &str) -> Value {
        let work = |lab: &Self| lines(&lab.path("new/work")).pop();
        self.until(name, |lab| work(lab).is_some_and(|w| w["name"] == name));
        assert_eq!(self.brokers(), 1);
        work(self).unwrap()
    }

    /// The scratch folder of a session's print, and the live mark for which a later start would end its turn.
    fn remains(&self, session: &Value) -> [bool; 2] {
        let session = text(session);
        let hash = core_base::fingerprint::file_hash(session.as_bytes());
        let scratch = format!("print-{}", core_base::hex::encode(&hash));
        let mark = hook::still_open(&self.path("lead-P"), session);
        [Path::new("/tmp").join(scratch).exists(), mark]
    }

    fn attempt(&self, session: &Value) -> Vec<Value> {
        let mut attempt = self.events();
        attempt.retain(|e| &e["session"] == session);
        attempt
    }

    /// The ends of all that was taken. A clock whose read has grown too old to take on ends that attempt as `no-take`
    /// and asks again (clock/mod.rs, `take_with`); `records` proves that such a one took and ran nothing.
    fn ends(&self) -> Vec<Value> {
        let mut ends = self.of_kind("end");
        ends.retain(|end| end["outcome"] != NO_TAKE);
        ends
    }

    /// The next attempt to end, as the journal has it, with nothing of it remaining.
    fn ended(&mut self, outcome: &str) -> Vec<Value> {
        let n = self.ended;
        self.until(outcome, |lab| lab.ends().len() > n);
        self.ended += 1;
        let end = self.ends().swap_remove(n);
        assert_eq!(end["outcome"], outcome, "{end}");
        assert_eq!(self.remains(&end["session"]), [false; 2]);
        let attempt = self.attempt(&end["session"]);
        assert_eq!(kinds(&attempt), ["intent", "won", "start", "end"]);
        attempt
    }

    /// The one turn an attempt has in the room: the lead's own, opened under its session with the literal order.
    fn turn(&self, attempt: &[Value]) -> Value {
        let named = format!("\n{}{}\n", hook::SESSION, text(&attempt[0]["session"]));
        let mut turns = self.turns();
        turns.retain(|turn| text(&turn["messages"][0]["text"]).contains(&named));
        assert_eq!(turns.len(), 1, "one opening a turn: {turns:?}");
        assert_eq!(turns[0]["row"]["author"], self.made("lead", "person"));
        let opening = text(&turns[0]["messages"][0]["text"]);
        let asked = format!("\nasked: {}", text(&attempt[2]["reason"]));
        assert!(
            opening.starts_with(hook::OPENED) && opening.ends_with(&asked),
            "{opening}"
        );
        turns.remove(0)
    }

    /// The opening stands as it was, and nobody ended it in the lead's name.
    fn unanswered(&self, attempt: &[Value]) {
        let turn = self.turn(attempt);
        assert_eq!(turn["end"], "Incomplete");
        assert_eq!(turn["messages"].as_array().unwrap().len(), 1);
        assert_eq!(attempt[3]["turn"], Value::Null);
    }

    /// The newest run is this start's: the entry's model, the lead's own conversation, and at the end of what the
    /// harness reads the choices and the literal order.
    fn run_of(&self, start: &Value, entry: &str, model: &str, end: &str) -> String {
        assert_eq!(
            (&start["entry"], &start["model"]),
            (&json!(entry), &json!(model))
        );
        let run = self.runs().pop().unwrap();
        assert_eq!(
            run["argv"],
            json!(["-p", model, "--resume", self.conversation])
        );
        let brief = text(&run["brief"]);
        assert!(brief.ends_with(&format!("\n{end}")), "{brief}");
        assert!(!self.path("new/ordered").exists());
        brief.into()
    }

    /// The attempt's calls on the host, in order, each of them the lead's, at its own door, place, room and model.
    fn called(&self, attempt: &[Value], calls: &[&[&str]]) {
        let start = &attempt[2];
        let mut made = lines(&self.path("calls"));
        made.retain(|call| call[4] == start["session"]);
        let call = |verb: &&[&str]| {
            let mut argv = vec![json!("--as"), json!(self.path("lead-P"))];
            argv.extend(verb.iter().map(|word| json!(word)));
            json!([
                argv,
                self.path("a.seat"),
                self.made("lead", "place"),
                self.room(),
                start["session"],
                "antigravity",
                start["model"]
            ])
        };
        assert_eq!(made, calls.iter().map(call).collect::<Vec<_>>());
    }
}

const START: &[&str] = &["hook", "start"];
const MCP: &[&str] = &[
    "mcp",
    "--tools",
    "notes,memory.read_document_at,memory.edit_document,talk.read.room,people.read",
];
const END: &[&str] = &["hook", "end"];

/// The opening shows these words of the Owner whole, once each and in the order he spoke, and no others of his: first of
/// all among his words, and again among the answers, for each of them answers the lead.
fn shown(brief: &str, words: &[&str]) {
    let quoted = |words: &str| -> String { words.lines().map(|l| format!("\n  | {l}")).collect() };
    let (before, his) = brief
        .split_once("Owner's words since your last turn:")
        .unwrap_or((brief, ""));
    let (his, answers) = his
        .split_once("the answers to your asks and requests (")
        .unwrap_or((his, ""));
    for (block, words) in [(before, &[][..]), (his, words), (answers, words)] {
        let at: Vec<_> = WORDS.iter().map(|said| block.find(&quoted(said))).collect();
        let want: Vec<_> = WORDS.iter().map(|said| words.contains(said)).collect();
        assert_eq!(
            at.iter().map(Option::is_some).collect::<Vec<_>>(),
            want,
            "{brief}"
        );
        assert!(at.iter().flatten().is_sorted());
        for said in words {
            assert_eq!(block.matches(&quoted(said)).count(), 1, "{brief}");
        }
    }
}

/// The parts of the demonstration, in the order one journal has them.
impl Lab {
    /// A pair on both machines: the opening that the attempt's own end completed, with the order and the decision.
    fn answered(&self, attempt: &[Value], name: &str, note: &Value) {
        let end = &attempt[3];
        assert_eq!((&end["code"], &end["signal"]), (&json!(0), &Value::Null));
        assert_eq!(self.turn(attempt)["turn"], end["turn"]);
        self.called(attempt, &[START, MCP, END]);
        let part = |words: &Value| json!([{"kind":"text", "payload":words}]);
        let pair = json!([{"role":"external", "parts":part(&attempt[2]["reason"])},
            {"role":"lead", "parts":part(&json!(said(name)))}]);
        let key = OwnKey::open(&self.path("b/lead-P")).unwrap();
        let peer = |verb: &str, args: Value| {
            let params = json!({"verb":verb, "place":self.place, "args":args}).to_string();
            let seats = self.path("b/b.seat");
            door::call_as(&seats, &key, &params).unwrap().0["result"]["output"].take()
        };
        let start = Instant::now();
        loop {
            let kept = peer(
                "talk.read.turn",
                json!({"room":self.room(), "turn":end["turn"]}),
            );
            let view = peer("notes.brief.view", json!({"note":note}));
            if kept["turn"]["end"] == "Complete" && view["text"].is_string() {
                assert_eq!(kept["exchange"], pair);
                assert_eq!(kept["turn"]["row"]["author"], self.made("lead", "person"));
                assert_eq!(view["note"]["writer"], self.made("lead", "person"));
                return;
            }
            assert!(start.elapsed() < LIMIT, "the peer: {kept}, {view}");
            thread::sleep(POLL);
        }
    }

    /// A fresh clock has nothing to do: for two ticks it takes, runs, writes and says nothing.
    fn a_quiet_restart(&mut self) {
        let seen = |lab: &Self| (lab.takes(), lab.runs(), lab.events(), lab.turns());
        let before = seen(self);
        self.stop();
        self.start();
        thread::sleep(TWO_TICKS);
        assert_eq!(seen(self), before);
    }

    fn a_timed_wake_and_words_during_it(&mut self) {
        self.control("resumed");
        let at = millis() / 1000 + 10;
        self.told("notes.create", wake(at, "plan", ORDER), Some("lead-P"));
        self.plan("first", &[request()]);
        self.start();
        let work = self.working("first");
        assert!(self.of_kind("intent")[0]["wall_ms"].as_u64().unwrap() >= at * 1000);
        let second = self.command().output().unwrap();
        assert_eq!(second.stderr, b"clock.busy\n");
        self.say(WORDS[0]);
        self.until("the busy clock", |lab| lab.refused("busy"));
        assert_eq!((self.runs().len(), self.of_kind("won").len()), (1, 1));
        let order = format!("{MENU}\nthe wake the lead set: {ORDER}");
        let brief = self.run_of(&self.of_kind("start")[0], "plan", "local-two", &order);
        shown(&brief, &[]);
        self.plan("second", &[request()]);
        self.go("first");
        let first = self.ended("complete");
        self.answered(&first, "first", &work["notes"][0]);
    }

    fn a_stop_with_a_live_broker(&mut self) {
        self.working("second");
        let answer = format!("{MENU}\n{ANSWER}");
        let start = self.of_kind("start").pop().unwrap();
        shown(
            &self.run_of(&start, "usual", "local-one", &answer),
            &WORDS[..1],
        );
        self.say(WORDS[1]);
        assert_eq!(self.brokers(), 1);
        self.control("paused");
        let paused = millis();
        let stopped = self.ended("stopped");
        self.nothing_left();
        let gone =
            [&stopped[2]["wall_ms"], &stopped[3]["elapsed_ms"]].map(|ms| ms.as_u64().unwrap());
        assert!(gone.iter().sum::<u64>() <= paused + ONE_TICK_STOP_MS);
        self.unanswered(&stopped);
        self.called(&stopped, &[START, MCP]);
        self.a_quiet_restart();

        // Neither turn's words were answered, so the next opening has both. The lead sets its own next wake there.
        self.plan("third", &[request(), wake(1, "retired", NEXT)]);
        self.control("resumed");
        let work = self.working("third");
        let start = self.of_kind("start").pop().unwrap();
        shown(
            &self.run_of(&start, "usual", "local-one", &answer),
            &WORDS[..2],
        );
        self.plan("fourth", &[request()]);
        self.go("third");
        let third = self.ended("complete");
        self.answered(&third, "third", &work["notes"][1]);
    }

    fn the_leads_own_next_wake(&mut self) {
        let work = self.working("fourth");
        let start = self.of_kind("start").pop().unwrap();
        assert_eq!(start["requested"], "retired");
        assert_eq!(start["default_reason"], "entry-not-listed");
        let order = format!("{MENU}\n{NOTICE}\nthe wake the lead set: {NEXT}");
        shown(&self.run_of(&start, "usual", "local-one", &order), &[]);
        self.go("fourth");
        let fourth = self.ended("complete");
        self.nothing_left();
        self.answered(&fourth, "fourth", &work["notes"][0]);
    }

    /// The stop comes when the turn is open and its harness is still to start. The gate then refuses the start.
    fn a_stop_before_the_harness(&mut self) {
        let runs = self.runs().len();
        fs::write(self.path("hold"), "").unwrap();
        self.say(WORDS[2]);
        self.until("the opening", |lab| lab.path("held").exists());
        self.control("paused");
        fs::remove_file(self.path("hold")).unwrap();
        let stopped = self.ended("stopped");
        self.nothing_left();
        self.unanswered(&stopped);
        self.called(&stopped, &[START]);
        assert_eq!(self.runs().len(), runs);
        self.a_quiet_restart();
    }

    /// The hour is full, so C's news waits, untaken, until the Owner makes room. The lead is told what held it.
    fn a_full_hour_and_a_jobs_end(&mut self) {
        let (takes, runs) = (self.takes(), self.runs().len());
        self.limits(self.of_kind("start").len());
        self.plan("fifth", &[request()]);
        self.control("resumed");
        let nobody = json!([]);
        self.post(
            Some("carrier-P"),
            "talk.turn.job_end",
            Value::Null,
            nobody,
            NEWS,
        );
        self.until("the full hour", |lab| lab.refused("cap"));
        assert_eq!((self.takes(), self.runs().len()), (takes, runs));
        let due = self.of_kind("refused").pop().unwrap()["due_token"].take();
        let last = self.of_kind("start").pop().unwrap()["wall_ms"].take();
        let held = format!("Carrying held: cap ({}/{last})", text(&due));
        self.limits(50);
        let work = self.working("fifth");
        assert_eq!(work["room"][1], NEWS);
        let order = format!("{MENU}\n{held}\na job's end in the room");
        let start = self.of_kind("start").pop().unwrap();
        shown(
            &self.run_of(&start, "usual", "local-one", &order),
            &WORDS[2..],
        );
        self.go("fifth");
        let fifth = self.ended("complete");
        self.answered(&fifth, "fifth", &work["notes"][0]);
    }

    /// The clock itself is killed in a turn. The next one says that it does not know, and runs nothing again.
    fn a_killed_clock(&mut self) {
        self.plan("sixth", &[request()]);
        self.say("One more thing.");
        self.working("sixth");
        let mut clock = self.clock.take().unwrap();
        clock.kill().unwrap();
        clock.wait().unwrap();
        self.until("the guard's own end", |lab| {
            lab.alive(&[lab.path("profile").to_str().unwrap()]) == 0
        });
        let session = self.of_kind("start").pop().unwrap()["session"].take();
        assert_eq!(self.remains(&session), [true; 2]);
        self.start();
        self.until("what remains", |lab| lab.remains(&session) == [false; 2]);
        let unknown = self.ended("unknown");
        self.unanswered(&unknown);
        self.called(&unknown, &[START, MCP]);
        self.a_quiet_restart();
        self.nothing_left();
        self.stop();
    }

    /// One journal of C's, one lead at a time in it, and one take of C's in the vault for each win. C speaks in the room
    /// by its job's end alone.
    fn records(&self) {
        let (lead, carrier) = (self.made("lead", "person"), self.made("carrier", "person"));
        let mut live = None;
        let mut sessions = BTreeSet::from([self.conversation.clone()]);
        for event in self.events() {
            assert_eq!(event["vault"], self.vault);
            assert_eq!(event["world"], self.place["world"]);
            assert_eq!(event["room"], self.room());
            assert_eq!(
                (&event["lead"], &event["carrier"]),
                (&json!(lead), &json!(carrier))
            );
            match text(&event["kind"]) {
                "start" => {
                    assert_eq!(live.replace(event["session"].clone()), None);
                    assert!(sessions.insert(text(&event["session"]).into()));
                }
                "end" if event["outcome"] == NO_TAKE => {
                    let attempt = self.attempt(&event["session"]);
                    assert_eq!(kinds(&attempt), ["intent", "end"]);
                }
                "end" => assert_eq!(live.take(), Some(event["session"].clone())),
                _ => {}
            }
        }
        assert_eq!(live, None);
        let acts = json!({"from":0, "to":u64::MAX, "actor":{"kind":"Person", "id":carrier}, "acts_only":true,
            "order":"oldest", "size":64});
        let acts = self.owner("vault.receipts", acts);
        assert!(acts["next"].is_null());
        let mut takes = acts["receipts"].as_array().unwrap().clone();
        takes.retain(|act| act["verb"] == "talk.wake.take");
        let wins = self.of_kind("won");
        let named = |rows: &[Value]| {
            rows.iter()
                .map(|r| r["receipt"].clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(named(&takes), named(&wins));
        assert_eq!(self.takes(), wins.len());
        let mut turns = self.turns();
        turns.retain(|turn| turn["row"]["author"] == carrier);
        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0]["row"]["mark"], "JobEnd");
    }
}

#[test]
fn company_clock() {
    let mut lab = Lab::new();
    lab.a_timed_wake_and_words_during_it();
    lab.a_stop_with_a_live_broker();
    lab.the_leads_own_next_wake();
    lab.a_stop_before_the_harness();
    lab.a_full_hour_and_a_jobs_end();
    lab.a_killed_clock();
    lab.records();
}
