//! The real seats door and hook in a local fixture; no harness installation or profile.
#[path = "../src/clock/guard.rs"]
mod guard;

use guard::Spec;
use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

fn runner_spec(program: PathBuf, case: &str, cwd: PathBuf, env: Vec<(OsString, OsString)>) -> Spec {
    Spec {
        program,
        args: vec!["runner".into()],
        input: format!(r#"{{"session_id":"{case}","prompt":"check the ledger"}}"#).into_bytes(),
        cwd,
        env,
        deadline: Duration::from_secs(30),
    }
}

fn locked(path: &Path) -> File {
    let slot = File::create(path).unwrap();
    slot.lock().unwrap();
    slot
}

// Compiled as an ordinary executable for the two process roles. Neither can select a
// different path through the test harness, even if its environment reaches cargo.
fn main() {
    match env::args().nth(1).as_deref() {
        Some("controller") => controller(),
        Some("runner") => runner(&env::var("ONEIRON_SESSION").unwrap()),
        _ => panic!("expected fixture role"),
    }
}

// This instance owns the only controller-side copies of the locked file.
fn controller() {
    let slot = locked(Path::new("loss/slot"));
    let spec = runner_spec(
        env::current_exe().unwrap(),
        "loss",
        env::current_dir().unwrap(),
        env::vars_os().collect(),
    );
    let start = Instant::now();
    guard::supervise(
        spec,
        slot.try_clone().unwrap(),
        &mut |_| Some(start),
        &|| false,
    )
    .unwrap();
}

// In the runner itself. Its only open channels before the hook are the three pipes and
// exec gate. The hook consumes the JSON on stdin and opens a named turn in the vault.
fn runner(case: &str) {
    use std::os::unix::process::CommandExt;
    let dir = Path::new(case);
    let pid = fs::read_link("/proc/self").unwrap();
    fs::write(dir.join("invoked"), pid.to_str().unwrap()).unwrap();
    assert_eq!(env::vars_os().count(), 7);
    assert!(env::var_os("PATH").is_none());
    for entry in fs::read_dir("/proc/self/fd").unwrap() {
        let path = entry.unwrap().path();
        if let Ok(to) = path.read_link() {
            assert!(!to.ends_with("marker") && !to.ends_with("slot"));
        }
    }
    let mut hook = Command::new(env::var_os("ONEIRON_PROGRAM").unwrap());
    hook.args(["hook", "start"]);
    // SAFETY: close only the fixture runner's exec gate in the hook child. The
    // runner itself still needs it until request_exec, which sets CLOEXEC.
    unsafe {
        hook.pre_exec(|| {
            unsafe extern "C" {
                fn close(fd: i32) -> i32;
            }
            if close(3) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    assert!(hook.status().unwrap().success());
    fs::write(dir.join("hook"), b"returned").unwrap();
    if guard::request_exec().unwrap() {
        let e = Command::new("/usr/bin/python3")
            .args(["-I", "-c", CLAUDE])
            .exec();
        panic!("stand-in: {e}");
    }
    fs::write(dir.join("denied"), b"no exec").unwrap();
}

// A local Claude stand-in. Initialize the actual kit MCP server and make a tool call.
// The detached grandchild has neither the leader's group nor its immediate parent.
const CLAUDE: &str = r#"
import json, os, pathlib, signal, subprocess, time
session = os.environ['ONEIRON_SESSION']
d = pathlib.Path(session)
(d/'harness').touch()
assert not os.path.exists('/proc/self/fd/3')
assert os.getpid() == os.getpgrp() and os.getppid() == 1
kit = pathlib.Path('.oneiron/kit.txt').read_text().splitlines()
server = json.loads(next(x for x in kit if x.startswith('{"mcpServers"')))['mcpServers']['oneiron']
assert server['env']['ONEIRON_DOOR'] == os.environ['ONEIRON_DOOR']
assert server['args'] == ['--as', os.environ['ONEIRON_AS'], 'mcp']
proc = subprocess.Popen([server['command']] + server['args'], stdin=subprocess.PIPE,
                        stdout=subprocess.PIPE, text=True, env={**os.environ, **server['env']})
def send(method, params, i=None):
    msg = dict(jsonrpc='2.0', method=method, params=params)
    if i: msg['id'] = i
    print(json.dumps(msg), file=proc.stdin, flush=True)
    if i: return json.loads(proc.stdout.readline())['result']
send('initialize', dict(protocolVersion='2025-06-18', capabilities={},
                        clientInfo=dict(name='local', version='1')), 1)
send('notifications/initialized', {})
args = dict(kind='plan', tag=None, about=None, count=1)
assert not send('tools/call', dict(name='notes_list', arguments=dict(args=args)), 2).get('isError')

def mark(name):
    (d/name).write_text(str(time.monotonic()))
def pid(name):
    (d/name).write_text(str(os.readlink('/proc/self')))
def term(sig, frame):
    mark('term')
    os._exit(0)
def child_term(sig, frame):
    mark('child-term')
    if session == 'cooperate': os._exit(0)

pid('parent-pid')
(d/'mcp-pid').write_text(pathlib.Path('/proc/thread-self/children').read_text().strip())
signal.signal(signal.SIGTERM, term)
if not os.fork():
    if os.fork(): os._exit(0)
    os.setsid()
    signal.signal(signal.SIGTERM, child_term)
    pid('child-pid')
    with open(d/'beats', 'ab', buffering=0) as f:
        while True:
            f.write(b'+')
            time.sleep(0.025)
os.wait()
while True: signal.pause()
"#;

#[cfg(test)]
mod fixture {
    use super::*;
    use guard::{Cause, Stage};
    use serde_json::{Value, json};
    use std::io::{BufRead, BufReader};
    use std::os::unix::process::ExitStatusExt;
    use std::process::{Child, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use tempfile::TempDir;

    // Use the same fresh vault, attachments, kit generator and carrier grant as carrier_seat.sh.
    // Both copies are here. The shell owns their lifetimes and never prints key material.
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
printf 'ready\n'
read -r line
"#;

    pub(super) struct Vault {
        host: Child,
        pub(super) root: TempDir,
        program: PathBuf,
    }

    impl Drop for Vault {
        fn drop(&mut self) {
            drop(self.host.stdin.take());
            self.host.wait().unwrap();
        }
    }

    impl Vault {
        pub(super) fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            for dir in ["owner", "home", "NEW", "isolation"] {
                fs::create_dir(root.path().join(dir)).unwrap();
            }
            // The public runner exports M1_PROGRAM; ordinary cargo tests use the same
            // built binary beside host-node in the shared target directory.
            let program = env::var_os("M1_PROGRAM")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    Path::new(env!("CARGO_BIN_EXE_host-node")).with_file_name("oneiron")
                });
            assert!(program.is_file());
            // Same source, including the real guard, without libtest. No second Cargo target.
            let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/clock_turn_guard.rs");
            let rustc = Path::new(env!("CARGO")).with_file_name("rustc");
            let compile = Command::new(&rustc)
                .arg("--edition=2024")
                .arg(src)
                .arg("-o")
                .arg(root.path().join("turn"))
                .output()
                .unwrap_or_else(|e| panic!("could not run {}: {e}", rustc.display()));
            assert!(
                compile.status.success(),
                "{}",
                String::from_utf8_lossy(&compile.stderr)
            );
            let host = Command::new("/bin/bash")
                .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
                .args(["-c", VAULT])
                .env_clear()
                .env("M1_PROGRAM", &program)
                .env("M1_CONFIG", "/dev/null")
                .env("PATH", "/usr/bin:/bin")
                .env("HOME", root.path().join("owner"))
                .env("T", root.path())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let mut vault = Self {
                host,
                root,
                program,
            };
            let mut ready = String::new();
            BufReader::new(vault.host.stdout.take().unwrap())
                .read_line(&mut ready)
                .unwrap();
            assert_eq!(ready, "ready\n", "starting local vault");
            vault
        }

        pub(super) fn field(&self, company: &str, key: &str) -> String {
            let made = self.root.path().join(format!("lead-{company}.made"));
            fs::read_to_string(made)
                .unwrap()
                .lines()
                .find_map(|line| line.strip_prefix(&format!("{key}=")))
                .unwrap()
                .to_owned()
        }

        pub(super) fn read(&self, company: &str, carrier: bool) -> Value {
            let root = self.root.path();
            let mut cmd = Command::new("/usr/bin/timeout");
            cmd.arg("5")
                .arg(&self.program)
                .current_dir(root)
                .env_clear();
            let room = self.field(company, "room");
            let (verb, args) = if carrier {
                cmd.env("ONEIRON_DOOR", root.join("a.seat"))
                    .arg("--as")
                    .arg(root.join("carrier-P"));
                (
                    "talk.wake.read",
                    json!({"room":room,"lead":self.field(company,"person"),"page":64}),
                )
            } else {
                cmd.env("ONEIRON_DOOR", root.join("a.keys/door"));
                (
                    "talk.read.room",
                    json!({"room":room,"rows":100,"after":null,"limit":4000}),
                )
            };
            let read = cmd
                .args([
                    "call",
                    verb,
                    "--place",
                    &self.field(company, "place"),
                    &args.to_string(),
                ])
                .output()
                .unwrap();
            serde_json::from_slice(&read.stdout).expect("door must answer")
        }

        fn observe(&self) -> String {
            assert_eq!(self.read("P", true)["answer"], "done");
            let page = self.read("P", false);
            assert_eq!(page["answer"], "done");
            page["output"].to_string()
        }

        fn spec(&self, case: &str) -> Spec {
            let root = self.root.path();
            let cwd = root.join("NEW");
            fs::create_dir(cwd.join(case)).unwrap();
            let env = vec![
                ("HOME".into(), root.join("home").into_os_string()),
                ("ONEIRON_AS".into(), root.join("lead-P").into_os_string()),
                ("ONEIRON_DOOR".into(), root.join("a.seat").into_os_string()),
                ("ONEIRON_PLACE".into(), self.field("P", "place").into()),
                ("ONEIRON_ROOM".into(), self.field("P", "room").into()),
                ("ONEIRON_SESSION".into(), case.into()),
                (
                    "ONEIRON_PROGRAM".into(),
                    self.program.clone().into_os_string(),
                ),
            ];
            runner_spec(root.join("turn"), case, cwd, env)
        }
    }

    fn until(what: &str, mut condition: impl FnMut() -> bool) {
        let start = Instant::now();
        while !condition() {
            assert!(
                start.elapsed() < Duration::from_secs(15),
                "waiting for {what}"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    pub(super) fn exercise_gates(v: &Vault, slot: &File) {
        let spec = v.spec("refuse");
        let dir = spec.cwd.join("refuse");
        let mut stages = Vec::new();
        let origin = Instant::now();
        let mut permit = |stage| {
            stages.push(stage);
            let page = v.observe();
            match stage {
                Stage::Release => {
                    assert!(!dir.join("invoked").exists());
                    assert!(!page.contains("session: refuse"));
                    Some(origin)
                }
                Stage::Exec => {
                    assert!(dir.join("hook").exists());
                    assert!(page.contains("session: refuse"));
                    assert!(!dir.join("harness").exists());
                    None
                }
            }
        };
        let r = guard::supervise(spec, slot.try_clone().unwrap(), &mut permit, &|| false).unwrap();
        assert_eq!(stages, [Stage::Release, Stage::Exec]);
        assert_eq!(r.cause, Cause::Denied);
        assert!(dir.join("denied").exists());
        assert!(!dir.join("harness").exists());

        let spec = v.spec("hold");
        let dir = spec.cwd.join("hold");
        let r =
            guard::supervise(spec, slot.try_clone().unwrap(), &mut |_| None, &|| false).unwrap();
        assert_eq!(r.cause, Cause::Denied);
        assert!(r.status.is_none());
        assert!(!dir.join("invoked").exists());
    }

    fn check_dead(dir: &Path) {
        for name in ["parent-pid", "mcp-pid", "child-pid"] {
            let pid = fs::read_to_string(dir.join(name))
                .unwrap()
                .parse::<u32>()
                .unwrap();
            assert!(
                !Path::new(&format!("/proc/{pid}")).exists(),
                "unreaped {name}"
            );
        }
        let beats = fs::read(dir.join("beats")).unwrap();
        thread::sleep(Duration::from_millis(150));
        assert_eq!(fs::read(dir.join("beats")).unwrap(), beats);
    }

    pub(super) fn tree(v: &Vault, slot: &File, case: &str) {
        let mut spec = v.spec(case);
        let dir = spec.cwd.join(case);
        let timed = case == "deadline";
        if timed {
            spec.deadline = Duration::from_secs(6);
        }
        let budget = spec.deadline;
        let stop = AtomicBool::new(false);
        let start = Instant::now();
        let result = thread::scope(|scope| {
            let child = scope.spawn(|| {
                guard::supervise(
                    spec,
                    slot.try_clone().unwrap(),
                    &mut |_| Some(start),
                    &|| stop.load(Ordering::Acquire),
                )
                .unwrap()
            });
            until("MCP and heartbeat", || {
                dir.join("beats").exists() || child.is_finished()
            });
            assert!(!child.is_finished(), "{case}: early exit");
            assert!(v.observe().contains(&format!("session: {case}")));
            let request = Instant::now();
            if !timed {
                stop.store(true, Ordering::Release);
            }
            until("TERM", || dir.join("term").exists());
            let term = Instant::now();
            if timed {
                assert!(term.duration_since(start) >= budget - Duration::from_secs(2));
                assert!(term.duration_since(start) < budget);
            } else {
                assert!(term.duration_since(request) < Duration::from_millis(750));
            }
            v.observe();
            let r = child.join().unwrap();
            let end = Instant::now();
            eprintln!("{case}: TERM {:?}, reaped {:?}", term - start, end - start);
            if case != "cooperate" {
                assert!(end - term >= Duration::from_millis(1800));
                assert!(fs::metadata(dir.join("beats")).unwrap().len() >= 35);
            }
            r
        });
        assert_eq!(result.status.unwrap().code(), Some(0));
        assert!(dir.join("child-term").exists());
        assert_eq!(result.killed, case != "cooperate");
        assert_eq!(
            result.cause,
            if timed {
                Cause::Deadline
            } else {
                Cause::Stopped
            }
        );
        if timed {
            assert!(result.elapsed >= budget && result.elapsed < budget + Duration::from_secs(1));
        }
        check_dead(&dir);
        v.observe();
    }

    // Hold the second permission until the runner is actually reaped. A stop polled only
    // on entry to (or on return from) the hook cannot satisfy this observation.
    pub(super) fn blocked(v: &Vault, slot: &File) {
        let spec = v.spec("blocked");
        let dir = spec.cwd.join("blocked");
        let stop = AtomicBool::new(false);
        let start = Instant::now();
        let mut permit = |stage| {
            if stage == Stage::Exec {
                let pid = fs::read_to_string(dir.join("invoked")).unwrap();
                let path = Path::new("/proc").join(pid);
                assert!(path.exists());
                stop.store(true, Ordering::Release);
                until("stop inside permission", || !path.exists());
                v.observe();
            }
            Some(start)
        };
        let r = guard::supervise(spec, slot.try_clone().unwrap(), &mut permit, &|| {
            stop.load(Ordering::Acquire)
        })
        .unwrap();
        assert_eq!(r.cause, Cause::Stopped);
        assert_eq!(r.status.unwrap().signal(), Some(15));
        assert!(!dir.join("harness").exists());
    }

    pub(super) fn parent_loss(v: &Vault) {
        let spec = v.spec("loss");
        let dir = spec.cwd.join("loss");
        let mut parent = Command::new(spec.program)
            .arg("controller")
            .current_dir(spec.cwd)
            .env_clear()
            .envs(spec.env)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        until("tree before parent loss", || dir.join("beats").exists());
        let other = File::open(dir.join("slot")).unwrap();
        let lost = Instant::now();
        parent.kill().unwrap();
        assert_eq!(parent.wait().unwrap().signal(), Some(9));
        until("TERM on parent loss", || dir.join("term").exists());
        assert!(lost.elapsed() < Duration::from_millis(750));
        assert!(matches!(
            other.try_lock(),
            Err(fs::TryLockError::WouldBlock)
        ));
        v.observe();
        until("lock after reaping", || other.try_lock().is_ok());
        assert!(lost.elapsed() >= Duration::from_secs(2));
        assert!(dir.join("child-term").exists());
        check_dead(&dir);
    }

    pub(super) fn exit_cases(v: &Vault, slot: &File) {
        let run = |program: &str, script: &str| {
            let spec = Spec {
                program: program.into(),
                args: ["-I", "-c", script, "one ; $ *"].map(Into::into).into(),
                env: vec![],
                cwd: v.root.path().join("NEW"),
                input: vec![42; 2 << 20],
                deadline: Duration::from_secs(10),
            };
            let start = Instant::now();
            guard::supervise(
                spec,
                slot.try_clone().unwrap(),
                &mut |_| Some(start),
                &|| false,
            )
        };
        let flood = r#"
import os, sys, time
assert sys.argv[1:] == ['one ; $ *']
sys.stderr.buffer.write(b'e' * (2 << 20))
sys.stdout.buffer.write(b'first' + b'x' * (2 << 20))
assert sys.stdin.buffer.read() == b'*' * (2 << 20)
time.sleep(0.1)
sys.exit(17)
"#;
        let r = run("/usr/bin/python3", flood).unwrap();
        assert_eq!(r.cause, Cause::Exited);
        assert_eq!(r.status.unwrap().code(), Some(17));
        assert!(r.elapsed >= Duration::from_millis(100));
        assert_eq!(r.report.len(), 1 << 20);
        assert!(r.report.starts_with(b"first") && r.report[5..].iter().all(|b| *b == b'x'));
        let signal = run("/usr/bin/python3", "import os; os.kill(os.getpid(), 10)").unwrap();
        assert_eq!(signal.status.unwrap().signal(), Some(10));
        assert_eq!(signal.cause, Cause::Exited);
        assert!(run("./absent", "").is_err());
    }
}

#[test]
fn clock_turn_guard() {
    use fixture::*;
    use std::os::fd::AsRawFd;

    let vault = Vault::new();
    assert_ne!(vault.field("P", "place"), vault.field("Q", "place"));
    assert_eq!(vault.read("Q", true)["data"]["word"], "grant.missing_power");
    let control = vault.read("Q", false);
    assert_eq!(control["answer"], "done");
    let slot = locked(&vault.root.path().join("slot"));
    let marker = File::create(vault.root.path().join("marker")).unwrap();
    unsafe extern "C" {
        fn fcntl(fd: i32, op: i32, ...) -> i32;
    }
    // SAFETY: clear CLOEXEC on our live marker so a plain exec would leak it.
    assert_eq!(unsafe { fcntl(marker.as_raw_fd(), 2, 0) }, 0);
    exercise_gates(&vault, &slot);
    for case in ["cooperate", "stubborn", "deadline"] {
        tree(&vault, &slot, case);
    }
    blocked(&vault, &slot);
    parent_loss(&vault);
    exit_cases(&vault, &slot);
    assert_eq!(vault.read("Q", false)["output"], control["output"]);
}
