//! Row 5 (`a-far-kit-never-hands-less-than-the-open-turn`, objective 61, Design 25 Dec 07:49):
//! THE KIT SAYS WHERE AND NEVER HANDS LESS; IT NEVER DECIDES WHOSE.
//!
//! Runs the real far kit (`tools/m2/session_event.py` + `kits/claude/install.py` SSH adapter)
//! through the length- and SHA-256-framed `[oneiron.carried/1 ...]` envelope against a real vault
//! served by `proofs_host::program::Home`.

use core_pack_api::base::hex;
use host_node::door::DOOR_VAR;
use host_node::hook::{
    AS_VAR, CUT, NO_WORDS, OPEN_TURNS, PLACE_VAR, REPLY_VIEW_VAR, ROOM_VAR, SESSION_LOGS,
    SESSION_VAR, TRANSCRIPT_UNREAD, UNREAD, WROTE,
};
use proofs_host::program::{Home, Seat, fed, note, said, text, with};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

const ONEIRON: &str = env!("CARGO_BIN_EXE_oneiron");
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const PIECE: usize = 512 * 1024;

fn adapter(name: &str) -> String {
    let read =
        "import runpy, sys; print(runpy.run_path('kits/claude/install.py')[sys.argv[1]], end='')";
    let out = Command::new("python3")
        .current_dir(ROOT)
        .args(["-I", "-c", read, name])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn frame_carried(body: &Value) -> String {
    let out = Command::new("python3")
        .args([
            "-I",
            "-c",
            r#"import hashlib, sys
body = sys.argv[1].encode()
sha = hashlib.sha256(body).hexdigest()
sys.stdout.write(f"[oneiron.carried/1 {len(body)} {sha}]\n{sys.argv[1]}\n[/oneiron.carried/1]\n")"#,
            &body.to_string(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn verify_frame(raw: &str) -> Value {
    let mut cmd = Command::new("python3");
    cmd.args([
        "-I",
        "-c",
        r#"import hashlib, sys
frame = sys.stdin.read()
assert frame.startswith("[oneiron.carried/1 "), frame[:80]
assert frame.endswith("\n[/oneiron.carried/1]\n"), frame[-80:]
head, rest = frame[len("[oneiron.carried/1 "):].split("\n", 1)
assert head.endswith("]")
length_s, sha = head[:-1].split(" ")
body = rest[:-len("\n[/oneiron.carried/1]\n")]
assert len(body.encode()) == int(length_s), (len(body.encode()), length_s)
assert hashlib.sha256(body.encode()).hexdigest() == sha
sys.stdout.write(body)"#,
    ]);
    let out = fed(&mut cmd, raw.as_bytes());
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn b64_encode(bytes: &[u8]) -> String {
    let mut cmd = Command::new("python3");
    cmd.args([
        "-I",
        "-c",
        "import base64, sys; sys.stdout.write(base64.b64encode(sys.stdin.buffer.read()).decode())",
    ]);
    let out = fed(&mut cmd, bytes);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn b64_decode(encoded: &str) -> Vec<u8> {
    let mut cmd = Command::new("python3");
    cmd.args([
        "-I",
        "-c",
        "import base64, sys; sys.stdout.buffer.write(base64.b64decode(sys.stdin.read()))",
    ]);
    let out = fed(&mut cmd, encoded.as_bytes());
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

fn exchange(session: &str, asked: &str, said: &str) -> String {
    let line = |kind: &str, content: Value| {
        json!({"type": kind, "sessionId": session, "message": {"role": kind, "content": content}})
            .to_string()
            + "\n"
    };
    line("user", json!(asked)) + &line("assistant", json!([{"type": "text", "text": said}]))
}

fn long_filler(session: &str) -> String {
    let filler = exchange(
        session,
        "fill the sacks",
        &("older filler reply ".to_owned() + &"barley ".repeat(2_000)),
    );
    filler.repeat(PIECE / filler.len() + 1)
}

#[derive(Deserialize)]
struct ImportCall {
    id: Value,
    params: ImportParams,
}

#[derive(Deserialize)]
struct ImportParams {
    args: ImportArgs,
}

#[derive(Deserialize)]
struct ImportArgs {
    harness: String,
    native: String,
    bytes: Vec<u8>,
    snapshot: Option<String>,
    offset: Option<usize>,
    total: Option<usize>,
    room: Option<String>,
    turn: Option<String>,
}

#[derive(Clone, Default)]
struct KeptSession {
    id: String,
    bytes: Vec<u8>,
    links: Vec<(String, String)>,
}

#[derive(Default)]
struct ImportStore {
    kept: BTreeMap<(String, String), KeptSession>,
    pieces: BTreeMap<String, Vec<u8>>,
}

impl ImportStore {
    fn take(&mut self, args: ImportArgs) -> Value {
        let mut bytes = args.bytes;
        if let (Some(snap), Some(offset), Some(total)) = (args.snapshot, args.offset, args.total) {
            let got = self.pieces.entry(snap).or_default();
            if offset == got.len() {
                got.append(&mut bytes);
            }
            if got.len() < total {
                return json!({"next": got.len()});
            }
            bytes.clone_from(got);
        }
        let next_id = format!("session-{:04}", self.kept.len());
        let kept = self.kept.entry((args.harness, args.native)).or_default();
        if kept.id.is_empty() {
            kept.id = next_id;
        }
        kept.bytes = bytes;
        if let (Some(room), Some(turn)) = (args.room, args.turn)
            && !kept.links.contains(&(room.clone(), turn.clone()))
        {
            kept.links.push((room, turn));
        }
        json!({"session": kept.id, "added": 1})
    }
}

/// Thin pass-through in front of `Home`'s real seats door: forwards every vault verb unchanged to
/// `home.seats`, and handles `import.session` in memory so 512 KiB piecewise transfers finish
/// without hitting `RECOVERY` deadlines under debug builds.
struct ImportDoor {
    at: PathBuf,
    imports: Arc<Imports>,
    acceptor: Option<thread::JoinHandle<()>>,
}

struct Imports {
    vault: PathBuf,
    person: String,
    store: Mutex<ImportStore>,
    over: AtomicBool,
}

impl ImportDoor {
    fn open(at: PathBuf, vault: PathBuf, person: String) -> Self {
        let listener = UnixListener::bind(&at).unwrap();
        let imports = Arc::new(Imports {
            vault,
            person,
            store: Mutex::default(),
            over: AtomicBool::new(false),
        });
        let serving = Arc::clone(&imports);
        let acceptor = thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                if serving.over.load(Ordering::SeqCst) {
                    break;
                }
                let imports = Arc::clone(&serving);
                thread::spawn(move || imports.serve(stream));
            }
        });
        Self {
            at,
            imports,
            acceptor: Some(acceptor),
        }
    }
}

impl Imports {
    fn serve(&self, mut hook: UnixStream) -> Option<()> {
        let asked = BufReader::new(hook.try_clone().ok()?);
        for line in asked.lines().map_while(Result::ok) {
            let answer = if line.contains(r#""verb":"import.session""#) {
                let ImportCall { id, params } = serde_json::from_str(&line).unwrap();
                let output = self.store.lock().unwrap().take(params.args);
                format!(
                    "{}\n",
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "answer": "done",
                            "output": output,
                            "receipt": {"actor": {"kind": "Person", "id": self.person}},
                        }
                    })
                )
            } else {
                let mut vault = UnixStream::connect(&self.vault).ok()?;
                vault.write_all(format!("{line}\n").as_bytes()).ok()?;
                let mut answer = String::new();
                BufReader::new(vault).read_line(&mut answer).ok()?;
                answer
            };
            hook.write_all(answer.as_bytes()).ok()?;
        }
        Some(())
    }
}

impl ImportDoor {
    fn kept(&self, harness: &str, native: &str) -> KeptSession {
        self.imports
            .store
            .lock()
            .unwrap()
            .kept
            .get(&(harness.to_owned(), native.to_owned()))
            .cloned()
            .unwrap_or_else(|| panic!("session {harness}/{native} was not kept"))
    }
}

impl Drop for ImportDoor {
    fn drop(&mut self) {
        self.imports.over.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(&self.at);
        let acceptor = self.acceptor.take().unwrap();
        acceptor.join().expect("door listener panicked");
        let _ = fs::remove_file(&self.at);
    }
}

#[derive(Debug)]
struct Ran {
    ok: bool,
    out: String,
    err: String,
}

struct FarBox {
    // Drop the door before home removes the socket needed to wake it.
    door: ImportDoor,
    home: Home,
    seat: Seat,
    room: Value,
    far_home: PathBuf,
    vault_cwd: PathBuf,
    carries: String,
    failure: String,
    ssh: String,
}

impl FarBox {
    fn new() -> Self {
        let home = Home::with_env(&["notes", "talk"], &[(REPLY_VIEW_VAR, "whole")]);
        home.never_ask();
        let seat = home.seat("far-seat");
        home.member(&seat);
        let room = home.room(&[&seat]);
        let door = ImportDoor::open(
            home.file("import-door.sock"),
            home.seats.clone(),
            text(&seat.id).to_owned(),
        );
        let far_home = home.file("far-machine");
        let vault_cwd = home.file("vault-cwd");
        fs::create_dir_all(far_home.join("logs")).unwrap();
        fs::create_dir_all(&vault_cwd).unwrap();

        let stand_in = format!(
            r#"#!/usr/bin/python3 -I
import json, os, subprocess, sys
event = sys.stdin.read()
with open(os.environ["HOME"] + "/crossed_raw", "a+") as raw:
    raw.write(json.dumps([sys.argv, event]) + "\n")
    raw.seek(0)
    call_no = len(raw.readlines())
fail_path = os.environ["HOME"] + "/ssh_fail"
if os.path.exists(fail_path):
    with open(fail_path) as f:
        spec = f.read().strip()
    if spec == "fail_first" and call_no == 1:
        sys.exit(255)
    if spec.startswith("drop_after_kept:") and call_no == 1:
        sys.stdout.write("session log kept: " + spec.split(":", 1)[1] + "\n")
        sys.stdout.flush()
        sys.exit(255)
line = ["sh", "-c", " ".join(sys.argv[sys.argv.index("vault-host") + 1:])]
far = {{"HOME": "/", "PATH": "/usr/bin:/bin", "SSH_CONNECTION": "10.0.0.7 5 10.0.0.1 22"}}
sys.exit(subprocess.run(line, input=event, env=far, cwd={:?}, text=True).returncode)
"#,
            vault_cwd.to_str().unwrap()
        );
        let ssh_bin = far_home.join("ssh");
        fs::write(&ssh_bin, stand_in).unwrap();
        fs::set_permissions(&ssh_bin, fs::Permissions::from_mode(0o700)).unwrap();

        Self {
            door,
            home,
            seat,
            room,
            far_home,
            vault_cwd,
            carries: adapter("EVENT"),
            failure: adapter("FAILURE"),
            ssh: adapter("SSH"),
        }
    }

    fn log(&self, session: &str) -> PathBuf {
        self.far_home.join(format!("logs/{session}.jsonl"))
    }

    fn open_mark_path(&self, session: &str) -> PathBuf {
        self.seat
            .folder
            .join(OPEN_TURNS)
            .join(hex::encode(session.as_bytes()))
    }

    fn open_mark_turn(&self, session: &str) -> String {
        let mark = fs::read_to_string(self.open_mark_path(session)).unwrap();
        mark.lines()
            .find_map(|line| line.strip_prefix("turn "))
            .unwrap_or_else(|| panic!("no turn line in open mark:\n{mark}"))
            .to_owned()
    }

    fn hook_with_script(&self, script: &str, verb: &str, event: &Value) -> Ran {
        let _ = fs::remove_file(self.far_home.join("crossed_raw"));
        let path_env = format!("{}:/usr/bin:/bin", self.far_home.display());
        let state_home = self.far_home.join(".local/state");
        let bound = [
            format!("{DOOR_VAR}={}", self.door.at.display()),
            format!("{AS_VAR}={}", self.seat.folder.display()),
            format!("{PLACE_VAR}={}", self.home.place),
            format!("{ROOM_VAR}={}", text(&self.room)),
            "ONEIRON_HARNESS=claude-code".to_owned(),
        ];
        let mut cmd = Command::new("python3");
        cmd.args([
            "-I",
            "-c",
            script,
            "python3",
            "-I",
            "-c",
            &self.ssh,
            "vault-host",
        ])
        .args(&bound)
        .args([ONEIRON, "hook", verb])
        .env_clear()
        .env("HOME", &self.far_home)
        .env("XDG_STATE_HOME", &state_home)
        .env("PATH", &path_env);
        let out = fed(&mut cmd, event.to_string().as_bytes());
        Ran {
            ok: out.status.success(),
            out: String::from_utf8_lossy(&out.stdout).into_owned(),
            err: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }

    fn hook(&self, verb: &str, event: &Value) -> Ran {
        self.hook_with_script(&self.carries, verb, event)
    }

    fn start(&self, session: &str, prompt: &str) -> Ran {
        let event = json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": session,
            "prompt": prompt,
            "transcript_path": self.log(session),
        });
        self.hook("start", &event)
    }

    fn resume(&self, session: &str) -> Ran {
        let event = json!({
            "hook_event_name": "SessionStart",
            "source": "resume",
            "session_id": session,
            "transcript_path": self.log(session),
        });
        self.hook("start", &event)
    }

    /// Real Claude Code `Stop` carries `last_assistant_message` beside `transcript_path`.
    fn stop(&self, session: &str) -> Ran {
        self.stop_with_words(session, "the last words alone")
    }

    fn stop_with_words(&self, session: &str, last_words: &str) -> Ran {
        let event = json!({
            "hook_event_name": "Stop",
            "session_id": session,
            "last_assistant_message": last_words,
            "transcript_path": self.log(session),
        });
        self.hook("end", &event)
    }

    fn stop_without_words(&self, session: &str) -> Ran {
        let event = json!({
            "hook_event_name": "Stop",
            "session_id": session,
            "transcript_path": self.log(session),
        });
        self.hook("end", &event)
    }

    /// Real Claude Code `StopFailure` through `kits/claude/install.py`'s `FAILURE` adapter ->
    /// `tools/m2/session_event.py` -> SSH -> vault.
    fn stop_failure_with_script(&self, script: &str, session: &str) -> Ran {
        let _ = fs::remove_file(self.far_home.join("crossed_raw"));
        let path_env = format!("{}:/usr/bin:/bin", self.far_home.display());
        let state_home = self.far_home.join(".local/state");
        let bound = [
            format!("{DOOR_VAR}={}", self.door.at.display()),
            format!("{AS_VAR}={}", self.seat.folder.display()),
            format!("{PLACE_VAR}={}", self.home.place),
            format!("{ROOM_VAR}={}", text(&self.room)),
            "ONEIRON_HARNESS=claude-code".to_owned(),
        ];
        let event = json!({
            "hook_event_name": "StopFailure",
            "session_id": session,
            "transcript_path": self.log(session),
            "error": "rate_limit_secret",
            "last_assistant_message": "private_failure_words",
        });
        let mut cmd = Command::new("python3");
        cmd.args([
            "-I",
            "-c",
            &self.failure,
            "python3",
            "-I",
            "-c",
            script,
            "python3",
            "-I",
            "-c",
            &self.ssh,
            "vault-host",
        ])
        .args(&bound)
        .args([ONEIRON, "hook", "end"])
        .env_clear()
        .env("HOME", &self.far_home)
        .env("XDG_STATE_HOME", &state_home)
        .env("PATH", &path_env);
        let out = fed(&mut cmd, event.to_string().as_bytes());
        Ran {
            ok: out.status.success(),
            out: String::from_utf8_lossy(&out.stdout).into_owned(),
            err: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }

    fn stop_failure(&self, session: &str) -> Ran {
        self.stop_failure_with_script(&self.carries, session)
    }

    fn set_ssh_fail(&self, spec: Option<&str>) {
        let path = self.far_home.join("ssh_fail");
        match spec {
            Some(s) => fs::write(path, s).unwrap(),
            None => {
                let _ = fs::remove_file(path);
            }
        }
    }

    fn note(&self, session: &str, title: &str) -> String {
        let words = note("observation", title, "It is so", &[]);
        let words = with(&words, json!({"source": "Observed"})).to_string();
        let mut write = self.home.program();
        write
            .env(DOOR_VAR, &self.home.seats)
            .env(SESSION_VAR, session);
        write.arg("--as").arg(&self.seat.folder);
        write.args(["call", "notes.create", &words, "--place"]);
        write.arg(self.home.place.to_string());
        let made: Value = serde_json::from_str(&said(write.output().unwrap())).unwrap();
        format!("observation {}", text(&made["output"]["note"]))
    }

    fn direct_framed(&self, verb: &str, body: &Value) -> Ran {
        let framed = frame_carried(body);
        let mut cmd = Command::new(ONEIRON);
        cmd.arg("--as")
            .arg(&self.seat.folder)
            .args(["hook", verb])
            .current_dir(&self.vault_cwd)
            .env_clear()
            .env("HOME", "/")
            .env("PATH", "/usr/bin:/bin")
            .env(DOOR_VAR, &self.door.at)
            .env(PLACE_VAR, self.home.place.to_string())
            .env(ROOM_VAR, text(&self.room))
            .env("SSH_CONNECTION", "10.0.0.7 5 10.0.0.1 22");
        let out = fed(&mut cmd, framed.as_bytes());
        Ran {
            ok: out.status.success(),
            out: String::from_utf8_lossy(&out.stdout).into_owned(),
            err: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }

    fn crossed(&self) -> Vec<(Vec<String>, String, Value)> {
        let raw = fs::read_to_string(self.far_home.join("crossed_raw")).unwrap();
        raw.lines()
            .map(|line| {
                let (argv, framed): (Vec<String>, String) = serde_json::from_str(line).unwrap();
                let body = verify_frame(&framed);
                (argv, framed, body)
            })
            .collect()
    }

    fn kit_mark_file(&self, session: &str) -> Option<(PathBuf, Value)> {
        let seats = self
            .far_home
            .join(".local/state/oneiron")
            .join(SESSION_LOGS);
        let seat_dir = fs::read_dir(seats).ok()?.next()?.ok()?.path();
        for entry in fs::read_dir(seat_dir).ok()?.flatten() {
            let path = entry.path();
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            let Ok(val) = serde_json::from_slice::<Value>(&bytes) else {
                continue;
            };
            if val["session"] == session {
                return Some((path, val));
            }
        }
        None
    }

    fn turn(&self, turn_id: &str) -> (String, String) {
        let read = json!({"room": self.room, "turn": turn_id});
        let turn = self.home.owner("talk.read.turn", read)["turn"].take();
        let end = text(&turn["end"]).to_owned();
        let words: String = turn["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| text(&m["text"]))
            .collect::<Vec<_>>()
            .join("\n");
        (end, words)
    }

    fn turns(&self) -> Vec<Value> {
        let args = json!({"room": self.room, "after": null, "rows": 200, "order": "OldestFirst"});
        let mut page = self.home.owner("talk.read.room", args);
        serde_json::from_value(page["turns"].take()).unwrap()
    }

    fn assert_no_far_leak(
        &self,
        crossed: &[(Vec<String>, String, Value)],
        forbidden_argv: &[&str],
    ) {
        let far_path = self.far_home.display().to_string();
        for (argv, framed, _) in crossed {
            assert!(
                !framed.contains(&far_path),
                "far folder crossed on wire: {framed}"
            );
            // argv[0] is the stand-in `ssh` path itself; check every argument passed to ssh.
            let args = argv[1..].concat();
            assert!(!args.contains(&far_path), "far folder in argv: {argv:?}");
            for word in forbidden_argv {
                assert!(
                    !args.contains(word),
                    "log word {word:?} in command argv: {argv:?}"
                );
            }
        }
    }
}

#[test]
fn dropping_the_far_box_stops_the_import_listener() {
    let far = FarBox::new();
    let imports = Arc::downgrade(&far.door.imports);
    drop(far);
    assert!(imports.upgrade().is_none(), "import listener still running");
}

/// Row 5 (f): a long far log (> 512 KiB) whose turn went on across a second start carries the
/// stretch from at least the earliest start's byte with its byte offset and total log length; the
/// room turn holds every word since the first ask's place and leaves older filler rows behind.
#[test]
fn a_long_far_log_that_went_on_holds_every_word_since_the_first_asks_place() {
    let box_ = FarBox::new();
    let s = "far-long-went-on";
    let log = box_.log(s);

    let prior = long_filler(s);
    assert!(prior.len() > PIECE, "len={}", prior.len());
    fs::write(&log, &prior).unwrap();

    // First ask: opens the turn at `prior.len()`, records `open_from` in kit mark, sends no bytes.
    let ran = box_.start(s, "carry the timber");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let start1_crossed = box_.crossed();
    assert_eq!(start1_crossed.len(), 1);
    assert_eq!(start1_crossed[0].2["session_log"], json!([]));
    assert_eq!(
        start1_crossed[0].2["session_log_name"],
        json!(format!("{s}.jsonl"))
    );
    assert_eq!(start1_crossed[0].2["session_log_bytes"], json!(prior.len()));
    assert!(start1_crossed[0].2.get("session_exchange").is_none());
    box_.assert_no_far_leak(&start1_crossed, &["timber", "barley"]);
    let turn_id = box_.open_mark_turn(s);
    let (_, kit_mark) = box_.kit_mark_file(s).unwrap();
    assert_eq!(kit_mark["open_from"], json!(prior.len()));

    // First ask's exchange written, then `--goes-on` (`SessionStart` resume) extends the open turn.
    let first_part = exchange(s, "carry the timber", "first beam lifted");
    let mid = prior.clone() + &first_part;
    fs::write(&log, &mid).unwrap();
    let ran = box_.resume(s);
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let open_mark = fs::read_to_string(box_.open_mark_path(s)).unwrap();
    assert!(
        open_mark
            .lines()
            .any(|l| l == format!("went on log far {} {s}.jsonl", mid.len())),
        "{open_mark}"
    );
    // Kit mark STILL keeps the earliest start's byte length (`prior.len()`).
    let (_, kit_mark) = box_.kit_mark_file(s).unwrap();
    assert_eq!(kit_mark["open_from"], json!(prior.len()));

    // Second exchange in the same turn, then Stop on the > 512 KiB log.
    let second_part = exchange(s, "keep going", "second beam set");
    let whole = mid + &second_part;
    fs::write(&log, &whole).unwrap();
    let ran = box_.stop(s);
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");

    let end_crossed = box_.crossed();
    assert!(end_crossed.len() >= 2, "expected turn-first + pieces");
    let turn_event = &end_crossed[0].2;
    // F3 compatibility: `session_log` stays `{"deferred": true}`, `session_exchange` stays base64.
    assert_eq!(turn_event["session_log"], json!({"deferred": true}));
    assert_eq!(turn_event["session_log_name"], json!(format!("{s}.jsonl")));
    assert_eq!(turn_event["session_log_bytes"], json!(whole.len()));
    assert_eq!(turn_event["session_exchange_offset"], json!(prior.len()));
    let carried_bytes = b64_decode(turn_event["session_exchange"].as_str().unwrap());
    assert_eq!(carried_bytes, whole.as_bytes()[prior.len()..]);
    box_.assert_no_far_leak(&end_crossed, &["barley", "first beam", "second beam"]);

    let (end_state, words) = box_.turn(&turn_id);
    assert_eq!(end_state, "Complete", "{words}");
    assert!(
        words.contains("first beam lifted") && words.contains("second beam set"),
        "long went-on room turn must hold every word since the first ask's place:\n{words}"
    );
    assert!(
        !words.contains("older filler reply"),
        "older filler rows before the first ask's place must not enter the turn:\n{words}"
    );
    assert!(!box_.open_mark_path(s).exists());
    // Kit mark cleared `open_from` once the end handed over.
    let (_, kit_mark) = box_.kit_mark_file(s).unwrap();
    assert!(kit_mark.get("open_from").is_none(), "{kit_mark}");
    let kept = box_.door.kept("claude-code", s);
    assert!(kept.bytes == whole.as_bytes());
    assert!(kept.links.contains(&(text(&box_.room).to_owned(), turn_id)));
}

/// Row 5 (g): a far turn cut by a later ask carries the stretch from the earliest start to now
/// (when <= one piece) with its byte offset, and the vault closes the cut turn with only its own
/// words via the one walker — including across consecutive cuts — without reading any local file
/// of that name (F4).
#[test]
fn a_far_turn_cut_by_a_later_ask_keeps_its_words() {
    let box_ = FarBox::new();
    let s = "far-cut-keeps-words";
    let log = box_.log(s);

    // F4: plant a decoy file of the far log's name on the vault's machine.
    let far_name = format!("{s}.jsonl");
    let canary = exchange(s, "cut the oak", "VAULT_PLANTED_CANARY_NEVER_READ");
    fs::write(box_.vault_cwd.join(&far_name), &canary).unwrap();
    fs::write(box_.seat.folder.join(&far_name), &canary).unwrap();

    // Earlier finished exchange already in the far log before turn 1 starts.
    let older = exchange(s, "older before cut", "older reply");
    fs::write(&log, &older).unwrap();

    // Start 1: opens turn 1 at `older.len()`, sends no bytes of the log.
    let ran = box_.start(s, "cut the oak");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let turn_1 = box_.open_mark_turn(s);
    let (_, kit_mark) = box_.kit_mark_file(s).unwrap();
    assert_eq!(kit_mark["open_from"], json!(older.len()));

    // Turn 1 writes its partial answer, then Start 2 cuts it (no Stop fired).
    let turn1_bytes = exchange(s, "cut the oak", "sawed halfway through");
    let after_1 = older.clone() + &turn1_bytes;
    fs::write(&log, &after_1).unwrap();
    let ran = box_.start(s, "plane the pine");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let turn_2 = box_.open_mark_turn(s);
    let start2_crossed = box_.crossed();
    let start2_event = &start2_crossed[0].2;
    assert_eq!(start2_event["session_log"], json!([]));
    assert_eq!(start2_event["session_log_name"], json!(far_name));
    assert_eq!(start2_event["session_log_bytes"], json!(after_1.len()));
    assert_eq!(start2_event["session_exchange_offset"], json!(older.len()));
    assert_eq!(
        b64_decode(start2_event["session_exchange"].as_str().unwrap()),
        after_1.as_bytes()[older.len()..]
    );
    box_.assert_no_far_leak(&start2_crossed, &["sawed", "older reply"]);

    let (end_1, words_1) = box_.turn(&turn_1);
    assert_eq!(end_1, "Incomplete", "{words_1}");
    assert!(words_1.contains(CUT), "{words_1}");
    assert!(
        words_1.contains("sawed halfway through"),
        "cut far turn must keep its words:\n{words_1}"
    );
    assert!(
        !words_1.contains("older reply") && !words_1.contains("VAULT_PLANTED_CANARY"),
        "cut turn must keep only its own words and never read a planted vault file:\n{words_1}"
    );
    // Kit mark keeps the earliest start (`older.len()`) until an end hands over.
    let (_, kit_mark) = box_.kit_mark_file(s).unwrap();
    assert_eq!(kit_mark["open_from"], json!(older.len()));

    // Turn 2 writes its partial answer, then Start 3 cuts turn 2: walker uses turn 2's own place
    // (`after_1.len()`), keeping only turn 2's words and leaving turn 1's words behind.
    let turn2_bytes = exchange(s, "plane the pine", "shavings curled");
    let after_2 = after_1.clone() + &turn2_bytes;
    fs::write(&log, &after_2).unwrap();
    let ran = box_.start(s, "oil the bench");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let turn_3 = box_.open_mark_turn(s);
    let (end_2, words_2) = box_.turn(&turn_2);
    assert_eq!(end_2, "Incomplete", "{words_2}");
    assert!(words_2.contains(CUT), "{words_2}");
    assert!(
        words_2.contains("shavings curled"),
        "second cut turn must keep its own words:\n{words_2}"
    );
    assert!(
        !words_2.contains("sawed halfway through") && !words_2.contains("VAULT_PLANTED_CANARY"),
        "second cut turn must not include turn 1's words:\n{words_2}"
    );

    // Turn 3 ends normally and clears `open_from`.
    let after_3 = after_2 + &exchange(s, "oil the bench", "bench oiled");
    fs::write(&log, &after_3).unwrap();
    let ran = box_.stop(s);
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let (end_3, words_3) = box_.turn(&turn_3);
    assert_eq!(end_3, "Complete", "{words_3}");
    assert!(words_3.contains("bench oiled"), "{words_3}");
    let (_, kit_mark) = box_.kit_mark_file(s).unwrap();
    assert!(kit_mark.get("open_from").is_none(), "{kit_mark}");
}

/// Row 5 (h, first half): when the stretch from the earliest start to a cutting far start exceeds
/// one piece (> 512 KiB), the start carries no stretch (no bytes of the log in the start event),
/// the cut turn keeps no words in the room (as today), and recovery still keeps the full log.
#[test]
fn a_stretch_over_one_piece_at_a_far_start_ends_as_today() {
    let box_ = FarBox::new();
    let s = "far-over-piece-start";
    let log = box_.log(s);

    // Start 1: empty log (0 bytes) -> kit mark sets `open_from: 0`.
    let ran = box_.start(s, "haul the stone");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let turn_1 = box_.open_mark_turn(s);
    let (_, kit_mark) = box_.kit_mark_file(s).unwrap();
    assert_eq!(kit_mark["open_from"], json!(0));

    // Turn 1 writes > PIECE (512 KiB) of output before Start 2 cuts it.
    let big = exchange(s, "haul the stone", &"granite ".repeat(70_000));
    assert!(big.len() > PIECE, "len={}", big.len());
    fs::write(&log, &big).unwrap();

    let ran = box_.start(s, "stack the stone");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let crossed = box_.crossed();
    let start2_event = &crossed[0].2;
    assert_eq!(start2_event["session_log"], json!([]));
    assert_eq!(
        start2_event["session_log_name"],
        json!(format!("{s}.jsonl"))
    );
    assert_eq!(start2_event["session_log_bytes"], json!(big.len()));
    assert!(
        start2_event.get("session_exchange").is_none()
            && start2_event.get("session_exchange_offset").is_none(),
        "stretch over one piece must not ride on start: {start2_event}"
    );
    assert!(
        !crossed[0].1.contains("granite"),
        "log bytes must not cross inside over-piece start frame"
    );
    box_.assert_no_far_leak(&crossed, &["granite"]);

    let (end_1, words_1) = box_.turn(&turn_1);
    assert_eq!(end_1, "Incomplete", "{words_1}");
    assert!(words_1.contains(CUT), "{words_1}");
    assert!(
        !words_1.contains("granite"),
        "cut turn over one piece must keep no words in the room:\n{words_1}"
    );
    // Kit mark still remembers earliest start 0, and recovery handed over the full log.
    let (_, kit_mark) = box_.kit_mark_file(s).unwrap();
    assert_eq!(kit_mark["open_from"], json!(0));
    let kept = box_.door.kept("claude-code", s);
    assert!(kept.bytes == big.as_bytes());
    assert!(kept.links.contains(&(text(&box_.room).to_owned(), turn_1)));
}

/// Row 5 (h, second half): a carried stretch whose byte offset begins strictly after the open
/// mark's place (or whose offset + length does not fit the total log length, F2) has no place and
/// ends as today (Rule C on end, never cuts; no words on a cut start), contrasted with a stretch
/// beginning at the mark's place which does use place.
#[test]
fn a_stretch_that_begins_after_the_marks_place_ends_as_today() {
    let box_ = FarBox::new();
    let place_pos: usize = 400;

    // 1. END with offset > mark's place: treated as NO PLACE (Rule C leaves open mark untouched).
    let sa = "far-after-end";
    let ran = box_.direct_framed(
        "start",
        &json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": sa,
            "prompt": "first ask",
            "session_log": [],
            "session_log_name": format!("{sa}.jsonl"),
            "session_log_bytes": place_pos,
        }),
    );
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let mark_a_before = fs::read_to_string(box_.open_mark_path(sa)).unwrap();
    let turn_a = box_.open_mark_turn(sa);
    let stretch_a = exchange(sa, "first ask", "partial") + &exchange(sa, "other ask", "other one");
    let offset_after = place_pos + 100;
    let ran = box_.direct_framed(
        "end",
        &json!({
            "hook_event_name": "Stop",
            "session_id": sa,
            "session_log": {"deferred": true},
            "session_log_name": format!("{sa}.jsonl"),
            "session_log_bytes": offset_after + stretch_a.len(),
            "session_exchange": b64_encode(stretch_a.as_bytes()),
            "session_exchange_offset": offset_after,
        }),
    );
    assert!(
        ran.ok && ran.err.contains("has no open turn of its own"),
        "{ran:?}"
    );
    assert_eq!(
        fs::read_to_string(box_.open_mark_path(sa)).unwrap(),
        mark_a_before,
        "stretch starting after mark's place must leave open mark untouched (never cut)"
    );
    assert_eq!(box_.turn(&turn_a).0, "Incomplete");
    assert!(box_.turns().iter().any(|t| {
        t["turn"].as_str() != Some(turn_a.as_str())
            && t["messages"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|m| m["text"].as_str())
                .collect::<String>()
                .contains("other one")
    }));

    // 2. Control END with offset == mark's place: same log content DOES tie by place and records
    // `cut ` on the open mark (proving the vault uses the offset and enforces `offset <= place`).
    let sb = "far-at-place-end";
    let ran = box_.direct_framed(
        "start",
        &json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": sb,
            "prompt": "first ask",
            "session_log": [],
            "session_log_name": format!("{sb}.jsonl"),
            "session_log_bytes": place_pos,
        }),
    );
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let stretch_b = exchange(sb, "first ask", "partial") + &exchange(sb, "other ask", "other two");
    let ran = box_.direct_framed(
        "end",
        &json!({
            "hook_event_name": "Stop",
            "session_id": sb,
            "session_log": {"deferred": true},
            "session_log_name": format!("{sb}.jsonl"),
            "session_log_bytes": place_pos + stretch_b.len(),
            "session_exchange": b64_encode(stretch_b.as_bytes()),
            "session_exchange_offset": place_pos,
        }),
    );
    assert!(
        ran.ok && ran.err.contains("has no open turn of its own"),
        "{ran:?}"
    );
    let mark_b_after = fs::read_to_string(box_.open_mark_path(sb)).unwrap();
    assert!(
        mark_b_after.lines().any(|l| l.starts_with("cut ")),
        "control stretch at mark's place must record cut:\n{mark_b_after}"
    );
    assert!(
        !mark_b_after.lines().any(|l| l.starts_with("cut-log ")),
        "far cut must never write a cut-log disk path:\n{mark_b_after}"
    );

    // 3. F2: inconsistent offset + len != total on END -> treated as NO PLACE (leaves mark untouched).
    let sc = "far-bad-total-end";
    let ran = box_.direct_framed(
        "start",
        &json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": sc,
            "prompt": "first ask",
            "session_log": [],
            "session_log_name": format!("{sc}.jsonl"),
            "session_log_bytes": place_pos,
        }),
    );
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let mark_c_before = fs::read_to_string(box_.open_mark_path(sc)).unwrap();
    let stretch_c =
        exchange(sc, "first ask", "partial") + &exchange(sc, "other ask", "other three");
    let ran = box_.direct_framed(
        "end",
        &json!({
            "hook_event_name": "Stop",
            "session_id": sc,
            "session_log": {"deferred": true},
            "session_log_name": format!("{sc}.jsonl"),
            "session_log_bytes": place_pos + stretch_c.len() + 7,
            "session_exchange": b64_encode(stretch_c.as_bytes()),
            "session_exchange_offset": place_pos,
        }),
    );
    assert!(
        ran.ok && ran.err.contains("has no open turn of its own"),
        "{ran:?}"
    );
    assert_eq!(
        fs::read_to_string(box_.open_mark_path(sc)).unwrap(),
        mark_c_before,
        "mismatched offset + len != total must leave open mark untouched"
    );

    // 4. START (cut) with offset > mark's place: treated as NO PLACE, closes cut turn with no words.
    let sd = "far-after-start";
    let ran = box_.direct_framed(
        "start",
        &json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": sd,
            "prompt": "first ask",
            "session_log": [],
            "session_log_name": format!("{sd}.jsonl"),
            "session_log_bytes": place_pos,
        }),
    );
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let turn_d = box_.open_mark_turn(sd);
    let stretch_d = exchange(sd, "first ask", "MUST_NOT_BE_GUESSED_AFTER_PLACE");
    let ran = box_.direct_framed(
        "start",
        &json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": sd,
            "prompt": "second ask",
            "session_log": [],
            "session_log_name": format!("{sd}.jsonl"),
            "session_log_bytes": offset_after + stretch_d.len(),
            "session_exchange": b64_encode(stretch_d.as_bytes()),
            "session_exchange_offset": offset_after,
        }),
    );
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let (end_d, words_d) = box_.turn(&turn_d);
    assert_eq!(end_d, "Incomplete", "{words_d}");
    assert!(words_d.contains(CUT), "{words_d}");
    assert!(
        !words_d.contains("MUST_NOT_BE_GUESSED_AFTER_PLACE"),
        "cut start whose stretch begins after mark's place must keep no words:\n{words_d}"
    );
}

