//! Exercise the installed Claude hook adapters against a real seats door.
//! The real vault handles non-import requests. A test can withhold the reply after a post.
use host_node::door::DOOR_VAR;
use host_node::hook::{AS_VAR, PLACE_VAR, ROOM_VAR, SESSION_LOGS};
use proofs_host::program::{Home, Seat, fed, said, script, text};
use serde::Deserialize;
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::thread;

mod imports;
pub(crate) use imports::{Import, Kept, Service};

pub(crate) fn frame(body: &str) -> String {
    let len = body.len();
    let hash = proofs_host::kit::sha256(body.as_bytes());
    format!("[oneiron.carried/1 {len} {hash}]\n{body}\n[/oneiron.carried/1]\n")
}

pub(crate) const ONEIRON: &str = env!("CARGO_BIN_EXE_oneiron");

pub(crate) static ADAPTERS: LazyLock<[String; 3]> = LazyLock::new(|| {
    let read = r#"
import json, runpy
kit = runpy.run_path('kits/claude/install.py')
print(json.dumps([kit[name] for name in ('EVENT', 'SSH', 'FAILURE')]))
"#;
    let out = Command::new("python3")
        .current_dir(proofs_host::kit::TREE)
        .args(["-I", "-c", read])
        .output()
        .unwrap();
    serde_json::from_str(&said(out)).unwrap()
});

const SSH: &str = r#"#!/usr/bin/python3 -I
import json, os, subprocess, sys
from pathlib import Path
home = Path.home()
event = sys.stdin.read()
record = home / "crossed_raw"
if record.exists():
    with record.open("a") as raw:
        first = raw.tell() == 0
        raw.write(json.dumps([sys.argv, event]) + "\n")
    fault = home / "ssh_fail"
    if first and fault.exists():
        spec = fault.read_text().strip()
        if spec.startswith("drop_after_kept:"):
            print("session log kept: " + spec.split(":", 1)[1], flush=True)
            sys.exit(255)
        if spec == "fail_first":
            sys.exit(255)
line = ["sh", "-c", " ".join(sys.argv[sys.argv.index("vault-host") + 1:])]
far = {"HOME": "/", "PATH": "/usr/bin:/bin", "SSH_CONNECTION": "10.0.0.7 5 10.0.0.1 22"}
sys.exit(subprocess.run(line, input=event, env=far, cwd=os.environ["VAULT_CWD"], text=True).returncode)
"#;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SentImport {
    pub harness: String,
    pub native: String,
    pub bytes: Vec<u8>,
    pub snapshot: Option<String>,
    pub offset: Option<usize>,
    pub total: Option<usize>,
    pub room: Option<String>,
    pub turn: Option<String>,
    pub parent: Option<String>,
    pub project: Option<String>,
    pub actor: Option<String>,
}

#[derive(Deserialize)]
struct Rpc {
    id: Value,
    params: Params,
}

#[derive(Deserialize)]
struct Params {
    args: SentImport,
}

pub(crate) trait Imports: Send + Sync + 'static {
    const READ_TIMEOUT: Option<std::time::Duration> = None;

    fn forwarded(&self, _: &UnixStream, _: &str, answer: String) -> Option<String> {
        Some(answer)
    }

    fn import(
        &self,
        hook: &mut UnixStream,
        id: Value,
        args: SentImport,
        forward: impl FnOnce() -> Option<String>,
    ) -> Option<String>;
}

pub(crate) fn done(id: Value, output: Value, receipt: Value) -> String {
    let result = json!({"answer":"done", "output":output, "receipt":receipt});
    format!("{}\n", json!({"jsonrpc":"2.0","id":id,"result":result}))
}

pub(crate) struct Door<S> {
    pub at: PathBuf,
    pub state: Arc<S>,
    stop: Arc<AtomicBool>,
    listener: Option<thread::JoinHandle<()>>,
}

fn serve<S: Imports>(state: &S, vault: &Path, mut hook: UnixStream) -> Option<()> {
    let lines = BufReader::new(hook.try_clone().ok()?).lines();
    for line in lines.map_while(Result::ok) {
        let forward = || {
            let mut socket = UnixStream::connect(vault).ok()?;
            if S::READ_TIMEOUT.is_some() {
                socket
                    .set_read_timeout(S::READ_TIMEOUT)
                    .expect("vault read timeout");
            }
            writeln!(socket, "{line}").ok()?;
            let mut answer = String::new();
            BufReader::new(socket).read_line(&mut answer).ok()?;
            (!answer.is_empty()).then_some(answer)
        };
        let answer = if line.contains(r#""verb":"import.session""#) {
            let Rpc { id, params } = serde_json::from_str(&line).expect("import.session wire");
            state.import(&mut hook, id, params.args, forward)?
        } else {
            state.forwarded(&hook, &line, forward()?)?
        };
        hook.write_all(answer.as_bytes()).ok()?;
    }
    Some(())
}

