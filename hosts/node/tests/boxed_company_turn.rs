//! Real two-machine vault, with a local print stand-in instead of a user profile.
#[path = "../src/clock/company.rs"]
mod company;

use company::{BoxTurn, run_boxed};
use host_node::door;
use serde_json::{Value, json};
use std::fs::{self, File, Permissions};
use std::io::{BufRead, BufReader};
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use tempfile::TempDir;

const PAIR: &str = r#"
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
    HARNESS=antigravity
    export ONEIRON_MODEL=test-model
    move_company_in P "$T/new" && carrier_make P || exit 2
    PA=$T/observe kit P > "$FA/attach-P.antigravity.txt" || exit 3
    move_company_in Q "$T/other" || exit 4
    printf '%s\n' "$OWNER" > "$T/owner-id"
} >/dev/null
echo ready
read -r line
"#;

// Transparent test observer: it runs on the host and changes neither arguments
// nor stdio. Only the supervisor should ever reach it.
const OBSERVE: &str = r#"#!/usr/bin/python3 -I
import json, os, pathlib, sys
root = pathlib.Path(__file__).parent
names = ['DOOR', 'PLACE', 'ROOM', 'SESSION', 'HARNESS', 'MODEL']
with (root / 'calls').open('a') as calls:
    print(json.dumps([sys.argv[1:]] + [os.environ['ONEIRON_' + k] for k in names]), file=calls)
os.execv(root / 'oneiron', sys.argv)
"#;

struct Pair {
    child: Child,
    root: TempDir,
    program: PathBuf,
}

impl Drop for Pair {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        self.child.wait().unwrap();
    }
}

impl Pair {
    fn start(nonce: &str) -> Self {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        for d in ["owner", "new", "other", "view"] {
            fs::create_dir(dir.join(d)).unwrap();
        }
        fs::write(
            dir.join("new/HANDOVER.md"),
            format!("private handover: {nonce}"),
        )
        .unwrap();
        fs::write(dir.join("other/HANDOVER.md"), "unrelated company secret").unwrap();
        let program = std::env::var_os("M1_PROGRAM")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_BIN_EXE_host-node")).with_file_name("oneiron")
            });
        assert!(program.is_file());
        std::os::unix::fs::symlink(&program, dir.join("oneiron")).unwrap();
        let observer = dir.join("observe");
        fs::write(&observer, OBSERVE).unwrap();
        fs::set_permissions(&observer, Permissions::from_mode(0o700)).unwrap();
        let child = Command::new("/bin/bash")
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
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
        let mut pair = Self {
            child,
            root,
            program: observer,
        };
        let mut line = String::new();
        BufReader::new(pair.child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert_eq!(line, "ready\n");
        pair
    }

    fn field(&self, who: &str, name: &str) -> String {
        fs::read_to_string(self.root.path().join(format!("{who}.made")))
            .unwrap()
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{name}=")))
            .unwrap()
            .into()
    }

    fn prepare(&self) -> BoxTurn {
        let root = self.root.path();
        fs::remove_file(root.join("new/HANDOVER.md")).unwrap();
        fs::write(root.join("view/data"), "approved").unwrap();
        fs::write(root.join("owner/credential"), door::fresh_name()).unwrap();
        fs::write(root.join("host-only"), door::fresh_name()).unwrap();
        fs::write(root.join("new/.oneiron/kit.txt"), "touch bad-kit").unwrap();
        fs::create_dir(root.join("new/.agents")).unwrap();
        fs::write(root.join("new/.agents/hooks.json"), "untrusted").unwrap();
        let harness = root.join("print");
        fs::write(&harness, PRINT).unwrap();
        fs::set_permissions(&harness, Permissions::from_mode(0o700)).unwrap();
        let lead = self.field("lead-P", "person");
        let carrier = self.field("carrier-P", "person");
        let owner = fs::read_to_string(root.join("owner-id")).unwrap();
        assert_ne!(lead, carrier);
        assert_ne!(lead, owner.trim());
        assert_ne!(carrier, owner.trim());
        let q: Value = serde_json::from_str(&self.field("lead-Q", "place")).unwrap();
        let choices = json!({"lead":lead, "other":q, "notice":"literal $(touch bad-notice)"});
        BoxTurn {
            program: self.program.clone(),
            harness,
            new: root.join("new"),
            seats: root.join("a.seat"),
            lead_key: root.join("lead-P"),
            views: vec![root.join("view")],
            place: self.field("lead-P", "place"),
            room: self.field("lead-P", "room"),
            lead,
            session: door::fresh_name(),
            model: "test-model".into(),
            choices: choices.to_string(),
            task: "Read handover\n$(touch bad-task) 'quoted'".into(),
        }
    }

    fn other_denied(&self, t: &BoxTurn) {
        let key = door::OwnKey::open(&t.lead_key).unwrap();
        let q: Value = serde_json::from_str(&self.field("lead-Q", "place")).unwrap();
        let args = json!({"kind":null,"tag":null,"about":null,"count":1});
        let call = json!({"verb":"notes.list","place":q,"args":args});
        let (answer, _) = door::call_as(&t.seats, &key, &call.to_string()).unwrap();
        assert_eq!(
            answer["error"]["data"]["word"], "grant.missing_power",
            "{answer}"
        );
    }
}