/// Row 5 (i): `exchange_tail`'s search for the last prompt runs ONLY where no valid earliest-start
/// number is known; when a number is known (and fits the log), `hand_end` slices directly from that
/// byte without entering `exchange_tail` and emits the byte offset and log length.
#[test]
fn the_far_tail_searches_for_the_last_prompt_only_where_no_number_is_known() {
    let box_ = FarBox::new();

    // 1. NO number is known (no prior start -> no `open_from` in kit mark): `exchange_tail` runs,
    // finds the last prompt, and emits NO byte offset / log name / log bytes.
    let s2 = "far-tail-unknown";
    let log2 = box_.log(s2);
    let whole2 = long_filler(s2) + &exchange(s2, "last ask", "last words only");
    fs::write(&log2, &whole2).unwrap();
    let ran = box_.stop_without_words(s2);
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let crossed2 = box_.crossed();
    let ev2 = &crossed2[0].2;
    assert_eq!(ev2["session_log"], json!({"deferred": true}));
    assert!(
        ev2.get("session_exchange_offset").is_none()
            && ev2.get("session_log_name").is_none()
            && ev2.get("session_log_bytes").is_none(),
        "unknown number must say no byte: {ev2}"
    );
    let tail2 = String::from_utf8(b64_decode(ev2["session_exchange"].as_str().unwrap())).unwrap();
    assert!(
        tail2.contains("last ask") && !tail2.contains("older filler reply"),
        "exchange_tail must search for the last prompt when no number is known:\n{tail2}"
    );
    assert!(box_.turns().iter().any(|t| {
        t["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|m| m["text"].as_str())
            .collect::<String>()
            .contains("last words only")
    }));

    // 2. Number IS known: poison `exchange_tail` so calling it aborts the script; long Stop with
    // TWO prompts after `open_from` must still succeed and carry from the first prompt's byte.
    let s1 = "far-tail-known";
    let log1 = box_.log(s1);
    let prior1 = long_filler(s1);
    fs::write(&log1, &prior1).unwrap();
    let ran = box_.start(s1, "first ask");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let whole1 = prior1.clone()
        + &exchange(s1, "first ask", "first words")
        + &exchange(s1, "second ask", "second words");
    fs::write(&log1, &whole1).unwrap();

    let poisoned = box_.carries.replace(
        "def exchange_tail(data):\n",
        "def exchange_tail(data):\n    raise AssertionError('exchange_tail ran with known open_from')\n",
    );
    assert_ne!(poisoned, box_.carries);
    let ran = box_.hook_with_script(
        &poisoned,
        "end",
        &json!({
            "hook_event_name": "Stop",
            "session_id": s1,
            "last_assistant_message": "second words",
            "transcript_path": log1,
        }),
    );
    assert!(
        ran.ok && !ran.err.contains("AssertionError"),
        "exchange_tail must not run when open_from is known: {ran:?}"
    );
    let crossed1 = box_.crossed();
    let ev1 = &crossed1[0].2;
    assert_eq!(ev1["session_exchange_offset"], json!(prior1.len()));
    assert_eq!(ev1["session_log_name"], json!(format!("{s1}.jsonl")));
    assert_eq!(ev1["session_log_bytes"], json!(whole1.len()));
    let carried1 = b64_decode(ev1["session_exchange"].as_str().unwrap());
    assert_eq!(carried1, whole1.as_bytes()[prior1.len()..]);

    // 3. F2: number does NOT fit (`open_from > len(own_data)` on a long log): falls back to
    // `exchange_tail` and says no byte.
    let s3 = "far-tail-beyond";
    let log3 = box_.log(s3);
    let whole3 = long_filler(s3) + &exchange(s3, "final ask", "final words beyond");
    let larger = whole3.clone() + &"x".repeat(4096);
    fs::write(&log3, &larger).unwrap();
    let ran = box_.start(s3, "final ask");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let turn_3 = box_.open_mark_turn(s3);
    // Shrink log (still > PIECE) so kit's `open_from` exceeds the log's length.
    fs::write(&log3, &whole3).unwrap();
    let ran = box_.stop_without_words(s3);
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let crossed3 = box_.crossed();
    let ev3 = &crossed3[0].2;
    assert!(
        ev3.get("session_exchange_offset").is_none()
            && ev3.get("session_log_name").is_none()
            && ev3.get("session_log_bytes").is_none(),
        "open_from beyond log length must fall back with no byte said: {ev3}"
    );
    let tail3 = String::from_utf8(b64_decode(ev3["session_exchange"].as_str().unwrap())).unwrap();
    assert!(
        tail3.contains("final ask") && !tail3.contains("older filler reply"),
        "{tail3}"
    );
    let (end_3, words_3) = box_.turn(&turn_3);
    assert_eq!(end_3, "Complete", "{words_3}");
    assert!(words_3.contains("final words beyond"), "{words_3}");
}

/// F1 (real Claude Code `Stop` carrying `last_assistant_message`): on a > 512 KiB far log with a
/// known `open_from`, `hand_end` still hands the carried stretch back to `open_from` with its byte
/// offset and log length, so (a) a went-on turn keeps every word since the first ask's place and
/// (b) a dropped-start Stop of equal words ties by place and records `cut ` instead of completing
/// the open turn via Rule C.
#[test]
fn a_real_stop_with_its_last_words_on_a_long_far_log_hands_the_stretch() {
    let box_ = FarBox::new();

    // Part A: went-on turn on a > 512 KiB far log ending with a real Claude Code Stop carrying
    // `last_assistant_message` holds every word since the first ask's place.
    let s = "far-real-stop-went-on";
    let log = box_.log(s);
    let prior = long_filler(s);
    assert!(prior.len() > PIECE, "len={}", prior.len());
    fs::write(&log, &prior).unwrap();

    let ran = box_.start(s, "raise the mast");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let turn_id = box_.open_mark_turn(s);

    let mid = prior.clone() + &exchange(s, "raise the mast", "mast stepped into keel");
    fs::write(&log, &mid).unwrap();
    let ran = box_.resume(s);
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");

    let whole = mid + &exchange(s, "tie the stays", "stays lashed tight");
    fs::write(&log, &whole).unwrap();
    let ran = box_.stop_with_words(s, "stays lashed tight");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");

    let end_crossed = box_.crossed();
    assert!(end_crossed.len() >= 2, "expected turn-first + pieces");
    let turn_event = &end_crossed[0].2;
    assert_eq!(turn_event["session_log"], json!({"deferred": true}));
    assert_eq!(
        turn_event["last_assistant_message"],
        json!("stays lashed tight")
    );
    assert_eq!(turn_event["session_log_name"], json!(format!("{s}.jsonl")));
    assert_eq!(turn_event["session_log_bytes"], json!(whole.len()));
    assert_eq!(turn_event["session_exchange_offset"], json!(prior.len()));
    assert_eq!(
        b64_decode(turn_event["session_exchange"].as_str().unwrap()),
        whole.as_bytes()[prior.len()..]
    );
    box_.assert_no_far_leak(&end_crossed, &["barley", "mast stepped", "stays lashed"]);

    let (end_state, words) = box_.turn(&turn_id);
    assert_eq!(end_state, "Complete", "{words}");
    assert!(
        words.contains("mast stepped into keel") && words.contains("stays lashed tight"),
        "went-on turn must hold every word since the first ask's place:\n{words}"
    );
    assert!(
        !words.contains("older filler reply"),
        "older filler rows before open_from must not enter the turn:\n{words}"
    );
    assert!(!box_.open_mark_path(s).exists());
    let (_, kit_mark) = box_.kit_mark_file(s).unwrap();
    assert!(kit_mark.get("open_from").is_none(), "{kit_mark}");

    // Part B: dropped-start Stop carrying `last_assistant_message` and equal ask words on a
    // > 512 KiB far log must tie by place (`CutsOpen`) and record `cut `, never completing Turn 1.
    let s2 = "far-real-stop-dropped-start";
    let log2 = box_.log(s2);
    let prior2 = long_filler(s2);
    fs::write(&log2, &prior2).unwrap();

    let ran = box_.start(s2, "mend the gate");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let turn_2 = box_.open_mark_turn(s2);

    let whole2 = prior2.clone()
        + &exchange(s2, "mend the gate", "hinge oiled")
        + &exchange(s2, "mend the gate", "dropped start reply");
    fs::write(&log2, &whole2).unwrap();
    let ran = box_.stop_with_words(s2, "dropped start reply");
    assert!(
        ran.ok && ran.err.contains("has no open turn of its own"),
        "{ran:?}"
    );

    let (end_2, words_2) = box_.turn(&turn_2);
    assert_eq!(
        end_2, "Incomplete",
        "dropped-start real Stop must not complete Turn 1:\n{words_2}"
    );
    assert!(!words_2.contains("dropped start reply"), "{words_2}");
    let mark_2 = fs::read_to_string(box_.open_mark_path(s2)).unwrap();
    assert!(
        mark_2.lines().any(|l| l.starts_with("cut ")),
        "dropped-start real Stop must record cut on Turn 1's mark:\n{mark_2}"
    );
}

/// F1 (`StopFailure` carrying `unread` via `kits/claude/install.py`'s `FAILURE` adapter, plus raw
/// `StopFailure` reaching `resumed.rs:1260-1267`): on a > 512 KiB far log with a known number, the
/// carried stretch goes despite `unread` in `SAID`, and the vault ties by place across late
/// (`BeforePlace`), dropped-start (`CutsOpen`), and own (`CompletesOpen`) failures.
#[test]
fn a_stop_failure_on_a_long_far_log_hands_the_stretch_and_ties_by_place() {
    let box_ = FarBox::new();

    // Arm 1: late `StopFailure` (asks only before `open_from`) ties by place (`BeforePlace` ->
    // `OwnTurnOnly`), leaves Turn 1 open and untouched, and steals no note.
    let s1 = "far-stop-failure-late";
    let log1 = box_.log(s1);
    let prior1 = long_filler(s1);
    fs::write(&log1, &prior1).unwrap();
    let ran = box_.start(s1, "check the sluice");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let turn_1 = box_.open_mark_turn(s1);
    let note_1 = box_.note(s1, "Sluice note");
    let mark_1_before = fs::read_to_string(box_.open_mark_path(s1)).unwrap();

    let ran = box_.stop_failure(s1);
    assert!(
        ran.ok
            && ran.err.contains(TRANSCRIPT_UNREAD)
            && ran.err.contains("has no open turn of its own"),
        "{ran:?}"
    );
    let crossed1 = box_.crossed();
    let ev1 = &crossed1[0].2;
    assert_eq!(ev1["session_log"], json!({"deferred": true}));
    assert_eq!(ev1["unread"], json!("Claude Code reported StopFailure"));
    assert_eq!(ev1["session_log_name"], json!(format!("{s1}.jsonl")));
    assert_eq!(ev1["session_log_bytes"], json!(prior1.len()));
    assert_eq!(ev1["session_exchange_offset"], json!(prior1.len()));
    assert!(ev1.get("session_exchange").is_some());
    assert!(
        !crossed1[0].1.contains("rate_limit_secret")
            && !crossed1[0].1.contains("private_failure_words"),
        "FAILURE adapter must strip private failure details"
    );
    box_.assert_no_far_leak(&crossed1, &["barley", "rate_limit_secret"]);

    assert_eq!(box_.turn(&turn_1).0, "Incomplete");
    assert_eq!(
        fs::read_to_string(box_.open_mark_path(s1)).unwrap(),
        mark_1_before,
        "late StopFailure must leave open mark untouched"
    );
    let late_fail_turn = box_
        .turns()
        .into_iter()
        .find(|t| {
            t["turn"].as_str() != Some(turn_1.as_str())
                && t["messages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|m| m["text"].as_str())
                    .collect::<String>()
                    .contains("Claude Code reported StopFailure")
        })
        .expect("late StopFailure must post its own turn");
    let late_fail_words: String = late_fail_turn["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !late_fail_words.contains(&note_1) && !late_fail_words.contains(WROTE),
        "late StopFailure must book no note of the open turn:\n{late_fail_words}"
    );

    // Arm 2: dropped-start `StopFailure` (second ask after `open_from`) cuts Turn 2 (`CutsOpen`),
    // records `cut ` on its open mark, and does not close Turn 2.
    let s2 = "far-stop-failure-cut";
    let log2 = box_.log(s2);
    let prior2 = long_filler(s2);
    fs::write(&log2, &prior2).unwrap();
    let ran = box_.start(s2, "check the sluice");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let turn_2 = box_.open_mark_turn(s2);
    let whole2 = prior2.clone()
        + &exchange(s2, "check the sluice", "sluice half checked")
        + &exchange(s2, "check the mill", "mill starting");
    fs::write(&log2, &whole2).unwrap();

    let ran = box_.stop_failure(s2);
    assert!(
        ran.ok
            && ran.err.contains(TRANSCRIPT_UNREAD)
            && ran.err.contains("has no open turn of its own"),
        "{ran:?}"
    );
    assert_eq!(box_.turn(&turn_2).0, "Incomplete");
    let mark_2_after = fs::read_to_string(box_.open_mark_path(s2)).unwrap();
    assert!(
        mark_2_after.lines().any(|l| l.starts_with("cut ")),
        "dropped-start StopFailure must record cut:\n{mark_2_after}"
    );
    assert!(
        !mark_2_after.lines().any(|l| l.starts_with("cut-log ")),
        "far StopFailure cut must write no local cut-log path:\n{mark_2_after}"
    );

    // Arm 3: own `StopFailure` at place (even with a half-written JSON tail from a crash) closes
    // Turn 3 as `Incomplete` with `UNREAD` and clears the open mark.
    let s3 = "far-stop-failure-own";
    let log3 = box_.log(s3);
    let prior3 = long_filler(s3);
    fs::write(&log3, &prior3).unwrap();
    let ran = box_.start(s3, "check the dam");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let turn_3 = box_.open_mark_turn(s3);
    let whole3 = prior3.clone()
        + &exchange(s3, "check the dam", "dam half checked")
        + "{\"type\":\"assistant\",\"message\":";
    fs::write(&log3, &whole3).unwrap();

    let ran = box_.stop_failure(s3);
    assert!(ran.ok && ran.err.contains(TRANSCRIPT_UNREAD), "{ran:?}");
    let (end_3, words_3) = box_.turn(&turn_3);
    assert_eq!(end_3, "Incomplete", "{words_3}");
    assert!(
        words_3.contains(UNREAD) && words_3.contains("Claude Code reported StopFailure"),
        "{words_3}"
    );
    assert!(
        !words_3.contains("rate_limit_secret") && !words_3.contains("private_failure_words"),
        "{words_3}"
    );
    assert!(!box_.open_mark_path(s3).exists());
    let (_, kit_mark_3) = box_.kit_mark_file(s3).unwrap();
    assert!(kit_mark_3.get("open_from").is_none(), "{kit_mark_3}");
    assert_eq!(box_.door.kept("claude-code", s3).bytes, whole3.as_bytes());

    // Arm 4: raw `StopFailure` carrying `hook_event_name: "StopFailure"` + `unread` through
    // `session_event.py` exercises `hosts/node/src/hook/resumed.rs:1260-1267` end-to-end.
    let s4 = "far-stop-failure-raw";
    let log4 = box_.log(s4);
    let prior4 = long_filler(s4);
    fs::write(&log4, &prior4).unwrap();
    let ran = box_.start(s4, "check the weir");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let turn_4 = box_.open_mark_turn(s4);
    let whole4 = prior4.clone()
        + &exchange(s4, "check the weir", "weir half checked")
        + &exchange(s4, "check the lock", "lock starting");
    fs::write(&log4, &whole4).unwrap();

    let ran = box_.hook(
        "end",
        &json!({
            "hook_event_name": "StopFailure",
            "session_id": s4,
            "error": "overloaded",
            "unread": "StopFailure: overloaded",
            "transcript_path": log4,
        }),
    );
    assert!(
        ran.ok
            && ran.err.contains(TRANSCRIPT_UNREAD)
            && ran.err.contains("has no open turn of its own"),
        "{ran:?}"
    );
    assert_eq!(box_.turn(&turn_4).0, "Incomplete");
    let mark_4_after = fs::read_to_string(box_.open_mark_path(s4)).unwrap();
    assert!(
        mark_4_after.lines().any(|l| l.starts_with("cut ")),
        "raw StopFailure must reach resumed.rs CarriedStretch and record cut:\n{mark_4_after}"
    );
}

/// F1's unknown-number `SAID` guard + F2' / F3': when no fitting `open_from` number is known
/// (no prior start, or `open_from > len(own_data)`), an end carrying `last_assistant_message` or
/// `unread` skips `exchange_tail` and emits no stretch/place keys; and when `exchange_parts` is
/// present even with a known number, no stretch is added.
#[test]
fn a_far_end_with_words_and_no_number_ends_as_today() {
    let box_ = FarBox::new();
    let poisoned = box_.carries.replace(
        "def exchange_tail(data):\n",
        "def exchange_tail(data):\n    raise AssertionError('exchange_tail ran with SAID present')\n",
    );
    assert_ne!(poisoned, box_.carries);

    // 1. No prior start (`open_from` unknown), real `Stop` with `last_assistant_message` on > 512 KiB log.
    let s1 = "far-no-num-stop-words";
    let log1 = box_.log(s1);
    let whole1 = long_filler(s1) + &exchange(s1, "sweep the yard", "yard swept clean");
    fs::write(&log1, &whole1).unwrap();
    let ran = box_.hook_with_script(
        &poisoned,
        "end",
        &json!({
            "hook_event_name": "Stop",
            "session_id": s1,
            "last_assistant_message": "only the summary words",
            "transcript_path": log1,
        }),
    );
    assert!(
        ran.ok && ran.err.is_empty(),
        "unknown-number Stop with words must skip exchange_tail: {ran:?}"
    );
    let crossed1 = box_.crossed();
    let ev1 = &crossed1[0].2;
    assert_eq!(ev1["session_log"], json!({"deferred": true}));
    assert_eq!(
        ev1["last_assistant_message"],
        json!("only the summary words")
    );
    assert!(
        ev1.get("session_exchange").is_none()
            && ev1.get("session_exchange_offset").is_none()
            && ev1.get("session_log_name").is_none()
            && ev1.get("session_log_bytes").is_none(),
        "unknown number with SAID must emit no stretch/place keys: {ev1}"
    );
    assert!(box_.turns().iter().any(|t| {
        t["end"] == "Complete"
            && t["messages"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|m| m["text"].as_str())
                .collect::<String>()
                .contains("only the summary words")
    }));
    assert_eq!(box_.door.kept("claude-code", s1).bytes, whole1.as_bytes());

    // 2. No prior start (`open_from` unknown), `StopFailure` carrying `unread` via `FAILURE`.
    let s2 = "far-no-num-stop-failure";
    let log2 = box_.log(s2);
    let whole2 = long_filler(s2) + &exchange(s2, "lock the shed", "partial");
    fs::write(&log2, &whole2).unwrap();
    let ran = box_.stop_failure_with_script(&poisoned, s2);
    assert!(
        ran.ok && ran.err.contains(TRANSCRIPT_UNREAD) && !ran.err.contains("AssertionError"),
        "unknown-number StopFailure must skip exchange_tail: {ran:?}"
    );
    let crossed2 = box_.crossed();
    let ev2 = &crossed2[0].2;
    assert_eq!(ev2["session_log"], json!({"deferred": true}));
    assert_eq!(ev2["unread"], json!("Claude Code reported StopFailure"));
    assert!(
        ev2.get("session_exchange").is_none()
            && ev2.get("session_exchange_offset").is_none()
            && ev2.get("session_log_name").is_none()
            && ev2.get("session_log_bytes").is_none(),
        "unknown number StopFailure must emit no stretch/place keys: {ev2}"
    );
    assert_eq!(box_.door.kept("claude-code", s2).bytes, whole2.as_bytes());

    // 3. Number does not fit (`open_from > len(own_data)`) with `last_assistant_message` (F2').
    let s3 = "far-beyond-stop-words";
    let log3 = box_.log(s3);
    let whole3 = long_filler(s3) + &exchange(s3, "latch the barn", "barn latched");
    let larger3 = whole3.clone() + &"z".repeat(4096);
    fs::write(&log3, &larger3).unwrap();
    let ran = box_.start(s3, "latch the barn");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let turn_3 = box_.open_mark_turn(s3);
    fs::write(&log3, &whole3).unwrap();
    let ran = box_.hook_with_script(
        &poisoned,
        "end",
        &json!({
            "hook_event_name": "Stop",
            "session_id": s3,
            "last_assistant_message": "barn latched summary",
            "transcript_path": log3,
        }),
    );
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let crossed3 = box_.crossed();
    let ev3 = &crossed3[0].2;
    assert!(
        ev3.get("session_exchange").is_none()
            && ev3.get("session_exchange_offset").is_none()
            && ev3.get("session_log_name").is_none()
            && ev3.get("session_log_bytes").is_none(),
        "out-of-range open_from with SAID must emit no stretch/place keys: {ev3}"
    );
    let (end_3, words_3) = box_.turn(&turn_3);
    assert_eq!(end_3, "Complete", "{words_3}");
    assert!(words_3.contains("barn latched summary"), "{words_3}");

    // 4. `exchange_parts` present with a known number: stretch is not added, parts stand alone.
    let s4 = "far-known-exchange-parts";
    let log4 = box_.log(s4);
    let prior4 = long_filler(s4);
    fs::write(&log4, &prior4).unwrap();
    let ran = box_.start(s4, "count the crates");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let turn_4 = box_.open_mark_turn(s4);
    let whole4 = prior4 + &exchange(s4, "count the crates", "from transcript");
    fs::write(&log4, &whole4).unwrap();
    let ran = box_.hook_with_script(
        &poisoned,
        "end",
        &json!({
            "hook_event_name": "Stop",
            "session_id": s4,
            "exchange_parts": [{"type": "text", "text": "twelve crates counted"}],
            "transcript_path": log4,
        }),
    );
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let crossed4 = box_.crossed();
    let ev4 = &crossed4[0].2;
    assert!(
        ev4.get("session_exchange").is_none()
            && ev4.get("session_exchange_offset").is_none()
            && ev4.get("session_log_name").is_none()
            && ev4.get("session_log_bytes").is_none(),
        "exchange_parts must not carry session_exchange: {ev4}"
    );
    let (end_4, words_4) = box_.turn(&turn_4);
    assert_eq!(end_4, "Complete", "{words_4}");
    assert!(words_4.contains("twelve crates counted"), "{words_4}");
}

/// F2: a carried stretch starting at `from > 0` whose log has asks only before `from` and none at
/// or after `begins` is judged as `BeforePlace` (just like its whole log), never `NoInputs`: the
/// new open turn is not completed, its open mark stays untouched, and the late end books no note.
#[test]
fn a_carried_stretch_with_asks_only_before_its_start_is_judged_as_its_whole_log() {
    let box_ = FarBox::new();

    // Case A: long far log (> 512 KiB) with asks only before `from`, a new open turn of EQUAL ask
    // words opened at `prior.len()`, a trailing assistant row appended after `begins` (zero user
    // asks in `[from, len)`), and a late real Stop carrying `last_assistant_message`.
    let s1 = "far-before-place-long";
    let log1 = box_.log(s1);
    let prior1 = long_filler(s1);
    assert!(prior1.len() > PIECE, "len={}", prior1.len());
    fs::write(&log1, &prior1).unwrap();

    let ran = box_.start(s1, "fill the sacks");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let turn_1 = box_.open_mark_turn(s1);
    let note_1 = box_.note(s1, "Open turn sack note");
    let mark_1_before = fs::read_to_string(box_.open_mark_path(s1)).unwrap();

    let trailing = json!({
        "type": "assistant",
        "sessionId": s1,
        "message": {"role": "assistant", "content": [{"type": "text", "text": "trailing from earlier turn"}]}
    })
    .to_string()
        + "\n";
    fs::write(&log1, prior1.clone() + &trailing).unwrap();

    let ran = box_.stop_with_words(s1, "trailing from earlier turn");
    assert!(
        ran.ok && ran.err.contains("has no open turn of its own"),
        "late Stop with asks only before stretch start must not complete the new open turn: {ran:?}"
    );
    let crossed1 = box_.crossed();
    assert_eq!(
        crossed1[0].2["session_exchange_offset"],
        json!(prior1.len())
    );
    assert_eq!(
        b64_decode(crossed1[0].2["session_exchange"].as_str().unwrap()),
        trailing.as_bytes()
    );

    let (end_1, words_1) = box_.turn(&turn_1);
    assert_eq!(
        end_1, "Incomplete",
        "new open turn must stay Incomplete:\n{words_1}"
    );
    assert!(!words_1.contains("trailing from earlier turn"), "{words_1}");
    assert_eq!(
        fs::read_to_string(box_.open_mark_path(s1)).unwrap(),
        mark_1_before,
        "open mark must stay untouched (BeforePlace, not Cut/Closed)"
    );
    let late_turn_1 = box_
        .turns()
        .into_iter()
        .find(|t| {
            t["turn"].as_str() != Some(turn_1.as_str())
                && t["messages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|m| m["text"].as_str())
                    .collect::<String>()
                    .contains("trailing from earlier turn")
        })
        .expect("late Stop must post as its own turn");
    let late_words_1: String = late_turn_1["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !late_words_1.contains(&note_1) && !late_words_1.contains(WROTE),
        "BeforePlace late end must not book open turn's note (`may_book_without_turn == false`):\n{late_words_1}"
    );

    // Control: identical shape on a small far log (whole log, `from == 0`) produces the same result.
    let s_ctrl = "far-before-place-whole-control";
    let log_ctrl = box_.log(s_ctrl);
    let prior_ctrl = exchange(s_ctrl, "fill the sacks", "earlier whole reply");
    fs::write(&log_ctrl, &prior_ctrl).unwrap();
    let ran = box_.start(s_ctrl, "fill the sacks");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let turn_ctrl = box_.open_mark_turn(s_ctrl);
    let note_ctrl = box_.note(s_ctrl, "Whole control sack note");
    let mark_ctrl_before = fs::read_to_string(box_.open_mark_path(s_ctrl)).unwrap();
    let trailing_ctrl = json!({
        "type": "assistant",
        "sessionId": s_ctrl,
        "message": {"role": "assistant", "content": [{"type": "text", "text": "trailing whole control"}]}
    })
    .to_string()
        + "\n";
    fs::write(&log_ctrl, prior_ctrl + &trailing_ctrl).unwrap();
    let ran = box_.stop_with_words(s_ctrl, "trailing whole control");
    assert!(
        ran.ok && ran.err.contains("has no open turn of its own"),
        "{ran:?}"
    );
    assert_eq!(box_.turn(&turn_ctrl).0, "Incomplete");
    assert_eq!(
        fs::read_to_string(box_.open_mark_path(s_ctrl)).unwrap(),
        mark_ctrl_before
    );
    let late_ctrl_words: String = box_
        .turns()
        .into_iter()
        .find(|t| {
            t["turn"].as_str() != Some(turn_ctrl.as_str())
                && t["messages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|m| m["text"].as_str())
                    .collect::<String>()
                    .contains("trailing whole control")
        })
        .unwrap()["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!late_ctrl_words.contains(&note_ctrl) && !late_ctrl_words.contains(WROTE));

    // Case B: empty stretch `[begins, begins)` (`from == begins > 0`, `inputs.is_empty()`) with a
    // late `no_words` end (not in `SAID`, isolating F2 directly from F1).
    let s2 = "far-before-place-no-words";
    let log2 = box_.log(s2);
    let prior2 = long_filler(s2);
    fs::write(&log2, &prior2).unwrap();
    let ran = box_.start(s2, "weigh the grain");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let turn_2 = box_.open_mark_turn(s2);
    let note_2 = box_.note(s2, "Grain note");
    let mark_2_before = fs::read_to_string(box_.open_mark_path(s2)).unwrap();

    let ran = box_.hook(
        "end",
        &json!({
            "hook_event_name": "Stop",
            "session_id": s2,
            "no_words": true,
            "transcript_path": log2,
        }),
    );
    assert!(
        ran.ok && ran.err.contains("has no open turn of its own"),
        "late no_words end on empty stretch at from > 0 must not complete Turn 2: {ran:?}"
    );
    let crossed2 = box_.crossed();
    assert_eq!(
        crossed2[0].2["session_exchange_offset"],
        json!(prior2.len())
    );
    assert_eq!(crossed2[0].2["session_exchange"], json!(""));
    assert_eq!(box_.turn(&turn_2).0, "Incomplete");
    assert_eq!(
        fs::read_to_string(box_.open_mark_path(s2)).unwrap(),
        mark_2_before,
        "empty stretch at from > 0 must yield BeforePlace, leaving Turn 2 open and untouched"
    );
    let late_turn_2 = box_
        .turns()
        .into_iter()
        .find(|t| {
            t["turn"].as_str() != Some(turn_2.as_str())
                && t["messages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|m| m["text"].as_str())
                    .collect::<String>()
                    .contains(NO_WORDS)
        })
        .expect("late no_words end must post as its own turn");
    let late_words_2: String = late_turn_2["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!late_words_2.contains(&note_2) && !late_words_2.contains(WROTE));
}

/// F3: `open_from` in the kit mark is cleared ONLY when an end call itself succeeded (`code == 0`,
/// i.e. the vault took the end). A transient SSH drop on call 1 followed by log-only piece uploads
/// succeeding on calls 2+ (long log), or a drop after `session log kept: ` (small log), must keep
/// `open_from` intact so a subsequent end still hands the full stretch back to the earliest start.
#[test]
fn an_end_the_vault_did_not_take_keeps_the_earliest_starts_place() {
    let box_ = FarBox::new();

    // Part 1: long log (> 512 KiB), went-on turn; call 1 (turn-first Stop) fails with exit 255,
    // calls 2+ (log-only pieces) succeed and settle the log -> `open_from` MUST stay `prior.len()`.
    let s1 = "far-failed-end-long";
    let log1 = box_.log(s1);
    let prior1 = long_filler(s1);
    assert!(prior1.len() > PIECE, "len={}", prior1.len());
    fs::write(&log1, &prior1).unwrap();

    let ran = box_.start(s1, "haul the timber");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let turn_1 = box_.open_mark_turn(s1);
    let mid1 = prior1.clone() + &exchange(s1, "haul the timber", "first log hauled");
    fs::write(&log1, &mid1).unwrap();
    let ran = box_.resume(s1);
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let whole1 = mid1 + &exchange(s1, "go on", "second log hauled");
    fs::write(&log1, &whole1).unwrap();

    // Call 1 fails (SSH drop), calls 2+ (log-only pieces) succeed!
    box_.set_ssh_fail(Some("fail_first"));
    let ran = box_.stop_with_words(s1, "second log hauled");
    box_.set_ssh_fail(None);
    assert!(!ran.ok, "call 1 SSH drop must return non-zero: {ran:?}");

    // Vault never took the end: Turn 1 is still open, yet the log pieces succeeded!
    assert_eq!(box_.turn(&turn_1).0, "Incomplete");
    assert!(box_.open_mark_path(s1).exists());
    assert_eq!(box_.door.kept("claude-code", s1).bytes, whole1.as_bytes());
    let (_, kit_mark_after_fail) = box_.kit_mark_file(s1).unwrap();
    assert_eq!(
        kit_mark_after_fail["open_from"],
        json!(prior1.len()),
        "log-only piece upload after failed turn-first end must keep open_from: {kit_mark_after_fail}"
    );

    // Retry Stop now that SSH is back: still hands from `prior1.len()` and keeps every word!
    let ran = box_.stop_with_words(s1, "second log hauled");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let retry_crossed = box_.crossed();
    assert_eq!(
        retry_crossed[0].2["session_exchange_offset"],
        json!(prior1.len())
    );
    assert_eq!(
        b64_decode(retry_crossed[0].2["session_exchange"].as_str().unwrap()),
        whole1.as_bytes()[prior1.len()..]
    );
    let (end_1, words_1) = box_.turn(&turn_1);
    assert_eq!(end_1, "Complete", "{words_1}");
    assert!(
        words_1.contains("first log hauled") && words_1.contains("second log hauled"),
        "retried Stop must still hold every word since the earliest start:\n{words_1}"
    );
    assert!(!box_.open_mark_path(s1).exists());
    let (_, kit_mark_after_ok) = box_.kit_mark_file(s1).unwrap();
    assert!(
        kit_mark_after_ok.get("open_from").is_none(),
        "successful end must clear open_from: {kit_mark_after_ok}"
    );

    // Part 2: small log (<= 512 KiB): SSH prints `session log kept: ` then drops (`code == 255`)
    // before the vault finishes taking the end -> `open_from` MUST stay until an end returns 0.
    let s2 = "far-failed-end-small";
    let log2 = box_.log(s2);
    let prior2 = exchange(s2, "older small ask", "older small reply");
    fs::write(&log2, &prior2).unwrap();
    let ran = box_.start(s2, "trim the hedge");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let turn_2 = box_.open_mark_turn(s2);
    let whole2 = prior2.clone() + &exchange(s2, "trim the hedge", "hedge trimmed");
    fs::write(&log2, &whole2).unwrap();

    box_.set_ssh_fail(Some(&format!("drop_after_kept:{s2}")));
    let ran = box_.stop_with_words(s2, "hedge trimmed");
    box_.set_ssh_fail(None);
    assert!(!ran.ok, "{ran:?}");
    assert_eq!(box_.turn(&turn_2).0, "Incomplete");
    let (_, kit_mark_2_fail) = box_.kit_mark_file(s2).unwrap();
    assert_eq!(
        kit_mark_2_fail["open_from"],
        json!(prior2.len()),
        "small-log end with code != 0 must keep open_from even if kept was printed: {kit_mark_2_fail}"
    );

    let ran = box_.stop_with_words(s2, "hedge trimmed");
    assert!(ran.ok && ran.err.is_empty(), "{ran:?}");
    let (end_2, words_2) = box_.turn(&turn_2);
    assert_eq!(end_2, "Complete", "{words_2}");
    assert!(words_2.contains("hedge trimmed"), "{words_2}");
    let (_, kit_mark_2_ok) = box_.kit_mark_file(s2).unwrap();
    assert!(kit_mark_2_ok.get("open_from").is_none(), "{kit_mark_2_ok}");
}