impl<S: Imports> Door<S> {
    pub(crate) fn open(at: PathBuf, vault: PathBuf, imports: S) -> Self {
        let socket = UnixListener::bind(&at).unwrap();
        let state = Arc::new(imports);
        let stop = Arc::new(AtomicBool::new(false));
        let (serving, stopped) = (state.clone(), stop.clone());
        let listener = thread::spawn(move || {
            thread::scope(|scope| {
                for stream in socket.incoming() {
                    let stream = stream.unwrap();
                    if stopped.load(Ordering::SeqCst) {
                        break;
                    }
                    scope.spawn(|| serve(&*serving, &vault, stream));
                }
            })
        });
        Self {
            at,
            state,
            stop,
            listener: Some(listener),
        }
    }
}

impl<S> Drop for Door<S> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(&self.at);
        let joined = self.listener.take().unwrap().join();
        if !thread::panicking() {
            joined.expect("import listener panicked");
        }
    }
}

#[derive(Debug)]
pub(crate) struct Ran {
    pub ok: bool,
    pub out: String,
    pub err: String,
}

impl Ran {
    pub fn run(cmd: &mut Command, event: &[u8]) -> Self {
        let out = fed(cmd, event);
        Self {
            ok: out.status.success(),
            out: String::from_utf8(out.stdout).unwrap(),
            err: String::from_utf8(out.stderr).unwrap(),
        }
    }

    pub fn success(self) -> Self {
        assert!(self.ok, "{self:?}");
        self
    }

    pub fn quiet(self) {
        assert!(self.ok && self.err.is_empty(), "{self:?}");
    }
}

pub(crate) enum Hook {
    Start,
    End,
    StopFailure,
}

pub(crate) struct Far<S> {
    // Wake the listener before its temporary socket path disappears.
    pub door: Door<S>,
    pub vault_cwd: tempfile::TempDir,
    pub home_dir: tempfile::TempDir,
    pub seat: Seat,
    pub place: Value,
    pub room: Value,
    pub carries: String,
}

impl<S: Imports> Far<S> {
    pub fn attach(home: &Home, seat: Seat, room: Value, imports: S) -> Self {
        let home_dir = tempfile::tempdir().unwrap();
        let root = home_dir.path();
        fs::create_dir(root.join("logs")).unwrap();
        script(root, "ssh", SSH);
        // SSH names the vault socket in argv. The far machine's home must never appear there.
        let vault_cwd = tempfile::tempdir_in(home.machine.folder()).unwrap();
        let socket = vault_cwd.path().join("proxy.sock");
        let door = Door::open(socket, home.seats.clone(), imports);
        Self {
            door,
            vault_cwd,
            home_dir,
            seat,
            room,
            place: home.place.clone(),
            carries: ADAPTERS[0].clone(),
        }
    }

    pub fn log(&self, session: &str) -> PathBuf {
        self.home_dir.path().join(format!("logs/{session}.jsonl"))
    }

    pub fn invoke(&self, script: &str, hook: Hook, event: &Value) -> Ran {
        let root = self.home_dir.path();
        let crossed = root.join("crossed_raw");
        if crossed.try_exists().unwrap() {
            fs::write(crossed, "").unwrap();
        }
        let mut cmd = Command::new("python3");
        cmd.args(["-I", "-c"]);
        let verb = match hook {
            Hook::Start => "start",
            Hook::End => "end",
            Hook::StopFailure => {
                cmd.args([ADAPTERS[2].as_str(), "python3", "-I", "-c"]);
                "end"
            }
        };
        cmd.args([script, "python3", "-I", "-c", &ADAPTERS[1], "vault-host"])
            .arg(format!("{DOOR_VAR}={}", self.door.at.display()))
            .arg(format!("{AS_VAR}={}", self.seat.folder.display()))
            .arg(format!("{PLACE_VAR}={}", self.place))
            .arg(format!("{ROOM_VAR}={}", text(&self.room)))
            .args(["ONEIRON_HARNESS=claude-code", ONEIRON, "hook", verb])
            .env_clear()
            .env("VAULT_CWD", self.vault_cwd.path())
            .env("HOME", root)
            .env("XDG_STATE_HOME", root.join(".local/state"))
            .env("PATH", format!("{}:/usr/bin:/bin", root.display()));
        Ran::run(&mut cmd, event.to_string().as_bytes())
    }

    pub fn start(&self, session: &str, prompt: &str) -> Ran {
        let event = json!({"hook_event_name":"UserPromptSubmit", "session_id":session,
            "prompt":prompt,"transcript_path":self.log(session)});
        self.invoke(&self.carries, Hook::Start, &event).success()
    }

    pub fn kit_mark_file(&self, session: &str) -> Option<(PathBuf, Value)> {
        let root = self
            .home_dir
            .path()
            .join(".local/state/oneiron")
            .join(SESSION_LOGS);
        if !root.try_exists().unwrap() {
            return None;
        }
        kit_mark_file(&root, session)
    }
}

pub(crate) fn kit_mark_file(root: &Path, session: &str) -> Option<(PathBuf, Value)> {
    for seat in fs::read_dir(root).unwrap() {
        for entry in fs::read_dir(seat.unwrap().path()).unwrap() {
            let path = entry.unwrap().path();
            let mark: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            if mark["session"] == session {
                return Some((path, mark));
            }
        }
    }
    None
}