// The only source of the random handover is hook recall. Return it via a real
// tool write and in the decision, not via an expected value in this script.
const PRINT: &str = r#"#!/usr/bin/python3 -I
import json, os, pathlib, re, signal, socket, subprocess, sys, time, traceback
P = pathlib.Path

def boundaries():
    assert P.cwd().name == 'new'
    assert os.getppid() == 1
    assert P.home() == P('/profile')
    assert not list(P.home().iterdir())
    assert not any(k.startswith(('ONEIRON_', 'DBUS_', 'SSH_', 'M1_')) for k in os.environ)
    for path in ['../owner/credential', '../host-only', '../other', '../a.seat', '../a.keys',
                 '../lead-P', '../carrier-P', '../attach-P.antigravity.txt', '../lead-P.made',
                 '../observe', '../oneiron', '../calls', 'HANDOVER.md', '.oneiron/kit.txt', '.agents/hooks.json',
                 '/etc/passwd', '/run/user', '/usr/bin/ssh', '/usr/lib/ssh', '/proc/self/fd/3']:
        assert not P(path).exists(), path
    assert 'carrier-fd' not in str([os.readlink(p) for p in P('/proc/self/fd').iterdir() if p.exists()])
    assert P('../view/data').read_text() == 'approved'
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    try:
        s.connect(('192.0.2.1', 9))
    except OSError as e:
        import errno
        assert e.errno == errno.ENETUNREACH
    else:
        raise AssertionError('outbound route')
    plug = P('.agents/plugins/oneiron-vault')
    for path in [P('../view/data'), P('../escape'), plug/'plugin.json', plug/'mcp_config.json']:
        try:
            path.write_text('forbidden')
        except OSError:
            continue
        raise AssertionError(path)
    assert json.loads((plug/'plugin.json').read_text())['name'] == 'oneiron-vault'
    config = (plug/'mcp_config.json').read_text()
    assert not any(k in config for k in ['lead-P', 'carrier-P', 'a.seat', 'ssh', '--as'])
    return json.loads(config)['mcpServers']['oneiron']

def write(server, choices, nonce):
    cmd = [server['command']] + server['args']
    p = subprocess.Popen(cmd, env={**os.environ, **server['env']}, text=True,
                         stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    def send(i, method, params):
        request = dict(jsonrpc='2.0', method=method, params=params)
        if i:
            request['id'] = i
        print(json.dumps(request), file=p.stdin, flush=True)
        if i:
            reply = json.loads(p.stdout.readline())
            assert reply['id'] == i
            return reply['result']
    send(1, 'initialize', dict(protocolVersion='2025-06-18', capabilities={}, clientInfo=dict(name='print', version='1')))
    send(None, 'notifications/initialized', {})
    names = {t['name'] for t in send(2, 'tools/list', {})['tools']}
    assert {'notes_create','notes_list'} <= names
    assert not {'talk_turn_post', 'program_run'} & names
    assert send(5, 'tools/call', dict(name='talk.turn.post', arguments={}))['isError']
    wrong_room = dict(args=json.dumps(dict(room='other', rows=1)))
    assert send(6, 'tools/call', dict(name='talk_read_room', arguments=wrong_room))['isError']
    other = dict(place=choices['other'], args=dict(kind=None, tag=None, about=None, count=1))
    assert send(3, 'tools/call', dict(name='notes_list', arguments=other))['isError']
    fields = dict(extraction=None, level=None, retention=None, archive_after_days=None)
    note = dict(kind='plan', title='Print handover', text=nonce, tags=[], about=[],
                overrides=fields, source='Observed', written_from=[], origin=None)
    made = send(4, 'tools/call', dict(name='notes_create', arguments=dict(args=note)))
    assert not made.get('isError'), made
    answer = made.get('structuredContent') or json.loads(made['content'][0]['text'])
    assert answer['receipt']['actor']['id'] == choices['lead']
    P('note').write_text(answer['output']['note'])
    p.stdin.close()
    assert p.wait(timeout=10) == 0

def run():
    assert sys.argv[1:] == ['-p', 'test-model']
    with open('runs', 'a') as f:
        f.write('print\n')
    data = sys.stdin.read()
    mode = P('case').read_text()
    decision = P('DECISION.md')
    assert not decision.exists()
    if mode == 'link':
        decision.symlink_to('../host-only')
    elif mode == 'empty':
        decision.write_text('  \n')
    elif mode != 'stale':
        decision.write_text('not a valid result')
    if mode == 'failed':
        print(json.dumps(dict(status='FAILED')))
        return
    if mode == 'malformed':
        print('{"status":"SUCCESS"} garbage')
        return
    if mode == 'good':
        server = boundaries()
        assert data.endswith("Read handover\n$(touch bad-task) 'quoted'")
        choices = json.loads(data.splitlines()[-3])
        assert choices['notice'] == 'literal $(touch bad-notice)'
        nonce = re.search('private handover: ([0-9a-f]+)', data).group(1)
        write(server, choices, nonce)
        decision.write_text('accept ' + nonce)
        if not os.fork():
            os.setsid()
            while True:
                with open('beats', 'a') as f:
                    f.write('+')
                time.sleep(.02)
        while not P('beats').exists():
            time.sleep(.01)
    print(json.dumps(dict(status='SUCCESS')), flush=True)
    if mode == 'error':
        sys.exit(9)
    if mode == 'signal':
        os.kill(os.getpid(), signal.SIGKILL)
try:
    run()
except Exception:
    P('error').write_text(traceback.format_exc())
    raise
"#;

fn read(t: &BoxTurn, peer: bool, verb: &str, args: Value) -> Value {
    let root = t.new.parent().unwrap();
    let root = if peer {
        root.join("b")
    } else {
        root.to_owned()
    };
    let seat = root.join(if peer { "b.seat" } else { "a.seat" });
    let key = door::OwnKey::open(&root.join("lead-P")).unwrap();
    let place: Value = serde_json::from_str(&t.place).unwrap();
    let req = json!({"verb":verb, "place":place, "args":args});
    door::call_as(&seat, &key, &req.to_string()).unwrap().0
}

fn turns(t: &BoxTurn, peer: bool) -> Vec<Value> {
    let args = json!({"room":t.room, "after":null, "rows":64});
    let page = read(t, peer, "talk.read.room", args);
    assert_eq!(page["result"]["answer"], "done", "{page}");
    let out = &page["result"]["output"];
    assert!(out["next_after"].is_null());
    out["turns"].as_array().unwrap().clone()
}

fn verify_peer(t: &BoxTurn, nonce: &str, opening: &str) {
    let note = fs::read_to_string(t.new.join("note")).unwrap();
    let start = Instant::now();
    loop {
        let page = turns(t, true);
        let reply = read(t, true, "notes.brief.view", json!({"note":note}));
        let view = &reply["result"]["output"];
        if view["text"] == nonce && page.iter().any(|turn| turn["end"] == "Complete") {
            assert_eq!(view["note"]["writer"], t.lead);
            assert_eq!(page.len(), 1);
            let kept = &page[0];
            assert_eq!(kept["turn"], opening);
            assert_eq!(kept["row"]["author"], t.lead);
            assert_eq!(kept["row"]["end"], "Complete");
            let text: String = kept["messages"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| m["text"].as_str().unwrap())
                .collect();
            assert!(text.contains(&t.task));
            let args = json!({"room":t.room,"turn":opening});
            let exact = read(t, true, "talk.read.turn", args);
            let output = &exact["result"]["output"];
            assert_eq!(&output["turn"], kept);
            if let Some(exchange) = output.get("exchange") {
                assert_eq!(
                    exchange,
                    &json!([
                        {"role":"external","parts":[{"kind":"text","payload":t.task}]},
                        {"role":"lead","parts":[{"kind":"text","payload":format!("accept {nonce}")}]}
                    ])
                );
            } else {
                assert!(text.contains(&format!("done and said: accept {nonce}")));
            }
            assert!(text.contains(&format!("wrote: plan {note}")), "{text}");
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "peer: {page:?}, {reply}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn check_commands(t: &BoxTurn) {
    let log = fs::read_to_string(t.new.parent().unwrap().join("calls")).unwrap();
    let calls: Vec<Value> = log
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let command = |argv: Value| {
        json!([
            argv,
            t.seats,
            t.place,
            t.room,
            t.session,
            "antigravity",
            t.model
        ])
    };
    assert_eq!(
        calls,
        [
            command(json!(["--as", t.lead_key, "hook", "start"])),
            command(json!(["--as", t.lead_key, "mcp"])),
            command(json!(["--as", t.lead_key, "hook", "end"])),
        ]
    );
}

fn success(t: &BoxTurn, nonce: &str) {
    fs::write(t.new.join("case"), "good").unwrap();
    let marker = File::create(t.new.parent().unwrap().join("carrier-fd")).unwrap();
    unsafe extern "C" {
        fn fcntl(fd: i32, cmd: i32, arg: i32) -> i32;
    }
    // SAFETY: F_SETFD on this live test file, deliberately make it inheritable.
    assert_eq!(unsafe { fcntl(marker.as_raw_fd(), 2, 0) }, 0);
    let mut opening = None;
    let out = run_boxed(t, &mut || {
        let page = turns(t, false);
        assert_eq!(page.len(), 1);
        assert_eq!(page[0]["end"], "Incomplete");
        assert_eq!(page[0]["row"]["author"], t.lead);
        assert!(
            page[0]["messages"][0]["text"]
                .as_str()
                .unwrap()
                .contains(&format!("session: {}\n", t.session))
        );
        assert!(!t.new.join("runs").exists());
        opening = Some(page[0]["turn"].as_str().unwrap().to_owned());
        true
    });
    let detail = fs::read_to_string(t.new.join("error")).unwrap_or_default();
    assert_eq!(out.failure, None, "print: {:?}, {detail}", out.code);
    assert_eq!((out.code, out.signal), (Some(0), None));
    assert_eq!(out.kept_turn, opening);
    check_commands(t);
    let beats = fs::read(t.new.join("beats")).unwrap();
    verify_peer(t, nonce, opening.as_deref().unwrap());
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(beats, fs::read(t.new.join("beats")).unwrap());
    assert_eq!(fs::read_to_string(t.new.join("runs")).unwrap(), "print\n");
    for name in ["bad-task", "bad-kit", "bad-notice"] {
        assert!(!t.new.join(name).exists());
    }
}

fn failures(t: &mut BoxTurn) {
    let refused = run_boxed(t, &mut || panic!("accepted a reused session"));
    assert!(refused.failure.is_some());
    for (i, case) in [
        "deny",
        "malformed",
        "stale",
        "error",
        "signal",
        "empty",
        "link",
        "failed",
    ]
    .iter()
    .enumerate()
    {
        t.session = door::fresh_name();
        fs::write(t.new.join("case"), case).unwrap();
        let mut calls = 0;
        let out = run_boxed(t, &mut || {
            calls += 1;
            if *case == "stale" {
                fs::write(t.new.join("DECISION.md"), "previous attempt").unwrap();
            }
            *case != "deny"
        });
        assert_eq!(calls, 1, "{case}: {:?}", out.failure);
        assert!(out.failure.is_some() && out.kept_turn.is_none());
        let runs = fs::read_to_string(t.new.join("runs")).unwrap();
        assert_eq!(runs.lines().count(), i + 1, "{case}");
        assert!(!t.new.join("error").exists());
        if *case == "deny" {
            assert_eq!((out.code, out.signal), (None, None));
        }
        if matches!(*case, "stale" | "malformed" | "empty" | "link" | "failed") {
            assert_eq!(out.code, Some(0));
        }
        let page = turns(t, false);
        assert_eq!(page.len(), i + 2);
        assert_eq!(
            page.iter().filter(|s| s["end"] == "Incomplete").count(),
            i + 1
        );
    }
}

#[test]
fn boxed_company_turn() {
    let nonce = door::fresh_name();
    let pair = Pair::start(&nonce);
    let mut turn = pair.prepare();
    pair.other_denied(&turn);
    let kit = pair.root.path().join("attach-P.antigravity.txt");
    let original = fs::read_to_string(&kit).unwrap();
    fs::write(&kit, original.replace("a.seat", "a.keys/door")).unwrap();
    let denied = run_boxed(&turn, &mut || panic!("accepted changed kit"));
    assert!(denied.failure.is_some());
    assert!(turns(&turn, false).is_empty());
    let seats = turn.seats.clone();
    turn.seats = pair.root.path().join("a.keys/door");
    let wrong_side = run_boxed(&turn, &mut || panic!("accepted the Owner's door"));
    assert!(wrong_side.failure.is_some());
    turn.seats = seats;
    fs::write(
        &kit,
        original.replacen("the company's place:", "wrong place:", 1),
    )
    .unwrap();
    let bad_header = run_boxed(&turn, &mut || panic!("accepted inconsistent attachment"));
    assert!(bad_header.failure.is_some());
    assert!(turns(&turn, false).is_empty());
    assert!(!pair.root.path().join("calls").exists());
    fs::write(&kit, original).unwrap();
    success(&turn, &nonce);
    failures(&mut turn);
}
