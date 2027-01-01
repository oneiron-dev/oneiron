//! A carried log is asked for before it is handed again (objective 61 row 6, Design 25 Dec 08:11, 08:53, and 15:00).
//!
//! Every proof runs on the vault's own `import.session` and owns the order of the events its asserts rest on:
//! the proxy door ends the caller's wait by keeping the vault's answer from the hook (either after or before the
//! vault commits the last piece), holds/releases calls on explicit events, and the test goes on only after seeing
//! the vault's own answer to the last piece (never a sleep or another call's side effect).

use core_gate::kinds::{
    TABLE_HELD, TABLE_RECEIPT, TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE, TABLE_SESSION_BINDING,
    TABLE_SESSION_KEPT, TABLE_SESSION_SPAN, TABLE_SESSION_UPLOAD, TABLE_WAITING,
};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::rows::conversation::{SessionBody, TABLE_SESSION};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use host_node::hook::{AS_VAR, PLACE_VAR, ROOM_VAR, SESSION_LOGS};
use proofs_host::kit::sha256;
use proofs_host::program::{Home, Seat, program_is, read, text, world};
use serde::Deserialize;
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const ONEIRON: &str = env!("CARGO_BIN_EXE_oneiron");
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const KIT_PIECE: usize = 32 * 1024;
// Out of the verdict: board.start.deadline_ms must hold while the vault answers and commits (not the proofs' subject).
const LONG_MS: u64 = 180_000;
// Out of the verdict: the far kit's RECOVERY wait (tools/m2/session_event.py) must hold while the vault answers and imports (not the proofs' subject).
const KIT_RECOVERY_SECS: u64 = 180;
// Failsafe: turns a hang into a red if an expected proxy or vault event never arrives; never decides an order.
const FAILSAFE: Duration = Duration::from_secs(120);

fn text_of(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn adapter(name: &str) -> String {
    let script =
        "import runpy, sys; print(runpy.run_path('kits/claude/install.py')[sys.argv[1]], end='')";
    let out = Command::new("python3")
        .current_dir(ROOT)
        .args(["-I", "-c", script, name])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text_of(&out.stderr));
    text_of(&out.stdout)
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SentImport {
    harness: String,
    native: String,
    #[allow(dead_code)]
    parent: Option<String>,
    bytes: Vec<u8>,
    snapshot: Option<String>,
    offset: Option<usize>,
    total: Option<usize>,
    room: Option<String>,
    turn: Option<String>,
    #[allow(dead_code)]
    project: Option<String>,
    #[allow(dead_code)]
    actor: Option<String>,
}

impl SentImport {
    fn is_ask(&self) -> bool {
        self.snapshot.is_some()
            && self.offset.is_none()
            && self.total.is_some()
            && self.bytes.is_empty()
    }
}

#[derive(Deserialize)]
struct RpcImport {
    id: Value,
    params: RpcImportParams,
}

#[derive(Deserialize)]
struct RpcImportParams {
    args: SentImport,
}

#[derive(Clone)]
enum AskOverride {
    OlderRefusal,
    Next(u64),
    DropConnection,
    UnknownJson(Value),
}

#[derive(Clone, Debug)]
struct RecordedAsk {
    args: SentImport,
    answer: Option<Value>,
}

#[derive(Debug)]
struct LastPieceOutcome {
    answer: Value,
    import_time: Duration,
    hook_was_still_waiting: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LastPieceOrder {
    /// Vault receives and commits the last piece while the hook is still waiting, then the proxy
    /// keeps the vault's answer from the hook.
    CommitBeforeHookGivesUp,
    /// Proxy holds the last piece before forwarding it to the vault and closes the hook first so
    /// the hook gives up before the vault sees the last piece; the test then releases the held
    /// piece and waits for the vault's own answer event.
    CommitAfterHookGivesUp,
}

enum LastPieceMatch {
    /// Match the very next final piece (`offset + bytes.len() >= total`).
    NextLast,
    /// Match the final piece for `turn` only AFTER seeing `offset == 0` for that same `turn`
    /// (skips Pass 1's commit and the immediate post-Pass-1 probe that rewinds to byte 0).
    AfterZeroForTurn { turn: String, saw_zero: bool },
}

impl LastPieceMatch {
    fn matches(&mut self, args: &SentImport, is_last: bool) -> bool {
        match self {
            LastPieceMatch::NextLast => is_last,
            LastPieceMatch::AfterZeroForTurn { turn, saw_zero } => {
                if args.turn.as_deref() != Some(turn.as_str()) {
                    return false;
                }
                if args.offset == Some(0) {
                    *saw_zero = true;
                }
                *saw_zero && is_last
            }
        }
    }
}

enum LastPieceAction {
    CommitBeforeHookGivesUp {
        answered_tx: mpsc::Sender<LastPieceOutcome>,
    },
    CommitAfterHookGivesUp {
        held_tx: mpsc::Sender<()>,
        release_rx: mpsc::Receiver<()>,
        answered_tx: mpsc::Sender<LastPieceOutcome>,
    },
    HoldForKill {
        arrived_tx: mpsc::Sender<()>,
        done_rx: mpsc::Receiver<()>,
    },
}

struct LastPiecePlan {
    matcher: LastPieceMatch,
    action: LastPieceAction,
}

struct AskGate {
    native: String,
    answered_tx: mpsc::Sender<Value>,
    reply_release_rx: mpsc::Receiver<()>,
}

struct HeldLastPiece {
    held_rx: mpsc::Receiver<()>,
    release_tx: mpsc::Sender<()>,
    answered_rx: mpsc::Receiver<LastPieceOutcome>,
}

struct AskGateHandle {
    answered_rx: mpsc::Receiver<Value>,
    reply_release_tx: mpsc::Sender<()>,
}

#[derive(Default)]
struct ProxyState {
    asks: Vec<RecordedAsk>,
    sent: Vec<SentImport>,
    last_piece_plan: Option<LastPiecePlan>,
    ask_gate: Option<AskGate>,
    ask_override: Option<AskOverride>,
}

fn hook_is_still_waiting(hook: &mut UnixStream) -> bool {
    if hook.set_nonblocking(true).is_err() {
        return false;
    }
    let mut buf = [0u8; 1];
    let still_open = matches!(
        hook.read(&mut buf),
        Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock
    );
    let _ = hook.set_nonblocking(false);
    still_open
}

struct ProxyDoor {
    at: PathBuf,
    proxy: Arc<Proxy>,
    acceptor: Option<thread::JoinHandle<()>>,
}

struct Proxy {
    vault_seats: PathBuf,
    state: Mutex<ProxyState>,
    over: AtomicBool,
}

impl ProxyDoor {
    fn open(at: PathBuf, home: &Home) -> Self {
        let _ = fs::remove_file(&at);
        let listener = UnixListener::bind(&at).unwrap();
        let proxy = Arc::new(Proxy {
            vault_seats: home.seats.clone(),
            state: Mutex::default(),
            over: AtomicBool::new(false),
        });
        let serving = Arc::clone(&proxy);
        let acceptor = thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                if serving.over.load(Ordering::SeqCst) {
                    break;
                }
                let proxy = Arc::clone(&serving);
                thread::spawn(move || proxy.serve(stream));
            }
        });
        Self {
            at,
            proxy,
            acceptor: Some(acceptor),
        }
    }
}

impl Proxy {
    fn serve(&self, mut hook: UnixStream) -> Option<()> {
        let mut lines = BufReader::new(hook.try_clone().ok()?).lines();
        while let Some(Ok(line)) = lines.next() {
            let importing = line.contains(r#""verb":"import.session""#);
            let parsed = importing
                .then(|| serde_json::from_str::<RpcImport>(&line).ok())
                .flatten();

            if let Some(rpc) = &parsed {
                if rpc.params.args.is_ask() {
                    let (override_reply, ask_gate) = {
                        let mut st = self.state.lock().unwrap();
                        let gate = if st
                            .ask_gate
                            .as_ref()
                            .is_some_and(|g| g.native == rpc.params.args.native)
                        {
                            st.ask_gate.take()
                        } else {
                            None
                        };
                        (st.ask_override.clone(), gate)
                    };
                    if let Some(mode) = override_reply {
                        self.record_ask(rpc.params.args.clone(), None);
                        match mode {
                            AskOverride::DropConnection => return None,
                            AskOverride::OlderRefusal => {
                                let ans = json!({
                                    "jsonrpc": "2.0",
                                    "id": rpc.id,
                                    "error": {
                                        "code": -32000,
                                        "message": "piecewise import.session requires offset",
                                        "data": {
                                            "word": "import.input_unreadable",
                                            "why": "piecewise import.session requires offset"
                                        }
                                    }
                                });
                                hook.write_all(format!("{ans}\n").as_bytes()).ok()?;
                                continue;
                            }
                            AskOverride::Next(n) => {
                                let ans = json!({
                                    "jsonrpc": "2.0",
                                    "id": rpc.id,
                                    "result": {
                                        "answer": "done",
                                        "output": {"next": n},
                                        "receipt": {}
                                    }
                                });
                                hook.write_all(format!("{ans}\n").as_bytes()).ok()?;
                                continue;
                            }
                            AskOverride::UnknownJson(val) => {
                                let ans = json!({
                                    "jsonrpc": "2.0",
                                    "id": rpc.id,
                                    "result": {
                                        "answer": "done",
                                        "output": val,
                                        "receipt": {}
                                    }
                                });
                                hook.write_all(format!("{ans}\n").as_bytes()).ok()?;
                                continue;
                            }
                        }
                    }

                    let answer = self.forward_to_vault(&line)?;
                    let answer_json: Value =
                        serde_json::from_str(answer.trim()).unwrap_or(Value::Null);
                    self.record_ask(rpc.params.args.clone(), Some(answer_json.clone()));
                    if let Some(gate) = ask_gate {
                        let _ = gate.answered_tx.send(answer_json);
                        let _ = gate.reply_release_rx.recv_timeout(FAILSAFE);
                    }
                    hook.write_all(answer.as_bytes()).ok()?;
                    continue;
                }

                let is_last = rpc
                    .params
                    .args
                    .offset
                    .zip(rpc.params.args.total)
                    .is_some_and(|(o, t)| o + rpc.params.args.bytes.len() >= t);
                let action = {
                    let mut st = self.state.lock().unwrap();
                    st.sent.push(rpc.params.args.clone());
                    let matched = st
                        .last_piece_plan
                        .as_mut()
                        .is_some_and(|p| p.matcher.matches(&rpc.params.args, is_last));
                    if matched {
                        st.last_piece_plan.take().map(|p| p.action)
                    } else {
                        None
                    }
                };
                if let Some(action) = action {
                    match action {
                        LastPieceAction::CommitBeforeHookGivesUp { answered_tx } => {
                            let began = Instant::now();
                            let answer = self.forward_to_vault(&line)?;
                            let import_time = began.elapsed();
                            let hook_was_still_waiting = hook_is_still_waiting(&mut hook);
                            // Keep the vault's answer from the hook after the vault has committed.
                            let _ = hook.shutdown(Shutdown::Both);
                            drop(lines);
                            drop(hook);
                            let answer_json: Value =
                                serde_json::from_str(answer.trim()).unwrap_or(Value::Null);
                            let _ = answered_tx.send(LastPieceOutcome {
                                answer: answer_json,
                                import_time,
                                hook_was_still_waiting,
                            });
                            return None;
                        }
                        LastPieceAction::CommitAfterHookGivesUp {
                            held_tx,
                            release_rx,
                            answered_tx,
                        } => {
                            // Keep the answer from the hook BEFORE forwarding the last piece to the vault.
                            let _ = hook.shutdown(Shutdown::Both);
                            drop(lines);
                            drop(hook);
                            let _ = held_tx.send(());
                            if release_rx.recv_timeout(FAILSAFE).is_err() {
                                return None;
                            }
                            let began = Instant::now();
                            let answer = self.forward_to_vault(&line)?;
                            let import_time = began.elapsed();
                            let answer_json: Value =
                                serde_json::from_str(answer.trim()).unwrap_or(Value::Null);
                            let _ = answered_tx.send(LastPieceOutcome {
                                answer: answer_json,
                                import_time,
                                hook_was_still_waiting: false,
                            });
                            return None;
                        }
                        LastPieceAction::HoldForKill {
                            arrived_tx,
                            done_rx,
                        } => {
                            // Hold the last piece before forwarding to the vault so `home.lose()`
                            // stops the host deterministically before the last call can commit.
                            let _ = arrived_tx.send(());
                            let _ = done_rx.recv_timeout(FAILSAFE);
                            let _ = hook.shutdown(Shutdown::Both);
                            drop(lines);
                            drop(hook);
                            return None;
                        }
                    }
                }
            }

            let answer = self.forward_to_vault(&line)?;
            hook.write_all(answer.as_bytes()).ok()?;
        }
        Some(())
    }

    fn record_ask(&self, args: SentImport, answer: Option<Value>) {
        self.state
            .lock()
            .unwrap()
            .asks
            .push(RecordedAsk { args, answer });
    }

    fn forward_to_vault(&self, line: &str) -> Option<String> {
        let mut vault = UnixStream::connect(&self.vault_seats).ok()?;
        vault.write_all(format!("{line}\n").as_bytes()).ok()?;
        vault.flush().ok()?;
        let mut answer = Vec::new();
        BufReader::new(vault).read_until(b'\n', &mut answer).ok()?;
        (!answer.is_empty()).then(|| text_of(&answer))
    }
}

impl ProxyDoor {
    fn take_asks(&self) -> Vec<SentImport> {
        self.take_ask_records()
            .into_iter()
            .map(|r| r.args)
            .collect()
    }

    fn take_ask_records(&self) -> Vec<RecordedAsk> {
        std::mem::take(&mut self.proxy.state.lock().unwrap().asks)
    }

    fn take_sent(&self) -> Vec<SentImport> {
        std::mem::take(&mut self.proxy.state.lock().unwrap().sent)
    }

    fn clear_records(&self) {
        let mut st = self.proxy.state.lock().unwrap();
        st.asks.clear();
        st.sent.clear();
    }

    fn arm_commit_before_hook_gives_up(
        &self,
        matcher: LastPieceMatch,
    ) -> mpsc::Receiver<LastPieceOutcome> {
        let (answered_tx, answered_rx) = mpsc::channel();
        self.proxy.state.lock().unwrap().last_piece_plan = Some(LastPiecePlan {
            matcher,
            action: LastPieceAction::CommitBeforeHookGivesUp { answered_tx },
        });
        answered_rx
    }

    fn arm_commit_after_hook_gives_up(&self, matcher: LastPieceMatch) -> HeldLastPiece {
        let (held_tx, held_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (answered_tx, answered_rx) = mpsc::channel();
        self.proxy.state.lock().unwrap().last_piece_plan = Some(LastPiecePlan {
            matcher,
            action: LastPieceAction::CommitAfterHookGivesUp {
                held_tx,
                release_rx,
                answered_tx,
            },
        });
        HeldLastPiece {
            held_rx,
            release_tx,
            answered_rx,
        }
    }

    fn arm_hold_for_kill(&self) -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (arrived_tx, arrived_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        self.proxy.state.lock().unwrap().last_piece_plan = Some(LastPiecePlan {
            matcher: LastPieceMatch::NextLast,
            action: LastPieceAction::HoldForKill {
                arrived_tx,
                done_rx,
            },
        });
        (arrived_rx, done_tx)
    }

    fn arm_on_next_ask(&self, native: &str) -> AskGateHandle {
        let (answered_tx, answered_rx) = mpsc::channel();
        let (reply_release_tx, reply_release_rx) = mpsc::channel();
        self.proxy.state.lock().unwrap().ask_gate = Some(AskGate {
            native: native.to_owned(),
            answered_tx,
            reply_release_rx,
        });
        AskGateHandle {
            answered_rx,
            reply_release_tx,
        }
    }

    fn set_ask_override(&self, mode: Option<AskOverride>) {
        self.proxy.state.lock().unwrap().ask_override = mode;
    }
}

impl Drop for ProxyDoor {
    fn drop(&mut self) {
        self.proxy.over.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(&self.at);
        let acceptor = self.acceptor.take().unwrap();
        acceptor.join().expect("door listener panicked");
        let _ = fs::remove_file(&self.at);
    }
}

#[derive(Debug)]
struct Ran {
    out: String,
    err: String,
}

struct FarSeat {
    // Drop the door before home_dir removes the socket needed to wake it.
    door: ProxyDoor,
    home_dir: tempfile::TempDir,
    seat: Seat,
    place: Value,
    room: Value,
    words: Vec<String>,
}

impl FarSeat {
    fn new(home: &Home, name: &str, piece_size: usize) -> Self {
        let seat = home.seat(name);
        home.member(&seat);
        let room = home.room(&[&seat]);
        Self::with_seat_and_room(home, seat, room, piece_size)
    }

    fn in_room(home: &Home, room: Value, name: &str, piece_size: usize) -> Self {
        let seat = home.seat(name);
        home.member(&seat);
        home.enters(&room, &seat);
        Self::with_seat_and_room(home, seat, room, piece_size)
    }

    fn with_seat_and_room(home: &Home, seat: Seat, room: Value, piece_size: usize) -> Self {
        let home_dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(home_dir.path().join("logs")).unwrap();
        let proxy_sock = home_dir.path().join("proxy.sock");
        let door = ProxyDoor::open(proxy_sock, home);

        let ssh = home_dir.path().join("ssh");
        let stand_in = r#"#!/usr/bin/python3 -I
import os, subprocess, sys
event = sys.stdin.read()
line = ["sh", "-c", " ".join(sys.argv[sys.argv.index("vault-host") + 1:])]
far = {"HOME": "/", "PATH": "/usr/bin:/bin", "SSH_CONNECTION": "10.0.0.7 5 10.0.0.1 22"}
ran = subprocess.run(line, input=event, env=far, text=True)
sys.exit(ran.returncode)
"#;
        fs::write(&ssh, stand_in).unwrap();
        fs::set_permissions(&ssh, fs::Permissions::from_mode(0o700)).unwrap();

        let event_src = adapter("EVENT");
        assert!(
            event_src.contains("PIECE = 512 * 1024"),
            "session_event.py PIECE constant changed"
        );
        assert!(
            event_src.contains("RECOVERY = 10"),
            "session_event.py RECOVERY constant changed"
        );
        // Out of the verdict: the far kit's RECOVERY wait must hold while the vault answers and imports on a busy machine.
        let carries = event_src
            .replace("PIECE = 512 * 1024", &format!("PIECE = {piece_size}"))
            .replace("RECOVERY = 10", &format!("RECOVERY = {KIT_RECOVERY_SECS}"));
        let ssh_adapter = adapter("SSH");
        let run = ["python3", "-I", "-c"];
        let mut words: Vec<String> = [&run[..], &[&carries], &run, &[&ssh_adapter, "vault-host"]]
            .concat()
            .into_iter()
            .map(String::from)
            .collect();
        let bound = [
            ("ONEIRON_DOOR", door.at.to_str().unwrap()),
            (AS_VAR, seat.folder.to_str().unwrap()),
            (PLACE_VAR, &home.place.to_string()),
            (ROOM_VAR, text(&room)),
            ("ONEIRON_HARNESS", "claude-code"),
        ];
        for (k, v) in bound {
            words.push(format!("{k}={v}"));
        }
        words.push(ONEIRON.to_owned());
        words.push("hook".to_owned());

        Self {
            door,
            home_dir,
            seat,
            place: home.place.clone(),
            room,
            words,
        }
    }

    fn log(&self, session: &str) -> PathBuf {
        self.home_dir.path().join(format!("logs/{session}.jsonl"))
    }

    fn run_far(&self, verb: &str, event: &Value) -> Ran {
        let path_env = format!(
            "{}:{}",
            self.home_dir.path().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut cmd = Command::new(&self.words[0]);
        cmd.args(&self.words[1..])
            .arg(verb)
            .env("HOME", self.home_dir.path())
            .env("PATH", path_env)
            .env_remove("XDG_STATE_HOME")
            .env_remove("ONEIRON_HARNESS")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(event.to_string().as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(0), "hook failed: {:?}", out);
        Ran {
            out: text_of(&out.stdout),
            err: text_of(&out.stderr),
        }
    }

    fn start(&self, session: &str, prompt: &str) -> Ran {
        let event = json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": session,
            "prompt": prompt,
            "transcript_path": self.log(session),
        });
        self.run_far("start", &event)
    }

    fn stop(&self, session: &str) -> Ran {
        let event = json!({
            "hook_event_name": "Stop",
            "session_id": session,
            "transcript_path": self.log(session),
        });
        self.run_far("end", &event)
    }

    /// Runs `oneiron hook start` directly on the vault's machine with NO far kit (`session_event.py`).
    fn start_without_kit(&self, session: &str, prompt: &str) -> Ran {
        let event = json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": session,
            "prompt": prompt,
        });
        let mut cmd = Command::new(ONEIRON);
        #[cfg(target_os = "macos")]
        crate::mac_session::identify(&mut cmd, self.home_dir.path());
        cmd.args(["--as"])
            .arg(&self.seat.folder)
            .args([
                "hook",
                "start",
                "--place",
                &self.place.to_string(),
                "--room",
                text(&self.room),
            ])
            .env("ONEIRON_DOOR", &self.door.at)
            .env("HOME", self.home_dir.path())
            .env_remove("SSH_CONNECTION")
            .env_remove("ONEIRON_HARNESS")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(event.to_string().as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(0), "hook start failed: {:?}", out);
        Ran {
            out: text_of(&out.stdout),
            err: text_of(&out.stderr),
        }
    }

    fn vault_mark_path(&self, session: &str) -> PathBuf {
        self.seat
            .folder
            .join(SESSION_LOGS)
            .join(hex::encode(session.as_bytes()))
    }

    fn vault_mark(&self, session: &str) -> Option<Value> {
        let bytes = fs::read(self.vault_mark_path(session)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    fn kit_mark(&self, session: &str) -> Option<Value> {
        let root = self
            .home_dir
            .path()
            .join(".local/state/oneiron")
            .join(SESSION_LOGS);
        let dir = fs::read_dir(root).ok()?.next()?.ok()?.path();
        for entry in fs::read_dir(dir).ok()?.flatten() {
            let Ok(bytes) = fs::read(entry.path()) else {
                continue;
            };
            let Ok(val) = serde_json::from_slice::<Value>(&bytes) else {
                continue;
            };
            if val["session"] == session {
                return Some(val);
            }
        }
        None
    }
}

fn claude_exchange(session: &str, idx: usize, asked: &str, said: &str) -> String {
    let u = json!({
        "type": "user",
        "uuid": format!("u-{idx}"),
        "sessionId": session,
        "timestamp": "2026-12-25T00:00:00Z",
        "message": {"role": "user", "content": asked}
    });
    let a = json!({
        "type": "assistant",
        "uuid": format!("a-{idx}"),
        "sessionId": session,
        "timestamp": "2026-12-25T00:00:01Z",
        "message": {"role": "assistant", "content": [{"type": "text", "text": said}]}
    });
    format!("{u}\n{a}\n")
}

/// Builds a multi-piece Claude log (> 3 * `KIT_PIECE` bytes) for piecewise `import.session` proofs.
fn heavy_multi_piece_log(session: &str, prompt: &str, exchanges: usize) -> String {
    let mut out = String::new();
    let pad = "measured grain sack ".repeat(35);
    for i in 0..exchanges {
        let q = if i + 1 == exchanges {
            prompt.to_owned()
        } else {
            format!("step {i}: weigh sack {i} {pad}")
        };
        let a = format!("recorded sack {i}: {pad}");
        out.push_str(&claude_exchange(session, i, &q, &a));
    }
    out
}

/// Everything in `whole` before the final user+assistant exchange, so earlier turns already stand
/// in the log before the current ask's `far.start` (matching row 5 `open_from` semantics).
fn prior_exchanges(whole: &str) -> &str {
    let trimmed = whole.strip_suffix('\n').unwrap_or(whole);
    let before_assistant = trimmed.rfind('\n').expect("assistant line");
    let before_user = trimmed[..before_assistant].rfind('\n').expect("user line");
    &whole[..=before_user]
}

fn find_turn_by_text(home: &Home, room: &Value, needle: &str) -> (String, Option<String>) {
    let page = home.turns(room, 200);
    let turns = page["turns"].as_array().expect("turns array");
    for t in turns {
        let whole: String = t["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| m["text"].as_str())
            .collect();
        if whole.contains(needle) {
            let id = t["turn"].as_str().unwrap().to_owned();
            let started = t["row"]["started_session"].as_str().map(str::to_owned);
            return (id, started);
        }
    }
    panic!("turn containing `{needle}` not found in {page}");
}

fn read_session(home: &Home, session_id: &str) -> Value {
    home.owner(
        "talk.read.session",
        json!({"session": session_id, "after": null, "binding": null, "offset": null}),
    )
}

fn home_with_import() -> Home {
    program_is(ONEIRON);
    let home = Home::with(&["notes", "talk", "import"]);
    home.set("board.start.deadline_ms", json!({"Int": LONG_MS}));
    home
}

fn count_imported_sessions(home: &mut Home) -> usize {
    home.stop();
    home.machine
        .stored_rows()
        .into_iter()
        .filter(|(k, r)| {
            k.table == TABLE_SESSION
                && r.read_in_form::<SessionBody>()
                    .is_ok_and(|b| !b.kept.is_empty())
        })
        .count()
}

/// Starts a session, writes a multi-piece log, and runs `far.stop` with the proxy door holding
/// the last piece BEFORE forwarding it to the vault and closing the hook socket first.
/// Returns `(turn_id, held_last_piece)` once the hook has exited and the vault is confirmed not
/// to have committed the last piece yet.
fn stop_with_held_last_piece(
    home: &Home,
    far: &FarSeat,
    session: &str,
    prompt: &str,
    whole: &str,
) -> (String, HeldLastPiece) {
    fs::write(far.log(session), prior_exchanges(whole)).unwrap();
    far.start(session, prompt);
    fs::write(far.log(session), whole).unwrap();
    let held = far
        .door
        .arm_commit_after_hook_gives_up(LastPieceMatch::NextLast);
    let ran = far.stop(session);
    held.held_rx
        .recv_timeout(FAILSAFE)
        .expect("last piece reached proxy and was held");
    assert!(
        ran.err.contains("not all in the vault yet"),
        "expected unanswered last piece error, got: {ran:?}"
    );
    let (turn_id, started_before) = find_turn_by_text(home, &far.room, prompt);
    assert!(
        started_before.is_none(),
        "L1: vault must NOT have committed while last piece is held: {started_before:?}"
    );
    (turn_id, held)
}

/// Starts a session, writes a heavy multi-piece log, and runs `far.stop` in the chosen owned order
/// (`CommitBeforeHookGivesUp` or `CommitAfterHookGivesUp`). Returns only after seeing the vault's
/// own `"done"` answer to the last piece.
fn run_unanswered_last_piece(
    home: &Home,
    far: &FarSeat,
    session: &str,
    prompt: &str,
    whole: &str,
    order: LastPieceOrder,
) -> (String, String) {
    let outcome = match order {
        LastPieceOrder::CommitBeforeHookGivesUp => {
            fs::write(far.log(session), prior_exchanges(whole)).unwrap();
            far.start(session, prompt);
            fs::write(far.log(session), whole).unwrap();
            let answered_rx = far
                .door
                .arm_commit_before_hook_gives_up(LastPieceMatch::NextLast);
            let ran = far.stop(session);
            assert!(
                ran.err.contains("not all in the vault yet"),
                "expected unanswered last piece error, got: {ran:?}"
            );
            let outcome = answered_rx
                .recv_timeout(FAILSAFE)
                .expect("vault answered last piece before hook gave up");
            assert!(
                outcome.hook_was_still_waiting,
                "L1: vault must commit BEFORE the hook gives up"
            );
            outcome
        }
        LastPieceOrder::CommitAfterHookGivesUp => {
            let (_, held) = stop_with_held_last_piece(home, far, session, prompt, whole);
            held.release_tx
                .send(())
                .expect("release held last piece to vault");
            held.answered_rx
                .recv_timeout(FAILSAFE)
                .expect("vault answered held last piece after hook gave up")
        }
    };
    assert_eq!(
        outcome.answer["result"]["answer"], "done",
        "vault must commit last piece: {}",
        outcome.answer
    );
    println!(
        "last_piece_import_ms={} ({:?}) session={session}",
        outcome.import_time.as_millis(),
        outcome.import_time
    );
    let (turn_id, started_session) = find_turn_by_text(home, &far.room, prompt);
    let sid =
        started_session.expect("last piece that outlived caller's wait must stand and link turn");
    (turn_id, sid)
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn dropping_the_far_seat_stops_the_proxy_listener() {
    let home = home_with_import();
    let far = FarSeat::new(&home, "seat-a", KIT_PIECE);
    let proxy = Arc::downgrade(&far.door.proxy);
    drop(far);
    assert!(proxy.upgrade().is_none(), "proxy listener still running");
}

#[test]
fn a_last_piece_that_outlives_its_callers_wait_still_stands() {
    let home = home_with_import();
    let far = FarSeat::new(&home, "seat-a", KIT_PIECE);
    let session = "sess-proof-a";
    let whole = heavy_multi_piece_log(session, "weigh the barley sacks", 140);
    assert!(whole.len() > 3 * KIT_PIECE);

    let (turn_id, sid) = run_unanswered_last_piece(
        &home,
        &far,
        session,
        "weigh the barley sacks",
        &whole,
        LastPieceOrder::CommitAfterHookGivesUp,
    );

    let mark = far.vault_mark(session).expect("vault mark still exists");
    assert_eq!(
        mark["owed"],
        json!(true),
        "mark stays owed after timeout: {mark}"
    );
    assert!(
        far.kit_mark(session)
            .is_some_and(|m| !m["progress"].as_object().unwrap().is_empty()),
        "kit did not hear kept and still holds progress"
    );

    let sess = read_session(&home, &sid);
    let links = sess["links"].as_array().unwrap();
    assert!(
        links.contains(&json!({"room": far.room, "turn": turn_id})),
        "turn must be linked in vault session: {links:?}"
    );
    assert!(!sess["messages"].as_array().unwrap().is_empty());
}

fn check_proof_b(home: &Home, seat_name: &str, order: LastPieceOrder) -> Value {
    let far = FarSeat::new(home, seat_name, KIT_PIECE);
    let session_a = format!("{seat_name}-a1");
    let whole = heavy_multi_piece_log(&session_a, "mill the oats", 140);
    let snapshot = sha256(whole.as_bytes());
    let (turn_a, sid_a) =
        run_unanswered_last_piece(home, &far, &session_a, "mill the oats", &whole, order);

    // Part 1 (A1): seat's next hand-over asks first, hears KEPT, clears both marks, sends 0 log bytes.
    far.door.clear_records();
    let ran = far.start(&format!("{seat_name}-next"), "sweep the mill");
    assert!(ran.err.is_empty(), "next hand-over failed: {ran:?}");

    let asks = far.door.take_asks();
    let sent = far.door.take_sent();
    assert!(
        !asks.is_empty()
            && asks.iter().any(|a| {
                a.harness == "claude-code"
                    && a.native == session_a
                    && a.snapshot.as_deref() == Some(snapshot.as_str())
                    && a.total == Some(whole.len())
            }),
        "expected an ask for the kept version: asks={asks:?} sent={sent:?}"
    );
    assert!(
        sent.is_empty(),
        "0 bytes of the log may be received by the door on a kept version: sent={sent:?}"
    );
    let mark = far.vault_mark(&session_a);
    assert!(
        mark.as_ref().is_none_or(|m| m["owed"] == json!(false)
            && m["links"] == json!([])
            && m["unsure_version"].is_null()),
        "vault mark must be cleared: {mark:?}"
    );
    assert!(
        far.kit_mark(&session_a).is_none(),
        "kit mark must be cleared once kept"
    );
    let sess = read_session(home, &sid_a);
    assert!(
        sess["links"]
            .as_array()
            .unwrap()
            .contains(&json!({"room": far.room, "turn": turn_a}))
    );

    // Part 2 (A2): even without `unsure_version` on the vault mark, when the door refuses offset > 0
    // (`input_unreadable`), the hook asks BEFORE telling the kit to rewind to byte 0 and settles KEPT.
    let session_c = format!("{seat_name}-a2");
    let whole_c = heavy_multi_piece_log(&session_c, "stack the flour", 120);
    let snap_c = sha256(whole_c.as_bytes());
    let (turn_c, sid_c) =
        run_unanswered_last_piece(home, &far, &session_c, "stack the flour", &whole_c, order);
    // Strip `unsure_version` from the vault mark so A1 does not fire and A2 is exercised.
    let mark_path = far.vault_mark_path(&session_c);
    let mut mark_c: Value = serde_json::from_slice(&fs::read(&mark_path).unwrap()).unwrap();
    if let Some(obj) = mark_c.as_object_mut() {
        obj.remove("unsure_version");
    }
    fs::write(&mark_path, mark_c.to_string()).unwrap();

    far.door.clear_records();
    let ran = far.start(&format!("{seat_name}-after-a2"), "lock the barn");
    assert!(ran.err.is_empty(), "A2 hand-over failed: {ran:?}");
    let asks_c = far.door.take_asks();
    let sent_c = far.door.take_sent();
    assert!(
        asks_c
            .iter()
            .any(|a| a.native == session_c && a.snapshot.as_deref() == Some(snap_c.as_str())),
        "expected A2 ask before rewind: asks={asks_c:?}"
    );
    assert!(
        !sent_c.iter().any(|s| s.offset == Some(0)),
        "A2 must NOT rewind to byte 0 for a kept version: sent={sent_c:?}"
    );
    assert!(
        far.kit_mark(&session_c).is_none(),
        "kit mark C cleared by A2"
    );
    let sess_c = read_session(home, &sid_c);
    assert!(
        sess_c["links"]
            .as_array()
            .unwrap()
            .contains(&json!({"room": far.room, "turn": turn_c}))
    );
    far.room
}

#[test]
fn a_seats_next_hand_over_of_a_kept_version_is_kept_with_no_byte() {
    let home = home_with_import();
    check_proof_b(&home, "seat-b", LastPieceOrder::CommitAfterHookGivesUp);
}

fn check_proof_c(home: &Home, room: Option<Value>, seat_name: &str, order: LastPieceOrder) {
    let far = match room {
        Some(room) => FarSeat::in_room(home, room, seat_name, KIT_PIECE),
        None => FarSeat::new(home, seat_name, KIT_PIECE),
    };
    let session = format!("{seat_name}-s");
    let whole = heavy_multi_piece_log(&session, "mend the harness", 140);
    let snapshot = sha256(whole.as_bytes());
    let (turn_id, sid) =
        run_unanswered_last_piece(home, &far, &session, "mend the harness", &whole, order);

    let before = far
        .vault_mark(&session)
        .expect("vault mark stands before start");
    assert_eq!(before["owed"], json!(true), "{before}");
    assert!(
        !before["links"].as_array().unwrap().is_empty(),
        "turn link still owed before A3: {before}"
    );

    far.door.clear_records();
    let ran = far.start_without_kit(&format!("{seat_name}-next"), "start without kit");
    assert!(ran.err.is_empty(), "start without kit failed: {ran:?}");

    let asks = far.door.take_asks();
    let sent = far.door.take_sent();
    assert!(
        asks.iter().any(|a| {
            a.harness == "claude-code"
                && a.native == session
                && a.snapshot.as_deref() == Some(snapshot.as_str())
                && a.total == Some(whole.len())
        }),
        "A3 must ask at start without kit: asks={asks:?} sent={sent:?}"
    );
    assert!(
        sent.is_empty(),
        "0 bytes of the log may be sent: sent={sent:?}"
    );

    let after = far.vault_mark(&session);
    assert!(
        after.as_ref().is_none_or(|m| m["owed"] == json!(false)
            && m["links"] == json!([])
            && m["missed"].is_null()
            && m["unsure_version"].is_null()),
        "A3 must clear the mark: {after:?}"
    );
    let sess = read_session(home, &sid);
    assert!(
        sess["links"]
            .as_array()
            .unwrap()
            .contains(&json!({"room": far.room, "turn": turn_id}))
    );
}

#[test]
fn a_seat_start_with_no_kit_clears_the_mark_by_the_ask_alone() {
    let home = home_with_import();
    check_proof_c(
        &home,
        None,
        "seat-c",
        LastPieceOrder::CommitAfterHookGivesUp,
    );
}

#[test]
fn a_host_stopped_inside_the_last_call_goes_on_from_next_and_keeps_one_session() {
    let mut home = home_with_import();
    let far = FarSeat::new(&home, "seat-d", KIT_PIECE);
    let session = "sess-proof-d";
    let whole = heavy_multi_piece_log(session, "haul the oak beams", 200);
    let snapshot = sha256(whole.as_bytes());
    let last_offset = ((whole.len() - 1) / KIT_PIECE) * KIT_PIECE;
    assert!(last_offset >= 2 * KIT_PIECE);

    fs::write(far.log(session), prior_exchanges(&whole)).unwrap();
    far.start(session, "haul the oak beams");
    let (turn_id, _) = find_turn_by_text(&home, &far.room, "haul the oak beams");
    fs::write(far.log(session), &whole).unwrap();

    let (arrived_rx, done_tx) = far.door.arm_hold_for_kill();
    thread::scope(|s| {
        let stop_handle = s.spawn(|| far.stop(session));
        arrived_rx
            .recv_timeout(FAILSAFE)
            .expect("last piece reached proxy before kill");
        home.lose();
        let _ = done_tx.send(());
        let _ran = stop_handle.join().unwrap();
    });

    // Restart the host: staged chunks 0..last_offset must still stand and no session landed yet.
    home.open();
    let direct_ask = home.by(
        &far.seat,
        "import.session",
        json!({
            "harness": "claude-code",
            "native": session,
            "bytes": [],
            "snapshot": snapshot,
            "total": whole.len(),
            "room": far.room,
            "turn": turn_id,
        }),
    );
    assert_eq!(
        direct_ask["next"].as_u64(),
        Some(last_offset as u64),
        "ask after crash inside last call must answer NEXT {last_offset}: {direct_ask}"
    );

    far.door.clear_records();
    let ran = far.start("sess-proof-d-next", "stack the oak beams");
    assert!(ran.err.is_empty(), "resume after crash failed: {ran:?}");

    let asks = far.door.take_asks();
    let sent = far.door.take_sent();
    assert!(
        !asks.is_empty(),
        "expected ask before resuming: sent={sent:?}"
    );
    assert!(
        !sent.iter().any(|s| s.offset == Some(0)),
        "must resume from NEXT {last_offset}, not byte 0: sent={sent:?}"
    );
    assert_eq!(
        sent.iter().map(|s| s.offset).collect::<Vec<_>>(),
        vec![Some(last_offset)],
        "only the last piece should be sent: sent={sent:?}"
    );
    assert!(far.kit_mark(session).is_none());

    let (_, started_sid) = find_turn_by_text(&home, &far.room, "haul the oak beams");
    let sid = started_sid.expect("turn linked after recovery");
    let sess = read_session(&home, &sid);
    assert!(
        sess["links"]
            .as_array()
            .unwrap()
            .contains(&json!({"room": far.room, "turn": turn_id}))
    );

    let imported_sessions = count_imported_sessions(&mut home);
    assert_eq!(
        imported_sessions, 1,
        "the log must be kept once as one session: {imported_sessions} imported rows"
    );
}

fn check_proof_d_kept(order: LastPieceOrder) {
    let mut home = home_with_import();
    let far = FarSeat::new(&home, "seat-d-kept", KIT_PIECE);
    let session = "sess-proof-d-kept";
    let whole = heavy_multi_piece_log(session, "haul the oak beams", 200);
    let snapshot = sha256(whole.as_bytes());
    let last_offset = ((whole.len() - 1) / KIT_PIECE) * KIT_PIECE;
    assert!(last_offset >= 2 * KIT_PIECE);

    fs::write(far.log(session), prior_exchanges(&whole)).unwrap();
    far.start(session, "haul the oak beams");
    let (turn_id, _) = find_turn_by_text(&home, &far.room, "haul the oak beams");
    fs::write(far.log(session), &whole).unwrap();

    let (arrived_rx, done_tx) = far.door.arm_hold_for_kill();
    thread::scope(|s| {
        let stop_handle = s.spawn(|| far.stop(session));
        arrived_rx
            .recv_timeout(FAILSAFE)
            .expect("last piece reached proxy before kill");
        home.lose();
        let _ = done_tx.send(());
        let _ran = stop_handle.join().unwrap();
    });

    home.open();
    let direct_ask = home.by(
        &far.seat,
        "import.session",
        json!({
            "harness": "claude-code",
            "native": session,
            "bytes": [],
            "snapshot": snapshot,
            "total": whole.len(),
            "room": far.room,
            "turn": turn_id,
        }),
    );
    assert_eq!(
        direct_ask["next"].as_u64(),
        Some(last_offset as u64),
        "ask after crash inside last call must answer NEXT {last_offset}: {direct_ask}"
    );

    // Resume from NEXT last_offset, keeping the vault's commit answer from the hook in `order`.
    far.door.clear_records();
    let outcome = match order {
        LastPieceOrder::CommitBeforeHookGivesUp => {
            let answered_rx = far
                .door
                .arm_commit_before_hook_gives_up(LastPieceMatch::NextLast);
            let ran = far.start("sess-proof-d-resume", "stack the oak beams");
            assert!(
                ran.err.contains("not all in the vault yet"),
                "expected unanswered resumed last piece: {ran:?}"
            );
            let outcome = answered_rx
                .recv_timeout(FAILSAFE)
                .expect("vault answered resumed last piece before hook gave up");
            assert!(
                outcome.hook_was_still_waiting,
                "L1: vault must commit resumed last piece BEFORE hook gives up"
            );
            outcome
        }
        LastPieceOrder::CommitAfterHookGivesUp => {
            let held = far
                .door
                .arm_commit_after_hook_gives_up(LastPieceMatch::NextLast);
            let ran = far.start("sess-proof-d-resume", "stack the oak beams");
            held.held_rx
                .recv_timeout(FAILSAFE)
                .expect("resumed last piece reached proxy and was held");
            assert!(
                ran.err.contains("not all in the vault yet"),
                "expected unanswered resumed last piece: {ran:?}"
            );
            let (_, started_before) = find_turn_by_text(&home, &far.room, "haul the oak beams");
            assert!(
                started_before.is_none(),
                "L1: vault must NOT have committed resumed last piece before hook gave up"
            );
            held.release_tx
                .send(())
                .expect("release held resumed last piece");
            held.answered_rx
                .recv_timeout(FAILSAFE)
                .expect("vault answered held resumed last piece")
        }
    };
    assert_eq!(
        outcome.answer["result"]["answer"], "done",
        "resumed last piece must commit: {}",
        outcome.answer
    );
    let resume_asks = far.door.take_asks();
    let resume_sent = far.door.take_sent();
    assert!(
        !resume_asks.is_empty(),
        "expected ask before resuming: sent={resume_sent:?}"
    );
    assert!(
        !resume_sent.iter().any(|s| s.offset == Some(0)),
        "must resume from NEXT {last_offset}, not byte 0: sent={resume_sent:?}"
    );
    assert_eq!(
        resume_sent.iter().map(|s| s.offset).collect::<Vec<_>>(),
        vec![Some(last_offset)],
        "only the last piece should be sent: sent={resume_sent:?}"
    );

    // Next start hears KEPT with 0 bytes, clears both marks, and keeps ONE session with turn linked.
    far.door.clear_records();
    let ran = far.start("sess-proof-d-kept-next", "seal the oak roof");
    assert!(ran.err.is_empty(), "kept ask after resume failed: {ran:?}");
    let asks = far.door.take_asks();
    let sent = far.door.take_sent();
    assert!(
        asks.iter().any(|a| {
            a.harness == "claude-code"
                && a.native == session
                && a.snapshot.as_deref() == Some(snapshot.as_str())
                && a.total == Some(whole.len())
        }),
        "expected ask for resumed kept version: asks={asks:?} sent={sent:?}"
    );
    assert!(
        sent.is_empty(),
        "0 bytes may be sent once resumed version is kept: sent={sent:?}"
    );
    assert!(far.kit_mark(session).is_none());
    let mark = far.vault_mark(session);
    assert!(
        mark.as_ref().is_none_or(|m| m["owed"] == json!(false)
            && m["links"] == json!([])
            && m["unsure_version"].is_null()),
        "vault mark must be cleared: {mark:?}"
    );

    let (_, started_sid) = find_turn_by_text(&home, &far.room, "haul the oak beams");
    let sid = started_sid.expect("turn linked after recovery");
    let sess = read_session(&home, &sid);
    assert!(
        sess["links"]
            .as_array()
            .unwrap()
            .contains(&json!({"room": far.room, "turn": turn_id}))
    );

    let imported_sessions = count_imported_sessions(&mut home);
    assert_eq!(
        imported_sessions, 1,
        "the log must be kept once as one session: {imported_sessions} imported rows"
    );
}

fn check_proof_e(order: LastPieceOrder) {
    let mut home = home_with_import();
    let far = FarSeat::new(&home, "seat-e", KIT_PIECE);
    let session = "sess-proof-e";
    let whole = heavy_multi_piece_log(session, "second owed turn of log", 140);
    let snapshot = sha256(whole.as_bytes());
    let last_offset = ((whole.len() - 1) / KIT_PIECE) * KIT_PIECE;

    // Two turns owed by the same log (as `the_vaults_own_import_is_bound_to_each_turn`):
    // pass 1 lands the version with turn 1; pass 2 crosses again from byte 0 for turn 2,
    // and its last piece's answer is kept from the hook in `order` while turn 2 commits in the vault.
    far.start(session, "first owed turn of log");
    // Drop the kit mark before writing prior exchanges so the second start opens cleanly at
    // `prior_exchanges(&whole).len()` without prematurely handing over the log before `far.stop`.
    remove_kit_mark(&far, session);
    fs::write(far.log(session), prior_exchanges(&whole)).unwrap();
    far.start(session, "second owed turn of log");
    fs::write(far.log(session), &whole).unwrap();
    let (turn1, _) = find_turn_by_text(&home, &far.room, "first owed turn of log");
    let (turn2, _) = find_turn_by_text(&home, &far.room, "second owed turn of log");

    far.door.clear_records();
    let matcher = LastPieceMatch::AfterZeroForTurn {
        turn: turn2.clone(),
        saw_zero: false,
    };
    let outcome = match order {
        LastPieceOrder::CommitBeforeHookGivesUp => {
            let answered_rx = far.door.arm_commit_before_hook_gives_up(matcher);
            let ran = far.stop(session);
            assert!(
                ran.err.contains("not all in the vault yet"),
                "expected unanswered second turn's last piece: {ran:?}"
            );
            let outcome = answered_rx
                .recv_timeout(FAILSAFE)
                .expect("vault answered pass 2 last piece before hook gave up");
            assert!(
                outcome.hook_was_still_waiting,
                "L1: vault must commit turn 2 BEFORE hook gives up"
            );
            outcome
        }
        LastPieceOrder::CommitAfterHookGivesUp => {
            let held = far.door.arm_commit_after_hook_gives_up(matcher);
            let ran = far.stop(session);
            held.held_rx
                .recv_timeout(FAILSAFE)
                .expect("pass 2 last piece reached proxy and was held");
            assert!(
                ran.err.contains("not all in the vault yet"),
                "expected unanswered second turn's last piece: {ran:?}"
            );
            // L1 proof: turn 2 is NOT yet kept while pass 2's last piece is held.
            let direct_ask = home.by(
                &far.seat,
                "import.session",
                json!({
                    "harness": "claude-code",
                    "native": session,
                    "bytes": [],
                    "snapshot": snapshot,
                    "total": whole.len(),
                    "room": far.room,
                    "turn": turn2,
                }),
            );
            assert_eq!(
                direct_ask["next"].as_u64(),
                Some(last_offset as u64),
                "L1: turn 2 must NOT be kept before held last piece is released: {direct_ask}"
            );
            held.release_tx
                .send(())
                .expect("release held pass 2 last piece");
            held.answered_rx
                .recv_timeout(FAILSAFE)
                .expect("vault answered held pass 2 last piece")
        }
    };
    assert_eq!(
        outcome.answer["result"]["answer"], "done",
        "vault must commit turn 2: {}",
        outcome.answer
    );
    let sent_both = far.door.take_sent();
    assert!(
        sent_both
            .iter()
            .any(|s| s.offset == Some(0) && s.turn.as_deref() == Some(turn2.as_str())),
        "second owed turn must cross again from byte 0: {sent_both:?}"
    );
    let (_, sid1) = find_turn_by_text(&home, &far.room, "first owed turn of log");
    let sid1 = sid1.expect("first turn linked");

    // Next hand-over asks for (version, turn2), gets KEPT with 0 bytes sent, and both turns are linked on ONE session.
    far.door.clear_records();
    let ran3 = far.start("sess-proof-e-next", "third check");
    assert!(ran3.err.is_empty(), "next ask failed: {ran3:?}");
    let asks = far.door.take_asks();
    let sent = far.door.take_sent();
    assert!(
        asks.iter().any(|a| {
            a.native == session
                && a.snapshot.as_deref() == Some(snapshot.as_str())
                && a.turn.as_deref() == Some(turn2.as_str())
        }),
        "expected ask naming turn2: asks={asks:?} sent={sent:?}"
    );
    assert!(
        sent.is_empty(),
        "0 bytes of the log may be sent once turn2 landed: sent={sent:?}"
    );
    assert!(far.kit_mark(session).is_none());
    let mark = far.vault_mark(session);
    assert!(
        mark.as_ref()
            .is_none_or(|m| m["owed"] == json!(false) && m["links"] == json!([])),
        "vault mark must be cleared: {mark:?}"
    );

    let sess = read_session(&home, &sid1);
    let links = sess["links"].as_array().unwrap();
    assert!(
        links.contains(&json!({"room": far.room, "turn": turn1}))
            && links.contains(&json!({"room": far.room, "turn": turn2})),
        "both turns must be linked on the one session: {links:?}"
    );
    let imported_sessions = count_imported_sessions(&mut home);
    assert_eq!(imported_sessions, 1, "must stay one session");
}

#[test]
fn the_kept_proofs_hold_when_the_vault_commits_before_the_hook_gives_up() {
    let home = home_with_import();
    let room = check_proof_b(
        &home,
        "seat-before-b",
        LastPieceOrder::CommitBeforeHookGivesUp,
    );
    check_proof_c(
        &home,
        Some(room),
        "seat-before-c",
        LastPieceOrder::CommitBeforeHookGivesUp,
    );
    drop(home);
    check_proof_d_kept(LastPieceOrder::CommitBeforeHookGivesUp);
    check_proof_e(LastPieceOrder::CommitBeforeHookGivesUp);
}

#[test]
fn the_kept_proofs_hold_when_the_vault_commits_after_the_hook_gives_up() {
    let home = home_with_import();
    let room = check_proof_b(
        &home,
        "seat-after-b",
        LastPieceOrder::CommitAfterHookGivesUp,
    );
    check_proof_c(
        &home,
        Some(room),
        "seat-after-c",
        LastPieceOrder::CommitAfterHookGivesUp,
    );
    drop(home);
    check_proof_d_kept(LastPieceOrder::CommitAfterHookGivesUp);
    check_proof_e(LastPieceOrder::CommitAfterHookGivesUp);
}

#[test]
fn an_ask_that_reaches_the_vault_before_the_last_piece_keeps_one_session_and_binds_the_turn() {
    // Sub-case 1 (kit start): A1 ask reaches the vault BEFORE the held original last piece ->
    // vault answers NEXT last_offset -> held original last piece commits -> retry hands last_offset
    // (bytes go twice), gets input_unreadable -> A2 ask hears KEPT -> marks clear and ONE session stands.
    {
        let mut home = home_with_import();
        let far = FarSeat::new(&home, "seat-ask-before-1", KIT_PIECE);
        let session = "sess-ask-before-1";
        let whole = heavy_multi_piece_log(session, "ask beats last piece one", 140);
        let snapshot = sha256(whole.as_bytes());
        let last_offset = ((whole.len() - 1) / KIT_PIECE) * KIT_PIECE;

        let (turn_id, held) =
            stop_with_held_last_piece(&home, &far, session, "ask beats last piece one", &whole);

        far.door.clear_records();
        let ask_gate = far.door.arm_on_next_ask(session);
        let (ran, orig_outcome) = thread::scope(|s| {
            let next_handle = s.spawn(|| far.start("sess-ask-before-1-next", "next after race"));
            let ask_answer = ask_gate
                .answered_rx
                .recv_timeout(FAILSAFE)
                .expect("A1 ask reached vault before held last piece");
            assert_eq!(
                ask_answer["result"]["output"],
                json!({"next": last_offset}),
                "L1: ask before last piece must receive NEXT {last_offset}, not KEPT: {ask_answer}"
            );
            held.release_tx
                .send(())
                .expect("release held original last piece after A1 ask");
            let orig_outcome = held
                .answered_rx
                .recv_timeout(FAILSAFE)
                .expect("vault answered held original last piece");
            assert_eq!(
                orig_outcome.answer["result"]["answer"], "done",
                "original last piece must commit: {}",
                orig_outcome.answer
            );
            ask_gate
                .reply_release_tx
                .send(())
                .expect("deliver A1 ask answer to retry hook");
            let ran = next_handle.join().unwrap();
            (ran, orig_outcome)
        });
        assert!(ran.err.is_empty(), "retry hand-over failed: {ran:?}");

        let orig_sid = orig_outcome.answer["result"]["output"]["session"]
            .as_str()
            .expect("original commit session id")
            .to_owned();
        let ask_records = far.door.take_ask_records();
        let sent = far.door.take_sent();
        assert!(
            ask_records.iter().any(|r| {
                r.args.native == session
                    && r.args.snapshot.as_deref() == Some(snapshot.as_str())
                    && r.answer.as_ref().and_then(|a| a.pointer("/result/output"))
                        == Some(&json!({"next": last_offset}))
            }),
            "expected A1 ask answered NEXT {last_offset}: {ask_records:?}"
        );
        assert!(
            ask_records.iter().any(|r| {
                r.args.native == session
                    && r.args.snapshot.as_deref() == Some(snapshot.as_str())
                    && r.answer.as_ref().and_then(|a| a.pointer("/result/output"))
                        == Some(&json!({"session": orig_sid, "added": 0}))
            }),
            "expected A2 ask answered KEPT after original commit: {ask_records:?}"
        );
        assert!(
            !sent.is_empty(),
            "the price: retry sends bytes after an ask that beat the last piece: sent={sent:?}"
        );
        assert!(
            far.kit_mark(session).is_none(),
            "kit mark must be cleared once settled"
        );
        let mark = far.vault_mark(session);
        assert!(
            mark.as_ref().is_none_or(|m| m["owed"] == json!(false)
                && m["links"] == json!([])
                && m["unsure_version"].is_null()
                && m["misses"] == json!(0)
                && m["missed"].is_null()),
            "vault mark must be cleared per 65t rules: {mark:?}"
        );
        // 65t landed rule (state 6): settled carried mark is removed on the next non-own start.
        let clean = far.start_without_kit("sess-ask-before-1-clean", "sweep settled mark");
        assert!(clean.err.is_empty(), "{clean:?}");
        assert!(
            far.vault_mark(session).is_none(),
            "settled carried mark must be removed on next non-own start"
        );

        let (_, started_sid) = find_turn_by_text(&home, &far.room, "ask beats last piece one");
        let sid = started_sid.expect("turn must be bound to the kept session");
        assert_eq!(sid, orig_sid, "turn must bind to the one kept session");
        let sess = read_session(&home, &sid);
        assert!(
            sess["links"]
                .as_array()
                .unwrap()
                .contains(&json!({"room": far.room, "turn": turn_id})),
            "turn must appear in session links: {sess}"
        );
        assert_eq!(
            count_imported_sessions(&mut home),
            1,
            "version must be kept once as ONE session"
        );
    }

    // Sub-case 2 (kit start): A1 ask reaches the vault BEFORE the held original last piece ->
    // retry hands last_offset and commits FIRST -> held original last piece arrives late ->
    // still ONE session, turn bound, marks cleared and removed per 65t rules.
    {
        let mut home = home_with_import();
        let far = FarSeat::new(&home, "seat-ask-before-2", KIT_PIECE);
        let session = "sess-ask-before-2";
        let whole = heavy_multi_piece_log(session, "ask beats last piece two", 140);
        let last_offset = ((whole.len() - 1) / KIT_PIECE) * KIT_PIECE;

        let (turn_id, held) =
            stop_with_held_last_piece(&home, &far, session, "ask beats last piece two", &whole);

        far.door.clear_records();
        let ask_gate = far.door.arm_on_next_ask(session);
        let (ran, late_orig) = thread::scope(|s| {
            let next_handle =
                s.spawn(|| far.start("sess-ask-before-2-next", "retry commits first"));
            let ask_answer = ask_gate
                .answered_rx
                .recv_timeout(FAILSAFE)
                .expect("A1 ask reached vault before held last piece");
            assert_eq!(
                ask_answer["result"]["output"],
                json!({"next": last_offset}),
                "L1: ask before last piece must receive NEXT {last_offset}: {ask_answer}"
            );
            ask_gate
                .reply_release_tx
                .send(())
                .expect("let retry send last piece and commit first");
            let ran = next_handle.join().unwrap();
            held.release_tx
                .send(())
                .expect("release late original last piece after retry committed");
            let late_orig = held
                .answered_rx
                .recv_timeout(FAILSAFE)
                .expect("vault answered late original last piece");
            (ran, late_orig)
        });
        assert!(ran.err.is_empty(), "retry commit failed: {ran:?}");
        assert!(
            late_orig.answer.is_object(),
            "late original last piece got a vault answer: {}",
            late_orig.answer
        );
        let sent = far.door.take_sent();
        assert!(
            sent.iter().any(|s| s.offset == Some(last_offset)),
            "retry must have handed last_offset: sent={sent:?}"
        );
        assert!(far.kit_mark(session).is_none());
        let mark = far.vault_mark(session);
        assert!(
            mark.as_ref().is_none_or(|m| m["owed"] == json!(false)
                && m["links"] == json!([])
                && m["unsure_version"].is_null()
                && m["misses"] == json!(0)),
            "vault mark must be cleared: {mark:?}"
        );
        let clean = far.start_without_kit("sess-ask-before-2-clean", "sweep settled mark");
        assert!(clean.err.is_empty(), "{clean:?}");
        assert!(far.vault_mark(session).is_none());

        let (_, started_sid) = find_turn_by_text(&home, &far.room, "ask beats last piece two");
        let sid = started_sid.expect("turn must be bound");
        let sess = read_session(&home, &sid);
        assert!(
            sess["links"]
                .as_array()
                .unwrap()
                .contains(&json!({"room": far.room, "turn": turn_id}))
        );
        assert_eq!(
            count_imported_sessions(&mut home),
            1,
            "late original last piece must never create a second session"
        );
    }

    // Sub-case 3 (no-kit A3 start): A3 ask reaches vault BEFORE held last piece -> gets NEXT ->
    // 65t landed rules keep mark owed with misses=1 and unsure_version intact -> held last piece
    // commits -> next A3 ask hears KEPT with 0 bytes and clears/removes the mark.
    {
        let mut home = home_with_import();
        let far = FarSeat::new(&home, "seat-ask-before-3", KIT_PIECE);
        let session = "sess-ask-before-3";
        let whole = heavy_multi_piece_log(session, "no kit ask beats last piece", 140);
        let snapshot = sha256(whole.as_bytes());
        let last_offset = ((whole.len() - 1) / KIT_PIECE) * KIT_PIECE;

        let (turn_id, held) =
            stop_with_held_last_piece(&home, &far, session, "no kit ask beats last piece", &whole);

        far.door.clear_records();
        let _ = far.start_without_kit("sess-ask-before-3-early", "a3 before last piece");
        let early_asks = far.door.take_ask_records();
        assert!(
            early_asks.iter().any(|r| {
                r.args.native == session
                    && r.args.snapshot.as_deref() == Some(snapshot.as_str())
                    && r.answer.as_ref().and_then(|a| a.pointer("/result/output"))
                        == Some(&json!({"next": last_offset}))
            }),
            "L1: A3 ask before last piece must hear NEXT {last_offset}: {early_asks:?}"
        );
        let mid_mark = far
            .vault_mark(session)
            .expect("65t: mark survives unkept A3 ask");
        assert_eq!(mid_mark["owed"], json!(true), "{mid_mark}");
        assert_eq!(mid_mark["misses"], json!(1), "{mid_mark}");
        assert!(mid_mark["unsure_version"].is_object(), "{mid_mark}");
        assert!(
            !mid_mark["links"].as_array().unwrap().is_empty(),
            "{mid_mark}"
        );

        held.release_tx
            .send(())
            .expect("release held last piece after early A3 ask");
        let orig_outcome = held
            .answered_rx
            .recv_timeout(FAILSAFE)
            .expect("vault committed held last piece");
        assert_eq!(orig_outcome.answer["result"]["answer"], "done");

        far.door.clear_records();
        let ran = far.start_without_kit("sess-ask-before-3-kept", "a3 after commit");
        assert!(ran.err.is_empty(), "{ran:?}");
        assert!(far.door.take_sent().is_empty(), "0 bytes on KEPT A3");
        assert!(
            far.vault_mark(session).is_none(),
            "65t: A3 KEPT clears and removes carried mark"
        );
        let (_, started_sid) = find_turn_by_text(&home, &far.room, "no kit ask beats last piece");
        let sid = started_sid.expect("turn bound");
        let sess = read_session(&home, &sid);
        assert!(
            sess["links"]
                .as_array()
                .unwrap()
                .contains(&json!({"room": far.room, "turn": turn_id}))
        );
        assert_eq!(count_imported_sessions(&mut home), 1);
    }
}

#[test]
fn an_ask_by_another_holder_or_place_gets_a_strangers_answer() {
    let home = home_with_import();
    let alice = home.seat("alice-f");
    let bob = home.seat("bob-f");
    home.member(&alice);
    home.member(&bob);
    let place2 = world();
    home.member_at(&alice, &place2);

    let room = home.room(&[&alice, &bob]);
    let post = home.post(&room, "turn for alice", json!([]));
    let turn1 = home.owner("talk.turn.post", post)["turn"]
        .as_str()
        .unwrap()
        .to_owned();
    let post2 = home.post(&room, "unbound turn", json!([]));
    let turn2 = home.owner("talk.turn.post", post2)["turn"]
        .as_str()
        .unwrap()
        .to_owned();

    let raw = claude_exchange("sess-f", 0, "private work", "private reply");
    let raw_bytes = raw.as_bytes();
    let split = raw_bytes.len() / 2;
    let snapshot = sha256(raw_bytes);
    let total = raw_bytes.len() as u64;

    // 1. In flight (Piece 0 staged): alice sees `next: split`; bob and alice@place2 see `next: 0`.
    let ack = home.by(
        &alice,
        "import.session",
        json!({
            "harness": "claude-code",
            "native": "sess-f",
            "bytes": raw_bytes[..split].to_vec(),
            "snapshot": snapshot,
            "offset": 0,
            "total": total,
            "room": room,
            "turn": turn1,
        }),
    );
    assert_eq!(ack["next"].as_u64(), Some(split as u64));

    let ask_args = json!({
        "harness": "claude-code",
        "native": "sess-f",
        "bytes": [],
        "snapshot": snapshot,
        "total": total,
        "room": room,
        "turn": turn1,
    });
    let ask_no_turn = json!({
        "harness": "claude-code",
        "native": "sess-f",
        "bytes": [],
        "snapshot": snapshot,
        "total": total,
    });

    assert_eq!(
        home.by(&alice, "import.session", ask_args.clone())["next"].as_u64(),
        Some(split as u64)
    );
    let bob_in_flight = home.by(&bob, "import.session", ask_args.clone());
    assert_eq!(
        bob_in_flight,
        json!({"next": 0}),
        "stranger holder in flight"
    );
    let place2_in_flight = home.call_as(&alice, &place2, "import.session", ask_no_turn.clone());
    assert_eq!(
        place2_in_flight["result"]["output"],
        json!({"next": 0}),
        "same holder at another place in flight"
    );

    // 2. After landing: alice gets KEPT for turn1 (and NEXT 0 for unbound turn2); bob and alice@place2 get NEXT 0.
    let landed = home.by(
        &alice,
        "import.session",
        json!({
            "harness": "claude-code",
            "native": "sess-f",
            "bytes": raw_bytes[split..].to_vec(),
            "snapshot": snapshot,
            "offset": split,
            "total": total,
            "room": room,
            "turn": turn1,
        }),
    );
    let sid = landed["session"].as_str().unwrap().to_owned();

    assert_eq!(
        home.by(&alice, "import.session", ask_args.clone()),
        json!({"session": sid, "added": 0})
    );
    assert_eq!(
        home.by(&alice, "import.session", ask_no_turn.clone()),
        json!({"session": sid, "added": 0})
    );
    assert_eq!(
        home.by(
            &alice,
            "import.session",
            json!({
                "harness": "claude-code",
                "native": "sess-f",
                "bytes": [],
                "snapshot": snapshot,
                "total": total,
                "room": room,
                "turn": turn2,
            }),
        ),
        json!({"next": 0}),
        "unbound turn must not be answered KEPT"
    );
    assert_eq!(
        home.by(&bob, "import.session", ask_args),
        json!({"next": 0}),
        "another holder must get stranger's answer"
    );
    assert_eq!(
        home.by(&bob, "import.session", ask_no_turn.clone()),
        json!({"next": 0}),
        "another holder without turn must get stranger's answer"
    );
    let place2_after = home.call_as(&alice, &place2, "import.session", ask_no_turn);
    assert_eq!(
        place2_after["result"]["output"],
        json!({"next": 0}),
        "same holder at another place must get stranger's answer"
    );
}

#[test]
fn an_ask_after_the_sessions_erase_answers_as_for_a_version_never_seen() {
    let mut home = home_with_import();
    let seat = home.seat("seat-i");
    home.member(&seat);
    let room = home.room(&[&seat]);
    let post = home.post(&room, "turn to erase", json!([]));
    let turn1 = home.owner("talk.turn.post", post)["turn"]
        .as_str()
        .unwrap()
        .to_owned();

    let raw = claude_exchange("sess-i", 0, "ephemeral question", "ephemeral answer");
    let raw_bytes = raw.as_bytes();
    let split = raw_bytes.len() / 2;
    let snapshot = sha256(raw_bytes);
    let total = raw_bytes.len() as u64;

    home.by(
        &seat,
        "import.session",
        json!({
            "harness": "claude-code",
            "native": "sess-i",
            "bytes": raw_bytes[..split].to_vec(),
            "snapshot": snapshot,
            "offset": 0,
            "total": total,
            "room": room,
            "turn": turn1,
        }),
    );
    let landed = home.by(
        &seat,
        "import.session",
        json!({
            "harness": "claude-code",
            "native": "sess-i",
            "bytes": raw_bytes[split..].to_vec(),
            "snapshot": snapshot,
            "offset": split,
            "total": total,
            "room": room,
            "turn": turn1,
        }),
    );
    let sid_str = landed["session"].as_str().unwrap().to_owned();
    let sid: Id = read(&landed["session"]);

    let ask_with_turn = json!({
        "harness": "claude-code",
        "native": "sess-i",
        "bytes": [],
        "snapshot": snapshot,
        "total": total,
        "room": room,
        "turn": turn1,
    });
    let ask_no_turn = json!({
        "harness": "claude-code",
        "native": "sess-i",
        "bytes": [],
        "snapshot": snapshot,
        "total": total,
    });
    assert_eq!(
        home.by(&seat, "import.session", ask_with_turn.clone()),
        json!({"session": sid_str, "added": 0})
    );

    // Find the `memory.session` row key and erase it via `memory.erase`.
    home.stop();
    let sid_stored = sid.to_stored();
    let rows_before = home.machine.stored_rows();
    assert!(
        rows_before
            .iter()
            .any(|(k, _)| k.table == TABLE_SESSION_KEPT),
        "kept record row must exist before erase"
    );
    let session_key: RowKey = rows_before
        .into_iter()
        .find_map(|(k, _)| {
            (k.table == TABLE_SESSION
                && k.key.len() >= 33
                && k.key[k.key.len() - 33..] == sid_stored)
                .then_some(k)
        })
        .expect("memory.session row");
    home.open();

    home.owner("memory.erase", json!(session_key));

    assert_eq!(
        home.by(&seat, "import.session", ask_with_turn),
        json!({"next": 0}),
        "ask with turn after erase must answer as never seen"
    );
    assert_eq!(
        home.by(&seat, "import.session", ask_no_turn),
        json!({"next": 0}),
        "ask without turn after erase must answer as never seen"
    );

    home.stop();
    let rows_after = home.machine.stored_rows();
    assert!(
        !rows_after
            .iter()
            .any(|(k, _)| k.table == TABLE_SESSION_KEPT),
        "no row of gate.session_kept may remain after memory.erase"
    );
}

#[test]
fn an_answer_the_asker_does_not_know_is_not_kept() {
    let home = home_with_import();
    let far = FarSeat::new(&home, "seat-r4", KIT_PIECE);

    // Exercise all unknown/non-kept ask answers: older program's refusal, NEXT, dropped/none, unknown JSON shape.
    let cases = [
        ("older-refusal", AskOverride::OlderRefusal),
        ("next-zero", AskOverride::Next(0)),
        ("no-answer", AskOverride::DropConnection),
        (
            "unknown-shape",
            AskOverride::UnknownJson(json!({"status": "maybe"})),
        ),
    ];

    for (label, mode) in cases {
        let session = format!("sess-r4-{label}");
        let whole = heavy_multi_piece_log(&session, &format!("prompt {label}"), 120);
        let (turn_id, _) = run_unanswered_last_piece(
            &home,
            &far,
            &session,
            &format!("prompt {label}"),
            &whole,
            LastPieceOrder::CommitAfterHookGivesUp,
        );

        // 1. At `hook start` without kit (A3): an unknown/non-kept answer MUST NOT clear the mark.
        far.door.clear_records();
        far.door.set_ask_override(Some(mode.clone()));
        let _ = far.start_without_kit(&format!("start-{label}"), "probe without kit");
        let asks = far.door.take_asks();
        assert!(!asks.is_empty(), "{label}: A3 must have asked");
        let mark = far
            .vault_mark(&session)
            .expect("mark must survive non-kept answer");
        assert_eq!(
            mark["owed"],
            json!(true),
            "{label}: non-kept answer must leave mark owed: {mark}"
        );
        assert!(
            !mark["links"].as_array().unwrap().is_empty(),
            "{label}: non-kept answer must leave turn owed: {mark}"
        );

        // 2. At next far hand-over (A1): non-kept answer falls back as today (hands bytes / rewinds)
        //    and settles without falsely claiming KEPT on the unknown answer alone.
        far.door.clear_records();
        let ran = far.start(&format!("next-{label}"), &format!("after {label}"));
        assert!(
            ran.err.is_empty(),
            "{label}: fallback hand-over failed: {ran:?}"
        );
        let sent = far.door.take_sent();
        assert!(
            !sent.is_empty(),
            "{label}: non-kept answer must proceed by handing bytes as today"
        );
        far.door.set_ask_override(None);

        let (_, sid) = find_turn_by_text(&home, &far.room, &format!("prompt {label}"));
        let sid = sid.expect("session linked");
        let sess = read_session(&home, &sid);
        assert!(
            sess["links"]
                .as_array()
                .unwrap()
                .contains(&json!({"room": far.room, "turn": turn_id}))
        );
    }
}

#[test]
fn the_snapshot_stands_only_in_the_gates_custody_and_the_seats_mark() {
    let mut home = home_with_import();
    let seat = home.seat("seat-l4");
    let reader = home.seat("reader-l4");
    home.member(&seat);
    home.member(&reader);
    let room = home.room(&[&seat, &reader]);
    let post = home.post(&room, "secret turn", json!([]));
    let turn1 = home.owner("talk.turn.post", post)["turn"]
        .as_str()
        .unwrap()
        .to_owned();

    let secret = format!("sk-ant-api03-{}", "Qx7".repeat(31));
    let raw = claude_exchange(
        "sess-l4",
        0,
        "check token",
        &format!("token is {secret} end"),
    );
    let raw_bytes = raw.as_bytes();
    let split = raw.find("sk-ant-api03-").unwrap() + 10;
    let snapshot = sha256(raw_bytes);
    let snapshot_upper = snapshot.to_ascii_uppercase();
    let snapshot_raw_bytes = hex::decode::<32>(&snapshot).expect("32-byte sha256");
    let total = raw_bytes.len() as u64;

    // Also compute the old unkeyed upload prefix to confirm nothing computed from `snapshot` without a key leaks.
    let place_val: Place = read(&home.place);
    let ingester_id: Id = read(&seat.id);
    let place_bytes = postcard::to_allocvec(&place_val).unwrap();
    let unkeyed_upload_prefix = Id::of(
        Purpose::new("gate.session_upload"),
        &[
            &place_bytes,
            &ingester_id.to_stored(),
            b"claude-code",
            b"\0",
            b"sess-l4",
            b"\0",
            snapshot.as_bytes(),
            &total.to_be_bytes(),
        ],
    );
    let unkeyed_prefix_stored = unkeyed_upload_prefix.to_stored();
    let unkeyed_prefix_hex = unkeyed_upload_prefix.to_hex();

    let forbidden: Vec<(&str, Vec<u8>)> = vec![
        ("clear secret", secret.as_bytes().to_vec()),
        ("snapshot hex", snapshot.as_bytes().to_vec()),
        ("snapshot upper hex", snapshot_upper.as_bytes().to_vec()),
        ("snapshot raw sha256", snapshot_raw_bytes.to_vec()),
        (
            "unkeyed upload prefix bytes",
            unkeyed_prefix_stored.to_vec(),
        ),
        (
            "unkeyed upload prefix hex",
            unkeyed_prefix_hex.as_bytes().to_vec(),
        ),
    ];

    let check_bytes = |where_name: &str, buf: &[u8]| {
        for (label, needle) in &forbidden {
            assert!(
                !contains_subslice(buf, needle),
                "L4 violation: `{label}` leaked into {where_name}"
            );
        }
    };

    // 1. Stage Piece 0 (splits right across the secret!), check answer, receipt, and staged row.
    let ack_full = home.call_as(
        &seat,
        &home.place,
        "import.session",
        json!({
            "harness": "claude-code",
            "native": "sess-l4",
            "bytes": raw_bytes[..split].to_vec(),
            "snapshot": snapshot,
            "offset": 0,
            "total": total,
            "room": room,
            "turn": turn1,
        }),
    );
    assert_eq!(
        ack_full["result"]["output"]["next"].as_u64(),
        Some(split as u64)
    );
    check_bytes("piece 0 answer+receipt", ack_full.to_string().as_bytes());

    home.stop();
    let staged_rows = home.machine.stored_rows();
    assert!(
        staged_rows
            .iter()
            .any(|(k, _)| k.table == TABLE_SESSION_UPLOAD),
        "staged piece must exist in gate.session_upload"
    );
    for (k, r) in &staged_rows {
        check_bytes(&format!("staged key {}", k.table), &k.key);
        check_bytes(&format!("staged body {}", k.table), &r.body);
    }
    home.open();

    // 2. Send Piece 1 (lands), check answer and receipt.
    let land_full = home.call_as(
        &seat,
        &home.place,
        "import.session",
        json!({
            "harness": "claude-code",
            "native": "sess-l4",
            "bytes": raw_bytes[split..].to_vec(),
            "snapshot": snapshot,
            "offset": split,
            "total": total,
            "room": room,
            "turn": turn1,
        }),
    );
    let sid = land_full["result"]["output"]["session"]
        .as_str()
        .expect("session id")
        .to_owned();
    check_bytes("piece 1 answer+receipt", land_full.to_string().as_bytes());

    // 3. Issue an ask, check answer and receipt.
    let ask_full = home.call_as(
        &seat,
        &home.place,
        "import.session",
        json!({
            "harness": "claude-code",
            "native": "sess-l4",
            "bytes": [],
            "snapshot": snapshot,
            "total": total,
            "room": room,
            "turn": turn1,
        }),
    );
    assert_eq!(
        ask_full["result"]["output"],
        json!({"session": sid, "added": 0})
    );
    check_bytes("ask answer+receipt", ask_full.to_string().as_bytes());

    // 4. Reader in the same place sees masked bytes and never sees the snapshot or clear secret.
    let reader_view = home.call_as(
        &reader,
        &home.place,
        "talk.read.session",
        json!({"session": sid, "after": null, "binding": null, "offset": null}),
    );
    check_bytes(
        "reader talk.read.session",
        reader_view.to_string().as_bytes(),
    );
    let room_view = home.turns(&room, 50);
    check_bytes("room turns", room_view.to_string().as_bytes());

    // 5. Inspect every stored row (pack rows, receipts, Gate tables) and every stored blob.
    home.stop();
    let rows = home.machine.stored_rows();
    assert!(
        rows.iter().any(|(k, _)| k.table == TABLE_SESSION_KEPT),
        "gate.session_kept must hold the landed record"
    );
    assert!(
        !rows.iter().any(|(k, _)| k.table == TABLE_SESSION_UPLOAD),
        "staged upload pieces must be cleaned up on commit"
    );
    assert!(
        !rows
            .iter()
            .any(|(k, _)| k.table == TABLE_HELD || k.table == TABLE_WAITING),
        "no held or waiting rows"
    );
    assert!(
        rows.iter().any(|(k, _)| k.table == TABLE_SESSION_SPAN),
        "secret span must be sealed in gate.session_span"
    );
    assert!(
        rows.iter().any(|(k, _)| k.table == TABLE_SESSION_BINDING),
        "span binding must exist in gate.session_binding"
    );

    for (k, r) in &rows {
        let is_receipt =
            [TABLE_RECEIPT, TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE].contains(&k.table);
        let label = if is_receipt {
            format!("receipt table {}", k.table)
        } else {
            format!("table {}", k.table)
        };
        check_bytes(&format!("{label} key"), &k.key);
        check_bytes(&format!("{label} body"), &r.body);
    }

    // Check every stored blob as well.
    {
        let store = home.machine.closed_store();
        for (hash, _) in store.blobs_in_use() {
            if let Ok(Some(bytes)) = store.blob(&hash) {
                check_bytes("stored blob", &bytes);
            }
        }
    }

    // 6. Far hook hand-over printed lines (stdout & stderr) and mark never leak the clear secret,
    //    and printed lines never hold the snapshot or anything computed from it.
    home.open();
    let far = FarSeat::in_room(&home, room.clone(), "seat-l4-far", 1024);
    let far_session = "sess-l4-far";
    let far_secret = format!("sk-ant-api03-{}", "Kw8".repeat(31));
    let far_log = format!(
        "{}{}",
        claude_exchange(far_session, 0, "first line", &"padding words ".repeat(120)),
        claude_exchange(
            far_session,
            1,
            "secret line",
            &format!("token {far_secret} done")
        )
    );
    let far_snap = sha256(far_log.as_bytes());
    let ran_start = far.start(far_session, "secret line");
    fs::write(far.log(far_session), &far_log).unwrap();
    let ran_stop = far.stop(far_session);
    for (where_name, s) in [
        ("far start stdout", &ran_start.out),
        ("far start stderr", &ran_start.err),
        ("far stop stdout", &ran_stop.out),
        ("far stop stderr", &ran_stop.err),
    ] {
        assert!(
            !s.contains(&far_secret) && !s.contains(&far_snap),
            "L4 violation in {where_name}: {s}"
        );
    }
    if let Some(mark) = far.vault_mark(far_session) {
        assert!(
            !mark.to_string().contains(&far_secret),
            "clear secret must never stand in vault mark"
        );
    }
}

use host_node::hook::{HARNESS_GONE_GRACE_SECONDS, OPEN_TURNS};
use std::time::{SystemTime, UNIX_EPOCH};

const WAITED_DAYS_SECS: u64 = 7 * 86_400;

fn now_nanos() -> u64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(since.as_nanos()).unwrap_or(u64::MAX)
}

fn edit_vault_mark(far: &FarSeat, session: &str, f: impl FnOnce(&mut Value)) {
    let path = far.vault_mark_path(session);
    let mut mark: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    f(&mut mark);
    fs::write(&path, mark.to_string()).unwrap();
}

fn write_vault_mark(far: &FarSeat, session: &str, mark: &Value) {
    let path = far.vault_mark_path(session);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, mark.to_string()).unwrap();
}

fn remove_kit_mark(far: &FarSeat, session: &str) {
    let root = far
        .home_dir
        .path()
        .join(".local/state/oneiron")
        .join(SESSION_LOGS);
    let Ok(dirs) = fs::read_dir(root) else {
        return;
    };
    for dir in dirs.flatten() {
        let Ok(entries) = fs::read_dir(dir.path()) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(bytes) = fs::read(entry.path()) else {
                continue;
            };
            let Ok(val) = serde_json::from_slice::<Value>(&bytes) else {
                continue;
            };
            if val["session"] == session {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

fn erase_session(home: &mut Home, sid_str: &str) {
    let sid: Id = read(&json!(sid_str));
    let sid_stored = sid.to_stored();
    home.stop();
    let session_key: RowKey = home
        .machine
        .stored_rows()
        .into_iter()
        .find_map(|(k, _)| {
            (k.table == TABLE_SESSION
                && k.key.len() >= 33
                && k.key[k.key.len() - 33..] == sid_stored)
                .then_some(k)
        })
        .expect("memory.session row");
    home.open();
    home.owner("memory.erase", json!(session_key));
}

#[test]
fn an_unkept_carried_marks_ask_backs_off_as_a_missed_hand_over_does() {
    let mut home = home_with_import();
    let far_next = FarSeat::new(&home, "seat-bo-next", KIT_PIECE);
    let room = far_next.room.clone();

    // 1. Real NEXT answer (after memory.erase): counts each try up to TRIED_AT_ONCE (3), then backs off
    //    for 60 s (`60 << 0`) and 120 s (`60 << 1`) just like a missed local hand-over.
    {
        let far = far_next;
        let session = "sess-bo-next";
        let whole = heavy_multi_piece_log(session, "backoff on next", 140);
        let snapshot = sha256(whole.as_bytes());
        let (_, sid) = run_unanswered_last_piece(
            &home,
            &far,
            session,
            "backoff on next",
            &whole,
            LastPieceOrder::CommitAfterHookGivesUp,
        );
        erase_session(&mut home, &sid);

        for attempt in 1_u64..=3 {
            far.door.clear_records();
            let _ = far.start_without_kit(&format!("bo-next-{attempt}"), "probe next");
            let asks = far.door.take_asks();
            assert_eq!(asks.len(), 1, "attempt {attempt} must ask: {asks:?}");
            let mark = far.vault_mark(session).expect("mark must survive");
            assert_eq!(
                mark["misses"],
                json!(attempt),
                "attempt {attempt} must increment misses: {mark}"
            );
            assert!(
                mark["tried"].as_u64().unwrap_or(0) > 0,
                "attempt {attempt} must record tried timestamp: {mark}"
            );
            assert!(
                mark["unsure_version"].is_object(),
                "unsure_version stays set while unkept: {mark}"
            );
            assert!(
                !mark["missed"].to_string().contains(&snapshot),
                "L4: missed line must never hold the snapshot: {mark}"
            );
        }

        // 4th start immediately: backed off (0 asks).
        far.door.clear_records();
        let _ = far.start_without_kit("bo-next-4", "backed off 60s");
        assert!(
            far.door.take_asks().is_empty(),
            "4th start within 60 s must back off and not ask"
        );
        assert_eq!(far.vault_mark(session).unwrap()["misses"], json!(3));

        // Past the 60 s window (`60 << 0`): asks again and increments misses to 4.
        let past_60 = now_nanos().saturating_sub(90 * 1_000_000_000);
        edit_vault_mark(&far, session, |m| m["tried"] = json!(past_60));
        far.door.clear_records();
        let _ = far.start_without_kit("bo-next-5", "past 60s");
        assert_eq!(far.door.take_asks().len(), 1, "must ask once 60 s elapsed");
        assert_eq!(far.vault_mark(session).unwrap()["misses"], json!(4));

        // At 90 s with misses=4, still inside the 120 s window (`60 << 1`): must back off.
        let inside_120 = now_nanos().saturating_sub(90 * 1_000_000_000);
        edit_vault_mark(&far, session, |m| m["tried"] = json!(inside_120));
        far.door.clear_records();
        let _ = far.start_without_kit("bo-next-6", "inside 120s");
        assert!(
            far.door.take_asks().is_empty(),
            "at misses=4, 90 s < 120 s must still back off"
        );
    }

    // 2. Unknown answer (older refusal and unknown JSON shape): counts tries and backs off.
    {
        let far = FarSeat::in_room(&home, room.clone(), "seat-bo-unk", KIT_PIECE);
        let session = "sess-bo-unk";
        let whole = heavy_multi_piece_log(session, "backoff on unknown", 120);
        let _ = run_unanswered_last_piece(
            &home,
            &far,
            session,
            "backoff on unknown",
            &whole,
            LastPieceOrder::CommitAfterHookGivesUp,
        );

        let modes = [
            AskOverride::OlderRefusal,
            AskOverride::UnknownJson(json!({"status": "maybe"})),
            AskOverride::UnknownJson(json!({"session": "s", "added": 1})),
        ];
        for (i, mode) in modes.into_iter().enumerate() {
            far.door.set_ask_override(Some(mode));
            far.door.clear_records();
            let _ = far.start_without_kit(&format!("bo-unk-{}", i + 1), "probe unknown");
            assert_eq!(far.door.take_asks().len(), 1);
            assert_eq!(
                far.vault_mark(session).unwrap()["misses"],
                json!((i + 1) as u64)
            );
        }
        far.door.clear_records();
        let _ = far.start_without_kit("bo-unk-4", "backed off unknown");
        assert!(
            far.door.take_asks().is_empty(),
            "4th start on Unknown must back off"
        );
        far.door.set_ask_override(None);
    }

    // 3. No answer (connection dropped): counts tries and backs off.
    {
        let far = FarSeat::in_room(&home, room.clone(), "seat-bo-none", KIT_PIECE);
        let session = "sess-bo-none";
        let whole = heavy_multi_piece_log(session, "backoff on no answer", 120);
        let _ = run_unanswered_last_piece(
            &home,
            &far,
            session,
            "backoff on no answer",
            &whole,
            LastPieceOrder::CommitAfterHookGivesUp,
        );

        far.door.set_ask_override(Some(AskOverride::DropConnection));
        for attempt in 1_u64..=3 {
            far.door.clear_records();
            let _ = far.start_without_kit(&format!("bo-none-{attempt}"), "probe drop");
            assert_eq!(far.door.take_asks().len(), 1);
            assert_eq!(far.vault_mark(session).unwrap()["misses"], json!(attempt));
        }
        far.door.clear_records();
        let _ = far.start_without_kit("bo-none-4", "backed off drop");
        assert!(
            far.door.take_asks().is_empty(),
            "4th start on NoAnswer must back off"
        );
        far.door.set_ask_override(None);
    }
}

#[test]
fn an_unkept_carried_mark_is_let_go_after_the_waited_days() {
    let mut home = home_with_import();
    let far_exp1 = FarSeat::new(&home, "seat-exp-1", KIT_PIECE);
    let room = far_exp1.room.clone();

    // Case 1: unkept carried mark (real SSH `harness far ...`), not waiting (`misses < 3`), aged past 7 days:
    // `let_go` removes it BEFORE A3 asks, and prints the 7-day let-go line.
    {
        let far = far_exp1;
        let session = "sess-exp-1";
        let whole = heavy_multi_piece_log(session, "expire unkept mark", 140);
        let (_, sid) = run_unanswered_last_piece(
            &home,
            &far,
            session,
            "expire unkept mark",
            &whole,
            LastPieceOrder::CommitAfterHookGivesUp,
        );
        erase_session(&mut home, &sid);

        // Fresh: still asks and stays.
        far.door.clear_records();
        let _ = far.start_without_kit("exp-fresh", "still fresh");
        assert_eq!(far.door.take_asks().len(), 1, "fresh mark must still ask");
        assert!(far.vault_mark(session).is_some());

        // Aged past WAITED_DAYS (7 days + 60 s): must be let go with 0 asks.
        let aged = now_nanos().saturating_sub((WAITED_DAYS_SECS + 60) * 1_000_000_000);
        edit_vault_mark(&far, session, |m| m["at"] = json!(aged));

        far.door.clear_records();
        let ran = far.start_without_kit("exp-old", "past seven days");
        assert!(
            far.door.take_asks().is_empty(),
            "expired mark must not be asked: {ran:?}"
        );
        assert!(
            far.vault_mark(session).is_none(),
            "expired carried mark must be removed from session-logs"
        );
        assert!(
            ran.err
                .contains("did not come in 7 days: its mark is let go"),
            "expected 7-day let-go message on stderr: {ran:?}"
        );
    }

    // Case 2: unkept carried mark that is ALSO backed off (`waits() == true`), on a kit start (`from_kit == true`):
    // still expires after WAITED_DAYS even while backed off and even when a far kit starts another session.
    {
        let far = FarSeat::in_room(&home, room.clone(), "seat-exp-2", KIT_PIECE);
        let session = "sess-exp-2";
        let whole = heavy_multi_piece_log(session, "expire backed off mark", 120);
        let _ = run_unanswered_last_piece(
            &home,
            &far,
            session,
            "expire backed off mark",
            &whole,
            LastPieceOrder::CommitAfterHookGivesUp,
        );
        // Simulate far machine lost (no kit mark to retry).
        remove_kit_mark(&far, session);

        let now = now_nanos();
        let aged = now.saturating_sub((WAITED_DAYS_SECS + 60) * 1_000_000_000);
        edit_vault_mark(&far, session, |m| {
            m["at"] = json!(aged);
            m["misses"] = json!(5);
            m["tried"] = json!(now);
        });

        far.door.clear_records();
        let ran = far.start("exp-kit-next", "kit start cleans expired");
        assert!(
            far.door.take_asks().is_empty(),
            "expired mark must not be asked on kit start: {ran:?}"
        );
        assert!(
            far.vault_mark(session).is_none(),
            "expired backed-off carried mark must be removed"
        );
        assert!(
            ran.err
                .contains("did not come in 7 days: its mark is let go"),
            "expected 7-day let-go message on stderr: {ran:?}"
        );
    }
}

#[test]
fn a_recovery_ask_that_meets_no_door_or_no_import_stops_the_round_as_a_hand_over_does() {
    // Part 1: Miss::NoAnswer stops the round immediately; Miss::This continues to the next mark.
    {
        let home = home_with_import();
        let far = FarSeat::new(&home, "seat-stop-a", KIT_PIECE);
        let s1 = "sess-stop-1";
        let s2 = "sess-stop-2";
        let w1 = heavy_multi_piece_log(s1, "stop round first", 120);
        let w2 = heavy_multi_piece_log(s2, "stop round second", 120);
        let _ = run_unanswered_last_piece(
            &home,
            &far,
            s1,
            "stop round first",
            &w1,
            LastPieceOrder::CommitAfterHookGivesUp,
        );
        remove_kit_mark(&far, s1);
        let _ = run_unanswered_last_piece(
            &home,
            &far,
            s2,
            "stop round second",
            &w2,
            LastPieceOrder::CommitAfterHookGivesUp,
        );
        remove_kit_mark(&far, s2);
        assert!(far.vault_mark(s1).unwrap()["unsure_version"].is_object());
        assert!(far.vault_mark(s2).unwrap()["unsure_version"].is_object());

        // Add a local owed mark newer than both carried marks: a stopped round must not reach it either.
        let s3 = "sess-stop-local";
        let local_log = far.home_dir.path().join("logs/sess-stop-local.jsonl");
        fs::write(
            &local_log,
            claude_exchange(s3, 0, "local ask", "local said"),
        )
        .unwrap();
        let base_at = now_nanos().saturating_sub(120 * 1_000_000_000);
        edit_vault_mark(&far, s1, |m| {
            m["at"] = json!(base_at);
            m["misses"] = json!(0);
            m["missed"] = Value::Null;
        });
        edit_vault_mark(&far, s2, |m| {
            m["at"] = json!(base_at + 10_000_000_000);
            m["misses"] = json!(0);
            m["missed"] = Value::Null;
        });
        write_vault_mark(
            &far,
            s3,
            &json!({
                "session": s3,
                "at": base_at + 20_000_000_000_u64,
                "log": local_log,
                "named": true,
                "place": far.place.to_string(),
                "runs": "machine local\nharness 999999999/1",
                "owed": true,
            }),
        );

        // NoAnswer on ask: asks ONLY s1, stops before s2 and before local mark s3.
        far.door.set_ask_override(Some(AskOverride::DropConnection));
        far.door.clear_records();
        let _ = far.start_without_kit("probe-no-answer", "door unreachable");
        let asks = far.door.take_asks();
        let sent = far.door.take_sent();
        assert_eq!(
            asks.iter().map(|a| a.native.as_str()).collect::<Vec<_>>(),
            vec![s1],
            "NoAnswer must stop the recovery round after the first mark: asks={asks:?}"
        );
        assert!(
            sent.is_empty(),
            "NoAnswer must stop before any local mark behind it: sent={sent:?}"
        );
        let m1 = far.vault_mark(s1).unwrap();
        let m2 = far.vault_mark(s2).unwrap();
        assert_eq!(m1["misses"], json!(1), "first mark counts the miss: {m1}");
        assert!(m1["missed"].is_string(), "first mark records missed: {m1}");
        assert_eq!(
            m2["misses"],
            json!(0),
            "second mark must remain untouched: {m2}"
        );
        assert!(m2["missed"].is_null(), "second mark untouched: {m2}");

        // Contrast: Miss::This (older program refusal) does NOT stop the round; both s1 and s2 are asked.
        edit_vault_mark(&far, s1, |m| {
            m["misses"] = json!(0);
            m["missed"] = Value::Null;
        });
        far.door.set_ask_override(Some(AskOverride::OlderRefusal));
        far.door.clear_records();
        let _ = far.start_without_kit("probe-this", "per-item refusal continues");
        let asks = far.door.take_asks();
        assert_eq!(
            asks.iter().map(|a| a.native.as_str()).collect::<Vec<_>>(),
            vec![s1, s2],
            "Miss::This must continue to the next mark: asks={asks:?}"
        );
        assert_eq!(far.vault_mark(s1).unwrap()["misses"], json!(1));
        assert_eq!(far.vault_mark(s2).unwrap()["misses"], json!(1));
        far.door.set_ask_override(None);
    }

    // Part 2: Miss::NotInForce on a REAL vault without `import` installed stops the round,
    // stays silent on stderr, and does not increment `misses`.
    {
        program_is(ONEIRON);
        let home_no_import = Home::with(&["notes", "talk"]);
        home_no_import.set("board.start.deadline_ms", json!({"Int": LONG_MS}));
        let far = FarSeat::new(&home_no_import, "seat-stop-ni", KIT_PIECE);

        let base_at = now_nanos().saturating_sub(120 * 1_000_000_000);
        for (i, sess) in ["sess-ni-1", "sess-ni-2"].into_iter().enumerate() {
            write_vault_mark(
                &far,
                sess,
                &json!({
                    "session": sess,
                    "at": base_at + (i as u64) * 10_000_000_000,
                    "harness": "claude-code",
                    "log": null,
                    "named": true,
                    "place": far.place.to_string(),
                    "runs": "machine far-host\nharness far 10.0.0.7 5",
                    "owed": true,
                    "unsure_version": {
                        "harness": "claude-code",
                        "native": sess,
                        "snapshot": "a".repeat(64),
                        "total": 4096
                    }
                }),
            );
        }

        far.door.clear_records();
        let ran = far.start_without_kit("probe-no-import", "import not installed");
        let asks = far.door.take_asks();
        assert_eq!(
            asks.iter().map(|a| a.native.as_str()).collect::<Vec<_>>(),
            vec!["sess-ni-1"],
            "NotInForce must stop the round after the first ask: asks={asks:?}"
        );
        assert!(
            ran.err.is_empty(),
            "NotInForce must stay silent on stderr as a hand-over does: {ran:?}"
        );
        let m1 = far.vault_mark("sess-ni-1").unwrap();
        let m2 = far.vault_mark("sess-ni-2").unwrap();
        assert_eq!(
            m1["misses"],
            json!(0),
            "NotInForce must not back off the mark: {m1}"
        );
        assert!(
            m1["missed"].as_str().is_some_and(
                |s| s.contains("gate.no_such_verb") || s.contains("pack.not_installed")
            ),
            "first mark records NotInForce reason: {m1}"
        );
        assert!(
            m2["missed"].is_null(),
            "second mark must remain untouched after NotInForce stop: {m2}"
        );
    }
}

#[test]
fn an_unkept_carried_mark_is_handed_over_again_as_today() {
    let mut home = home_with_import();
    let far_next = FarSeat::new(&home, "seat-rehand-next", KIT_PIECE);
    let room = far_next.room.clone();

    // Part 1a: NEXT (door holds staged chunks 0..last_offset after crash), EVEN AFTER A3 backed off:
    // the kit's next hand-over asks, receives NEXT last_offset, sends ONLY from last_offset (not byte 0),
    // clears both marks, resets misses, and links the turn on one session.
    {
        let far = far_next;
        let session = "sess-rehand-next";
        let whole = heavy_multi_piece_log(session, "resume from door offset", 200);
        let last_offset = ((whole.len() - 1) / KIT_PIECE) * KIT_PIECE;
        assert!(last_offset >= 2 * KIT_PIECE);

        fs::write(far.log(session), prior_exchanges(&whole)).unwrap();
        far.start(session, "resume from door offset");
        let (turn_id, _) = find_turn_by_text(&home, &far.room, "resume from door offset");
        fs::write(far.log(session), &whole).unwrap();

        let (arrived_rx, done_tx) = far.door.arm_hold_for_kill();
        thread::scope(|s| {
            let stop_handle = s.spawn(|| far.stop(session));
            arrived_rx
                .recv_timeout(FAILSAFE)
                .expect("last piece reached proxy before kill");
            home.lose();
            let _ = done_tx.send(());
            let _ = stop_handle.join().unwrap();
        });
        home.open();

        // Exhaust A3 tries until backed off (`misses == 3`, 4th start does not ask).
        for i in 1..=3 {
            far.door.clear_records();
            let _ = far.start_without_kit(&format!("rehand-bo-{i}"), "ask while unkept");
            assert_eq!(far.door.take_asks().len(), 1);
        }
        far.door.clear_records();
        let _ = far.start_without_kit("rehand-bo-4", "backed off");
        assert!(far.door.take_asks().is_empty());

        // Now the far kit hands over again: resumes from NEXT last_offset, NOT byte 0.
        far.door.clear_records();
        let ran = far.start("rehand-kit-next", "kit resumes from next");
        assert!(ran.err.is_empty(), "kit resume failed: {ran:?}");
        let asks = far.door.take_asks();
        let sent = far.door.take_sent();
        assert!(!asks.is_empty(), "A1 must ask before resuming");
        assert_eq!(
            sent.iter().map(|s| s.offset).collect::<Vec<_>>(),
            vec![Some(last_offset)],
            "must resume from door's NEXT offset {last_offset}, not byte 0: sent={sent:?}"
        );
        assert!(far.kit_mark(session).is_none());
        let mark = far.vault_mark(session);
        assert!(
            mark.as_ref().is_none_or(|m| m["owed"] == json!(false)
                && m["links"] == json!([])
                && m["unsure_version"].is_null()
                && m["misses"] == json!(0)),
            "vault mark must be cleared and misses reset: {mark:?}"
        );
        let (_, sid) = find_turn_by_text(&home, &far.room, "resume from door offset");
        let sess = read_session(&home, &sid.expect("turn linked"));
        assert!(
            sess["links"]
                .as_array()
                .unwrap()
                .contains(&json!({"room": far.room, "turn": turn_id}))
        );
    }

    // Part 1b: NEXT with door offset BEHIND the kit's saved offset (door holds 0..KIT_PIECE, kit at 2*KIT_PIECE):
    // goes on from the door's exact offset (KIT_PIECE), not byte 0.
    {
        let far = FarSeat::in_room(&home, room.clone(), "seat-rehand-mid", KIT_PIECE);
        let session = "sess-rehand-mid";
        let whole = heavy_multi_piece_log(session, "resume from mid offset", 140);
        assert!(whole.len() > 3 * KIT_PIECE);
        let snapshot = sha256(whole.as_bytes());
        fs::write(far.log(session), prior_exchanges(&whole)).unwrap();
        far.start(session, "resume from mid offset");
        let (turn_id, _) = find_turn_by_text(&home, &far.room, "resume from mid offset");
        fs::write(far.log(session), &whole).unwrap();

        // Stage ONLY piece 0 (0..KIT_PIECE) on the vault directly.
        let ack = home.by(
            &far.seat,
            "import.session",
            json!({
                "harness": "claude-code",
                "native": session,
                "bytes": whole.as_bytes()[..KIT_PIECE].to_vec(),
                "snapshot": snapshot,
                "offset": 0,
                "total": whole.len(),
                "room": far.room,
                "turn": turn_id,
            }),
        );
        assert_eq!(ack["next"].as_u64(), Some(KIT_PIECE as u64));

        // Put kit mark ahead at 2 * KIT_PIECE and vault mark with unsure_version + owed link.
        let kit_root = far
            .home_dir
            .path()
            .join(".local/state/oneiron")
            .join(SESSION_LOGS);
        let kit_dir = fs::read_dir(&kit_root)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        for entry in fs::read_dir(kit_dir).unwrap().flatten() {
            let mut val: Value = serde_json::from_slice(&fs::read(entry.path()).unwrap()).unwrap();
            if val["session"] == session {
                let name = format!("{session}.jsonl");
                val["progress"] = json!({
                    name: {"snapshot": snapshot, "total": whole.len(), "offset": 2 * KIT_PIECE}
                });
                val["owed"] = json!(true);
                val["open"] = json!(true);
                fs::write(entry.path(), val.to_string()).unwrap();
            }
        }
        edit_vault_mark(&far, session, |m| {
            m["owed"] = json!(true);
            m["links"] = json!([{"room": far.room, "turn": turn_id}]);
            m["unsure_version"] = json!({
                "harness": "claude-code",
                "native": session,
                "snapshot": snapshot,
                "total": whole.len(),
                "link": {"room": far.room, "turn": turn_id}
            });
        });

        far.door.clear_records();
        let ran = far.start("rehand-mid-next", "resume from mid");
        assert!(ran.err.is_empty(), "mid resume failed: {ran:?}");
        let sent = far.door.take_sent();
        assert!(
            !sent.iter().any(|s| s.offset == Some(0)),
            "must resume from door's NEXT {KIT_PIECE}, never byte 0: sent={sent:?}"
        );
        assert_eq!(
            sent.first().and_then(|s| s.offset),
            Some(KIT_PIECE),
            "first byte piece sent must start at door's NEXT {KIT_PIECE}: sent={sent:?}"
        );
        assert!(far.kit_mark(session).is_none());
        let (_, sid) = find_turn_by_text(&home, &far.room, "resume from mid offset");
        assert!(sid.is_some(), "turn must be linked after mid resume");
    }

    // Part 2: none (ask gets NoAnswer) and door holds nothing (never landed): falls back as today,
    // rewinds to byte 0 on `input_unreadable`, hands all pieces again, and settles cleanly.
    {
        let far = FarSeat::in_room(&home, room.clone(), "seat-rehand-none", KIT_PIECE);
        let session = "sess-rehand-none";
        let whole = heavy_multi_piece_log(session, "fallback on no ask answer", 140);
        let snapshot = sha256(whole.as_bytes());
        let last_offset = ((whole.len() - 1) / KIT_PIECE) * KIT_PIECE;
        assert!(last_offset >= 2 * KIT_PIECE);

        fs::write(far.log(session), prior_exchanges(&whole)).unwrap();
        far.start(session, "fallback on no ask answer");
        let (turn_id, _) = find_turn_by_text(&home, &far.room, "fallback on no ask answer");
        fs::write(far.log(session), &whole).unwrap();

        let kit_root = far
            .home_dir
            .path()
            .join(".local/state/oneiron")
            .join(SESSION_LOGS);
        let kit_dir = fs::read_dir(&kit_root)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        for entry in fs::read_dir(kit_dir).unwrap().flatten() {
            let mut val: Value = serde_json::from_slice(&fs::read(entry.path()).unwrap()).unwrap();
            if val["session"] == session {
                let name = format!("{session}.jsonl");
                val["progress"] = json!({
                    name: {"snapshot": snapshot, "total": whole.len(), "offset": last_offset}
                });
                val["owed"] = json!(true);
                val["open"] = json!(true);
                fs::write(entry.path(), val.to_string()).unwrap();
            }
        }
        edit_vault_mark(&far, session, |m| {
            m["owed"] = json!(true);
            m["links"] = json!([{"room": far.room, "turn": turn_id}]);
            m["unsure_version"] = json!({
                "harness": "claude-code",
                "native": session,
                "snapshot": snapshot,
                "total": whole.len(),
                "link": {"room": far.room, "turn": turn_id}
            });
        });

        far.door.set_ask_override(Some(AskOverride::DropConnection));
        // A3 gets NoAnswer and counts a try, leaving the mark owed.
        let _ = far.start_without_kit("rehand-none-a3", "a3 drops");
        assert_eq!(far.vault_mark(session).unwrap()["misses"], json!(1));

        // Next far hand-over gets NoAnswer on A1 and A2 -> falls back as today (rewinds to byte 0) -> KEPT.
        far.door.clear_records();
        let ran = far.start("rehand-none-kit", "kit falls back as today");
        assert!(ran.err.is_empty(), "fallback hand-over failed: {ran:?}");
        let sent = far.door.take_sent();
        assert!(
            sent.iter().any(|s| s.offset == Some(0)),
            "unkept mark with no ask answer must rewind to byte 0 as today: sent={sent:?}"
        );
        far.door.set_ask_override(None);

        assert!(far.kit_mark(session).is_none());
        let (_, new_sid) = find_turn_by_text(&home, &far.room, "fallback on no ask answer");
        let sess = read_session(&home, &new_sid.expect("turn re-linked after re-hand"));
        assert!(
            sess["links"]
                .as_array()
                .unwrap()
                .contains(&json!({"room": far.room, "turn": turn_id}))
        );
    }
}

#[test]
fn every_kind_of_mark_has_a_way_out() {
    let mut home = home_with_import();
    let far = FarSeat::new(&home, "seat-sweep", KIT_PIECE);
    let now = now_nanos();
    let aged = now.saturating_sub((WAITED_DAYS_SECS + 60) * 1_000_000_000);
    let fresh = now.saturating_sub(60 * 1_000_000_000);
    // Seed one local start to capture this host's exact `machine <id> <boot>` line for Gone tests.
    let _ = far.start_without_kit("sweep-seed-machine", "seed machine line");
    let live_runs = far
        .vault_mark("sweep-seed-machine")
        .expect("seed mark written")["runs"]
        .as_str()
        .unwrap()
        .to_owned();
    let machine_line = live_runs.lines().next().unwrap().to_owned();
    let _ = fs::remove_file(far.vault_mark_path("sweep-seed-machine"));
    let _ = fs::remove_file(
        far.seat
            .folder
            .join(OPEN_TURNS)
            .join(hex::encode(b"sweep-seed-machine")),
    );
    #[cfg(not(target_os = "macos"))]
    let (present, at_live) = (live_runs.as_str(), || aged);
    // A remote keeper cannot be live seven days after its last beat.
    #[cfg(target_os = "macos")]
    let remote = format!(
        "{machine_line}\nharness far sshd\n{}",
        crate::mac_session::KEEPER
    );
    #[cfg(target_os = "macos")]
    let (present, at_live) = (remote.as_str(), now_nanos);
    let dead_runs = format!("{machine_line}\nharness 999999999/1");
    let far_runs = format!("{machine_line}\nharness far 10.0.0.7 5");

    // State 1: Carried + unsure_version + KEPT (A3, !from_kit) -> cleared and removed.
    {
        let s = "sweep-1-carried-kept";
        let whole = heavy_multi_piece_log(s, "sweep kept", 120);
        let _ = run_unanswered_last_piece(
            &home,
            &far,
            s,
            "sweep kept",
            &whole,
            LastPieceOrder::CommitAfterHookGivesUp,
        );
        remove_kit_mark(&far, s);
        let ran = far.start_without_kit("sweep-probe-1", "clear kept");
        assert!(ran.err.is_empty(), "{ran:?}");
        assert!(
            far.vault_mark(s).is_none(),
            "state 1: A3 KEPT on carried mark must clear and remove mark"
        );
    }

    // State 2 & 3: Carried + unsure_version + unkept -> back-off (waits) -> expiry (let_go even while waits).
    {
        let s = "sweep-2-carried-bo-exp";
        let whole = heavy_multi_piece_log(s, "sweep backoff expire", 120);
        let (_, sid) = run_unanswered_last_piece(
            &home,
            &far,
            s,
            "sweep backoff expire",
            &whole,
            LastPieceOrder::CommitAfterHookGivesUp,
        );
        erase_session(&mut home, &sid);
        remove_kit_mark(&far, s);

        for i in 1..=3 {
            let _ = far.start_without_kit(&format!("sweep-2-try-{i}"), "try");
        }
        far.door.clear_records();
        let _ = far.start_without_kit("sweep-2-waits", "waits");
        assert!(far.door.take_asks().is_empty(), "state 2: must back off");

        edit_vault_mark(&far, s, |m| m["at"] = json!(aged));
        let _ = far.start_without_kit("sweep-3-exp", "expire while waiting");
        assert!(
            far.vault_mark(s).is_none(),
            "state 3: expired backed-off carried mark must be let go"
        );
    }

    // State 4: Carried + unsure_version + from_kit -> skipped on kit start, settled by kit's A1 end.
    {
        let s = "sweep-4-from-kit";
        let whole = heavy_multi_piece_log(s, "sweep from kit", 120);
        let _ = run_unanswered_last_piece(
            &home,
            &far,
            s,
            "sweep from kit",
            &whole,
            LastPieceOrder::CommitAfterHookGivesUp,
        );
        far.door.clear_records();
        let ran = far.start("sweep-4-next", "kit settles via A1");
        assert!(ran.err.is_empty(), "{ran:?}");
        assert!(far.door.take_sent().is_empty(), "state 4: 0 bytes sent");
        assert!(far.kit_mark(s).is_none());
        // State 6: Settled carried mark (`!owes`, no open turn, far SSH `Unknown` harness) -> removed on next non-own start.
        let _ = far.start_without_kit("sweep-6-cleanup", "clean settled carried");
        assert!(
            far.vault_mark(s).is_none(),
            "state 6: settled carried mark must be removed on next non-own start"
        );
    }

    // State 5: Carried + owed (no unsure_version) -> expires after WAITED_DAYS when kit does not return.
    {
        let s = "sweep-5-carried-owed";
        write_vault_mark(
            &far,
            s,
            &json!({
                "session": s,
                "at": aged,
                "log": null,
                "named": true,
                "place": far.place.to_string(),
                "runs": far_runs,
                "owed": true,
            }),
        );
        let ran = far.start_without_kit("sweep-5-probe", "expire carried owed");
        assert!(far.vault_mark(s).is_none(), "state 5: must be let go");
        assert!(ran.err.contains("did not come in 7 days"), "{ran:?}");
    }

    // State 7: Carried + open turn standing (far unkept) -> untouched while fresh; session-log mark let go
    // after WAITED_DAYS while open-turn mark in OPEN_TURNS stays untouched.
    {
        let s = "sweep-7-carried-open";
        let open_path = far
            .seat
            .folder
            .join(OPEN_TURNS)
            .join(hex::encode(s.as_bytes()));
        fs::create_dir_all(open_path.parent().unwrap()).unwrap();
        fs::write(
            &open_path,
            format!(
                "{s}\n{fresh}\n1/1\n{far_runs}\nroom {}\nturn t-open-7\n",
                text(&far.room)
            ),
        )
        .unwrap();
        write_vault_mark(
            &far,
            s,
            &json!({
                "session": s,
                "at": fresh,
                "log": null,
                "named": true,
                "place": far.place.to_string(),
                "runs": far_runs,
                "owed": false,
            }),
        );
        far.door.clear_records();
        let _ = far.start_without_kit("sweep-7-fresh", "fresh open turn untouched");
        assert!(
            far.door.take_asks().is_empty() && far.vault_mark(s).is_some(),
            "state 7 (fresh): active open turn must stay untouched"
        );
        edit_vault_mark(&far, s, |m| m["at"] = json!(aged));
        let _ = far.start_without_kit("sweep-7-aged", "aged open turn log mark let go");
        assert!(
            far.vault_mark(s).is_none(),
            "state 7 (aged): session-log mark must be let go after 7 days"
        );
        assert!(
            open_path.exists(),
            "state 7: open-turn mark must stay untouched (no clock closes a turn)"
        );
        let _ = fs::remove_file(&open_path);
    }

    // State 8: Local absent + !named + Gone -> removed silently by let_go.
    {
        let s = "sweep-8-local-unnamed";
        let missing = far.home_dir.path().join("logs/never-written-8.jsonl");
        write_vault_mark(
            &far,
            s,
            &json!({
                "session": s,
                "at": fresh,
                "log": missing,
                "named": false,
                "place": far.place.to_string(),
                "runs": dead_runs,
                "owed": false,
            }),
        );
        let ran = far.start_without_kit("sweep-8-probe", "remove unnamed absent");
        assert!(far.vault_mark(s).is_none(), "state 8: must be removed");
        assert!(
            !ran.err.contains(s),
            "state 8: unnamed absent mark is removed silently: {ran:?}"
        );
    }

    // State 9 & 10: Local absent + named + Gone -> waits while fresh, let go after WAITED_DAYS.
    {
        let s = "sweep-9-local-named-absent";
        let missing = far.home_dir.path().join("logs/never-written-9.jsonl");
        write_vault_mark(
            &far,
            s,
            &json!({
                "session": s,
                "at": fresh,
                "log": missing,
                "named": true,
                "place": far.place.to_string(),
                "runs": dead_runs,
                "owed": true,
            }),
        );
        let _ = far.start_without_kit("sweep-9-fresh", "keep while fresh");
        assert!(far.vault_mark(s).is_some(), "state 9: kept while fresh");
        edit_vault_mark(&far, s, |m| m["at"] = json!(aged));
        let ran = far.start_without_kit("sweep-10-aged", "expire absent local");
        assert!(far.vault_mark(s).is_none(), "state 10: let go after 7 days");
        assert!(ran.err.contains("did not come in 7 days"), "{ran:?}");
    }

    // State 10b: Local absent + Unknown + aged -> let go after WAITED_DAYS;
    // Local absent + Lives (even aged) -> stays while live, let go once harness is Gone.
    {
        let s_unk = "sweep-10b-local-absent-unk";
        let missing = far.home_dir.path().join("logs/never-written-10b.jsonl");
        write_vault_mark(
            &far,
            s_unk,
            &json!({
                "session": s_unk,
                "at": aged,
                "log": missing,
                "named": true,
                "place": far.place.to_string(),
                "runs": far_runs,
                "owed": true,
            }),
        );
        let ran = far.start_without_kit("sweep-10b-unk-probe", "expire unknown absent");
        assert!(
            far.vault_mark(s_unk).is_none(),
            "state 10b: unknown absent let go after 7 days"
        );
        assert!(ran.err.contains("did not come in 7 days"), "{ran:?}");

        let s_live = "sweep-10c-local-absent-live";
        write_vault_mark(
            &far,
            s_live,
            &json!({
                "session": s_live,
                "at": at_live(),
                "log": missing,
                "named": true,
                "place": far.place.to_string(),
                "runs": present,
                "owed": true,
            }),
        );
        let _ = far.start_without_kit("sweep-10c-live-probe", "live absent stays");
        assert!(
            far.vault_mark(s_live).is_some(),
            "state 10c: live absent stays while harness lives"
        );
        edit_vault_mark(&far, s_live, |m| {
            m["runs"] = json!(dead_runs);
            m["at"] = json!(aged);
        });
        let _ = far.start_without_kit("sweep-10c-gone-probe", "gone absent let go");
        assert!(
            far.vault_mark(s_live).is_none(),
            "state 10c: absent let go once harness exits"
        );
    }

    // State 11, 12, 13: Local present + owed (backed off -> recovered -> removed);
    // plus hybrid local present + stale unsure_version -> cleared and removed.
    {
        let s = "sweep-11-local-present";
        let log_path = far
            .home_dir
            .path()
            .join("logs/sweep-11-local-present.jsonl");
        fs::write(&log_path, claude_exchange(s, 0, "local q", "local a")).unwrap();
        // Capture `tried` right before writing state 13 so earlier sweep states never eat the 60 s back-off window.
        let tried = now_nanos();
        write_vault_mark(
            &far,
            s,
            &json!({
                "session": s,
                "at": fresh,
                "log": log_path,
                "named": true,
                "place": far.place.to_string(),
                "runs": dead_runs,
                "owed": true,
                "misses": 3,
                "tried": tried,
                "unsure_version": {
                    "harness": "claude-code",
                    "native": s,
                    "snapshot": "c".repeat(64),
                    "total": 128
                }
            }),
        );
        far.door.clear_records();
        let _ = far.start_without_kit("sweep-11-waits", "local backed off");
        assert!(
            far.door.take_sent().is_empty() && far.vault_mark(s).is_some(),
            "state 13: backed-off local mark waits"
        );
        // Back-off elapses: hands over locally, clears stale unsure_version, removes mark.
        let old_tried = now_nanos().saturating_sub(200 * 1_000_000_000);
        edit_vault_mark(&far, s, |m| m["tried"] = json!(old_tried));
        far.door.clear_records();
        let ran = far.start_without_kit("sweep-12-land", "local lands");
        assert!(ran.err.is_empty(), "{ran:?}");
        assert!(
            !far.door.take_sent().is_empty(),
            "state 12: local mark must be handed over"
        );
        assert!(
            far.vault_mark(s).is_none(),
            "state 12/15: settled dead local mark must be removed"
        );

        // Hybrid: local present + owed=false + unsure_version + unsent file -> lands file, clears unsure_version, removes mark.
        let s_hyb = "sweep-11b-local-hybrid";
        let hyb_log = far
            .home_dir
            .path()
            .join("logs/sweep-11b-local-hybrid.jsonl");
        fs::write(&hyb_log, claude_exchange(s_hyb, 0, "hybrid q", "hybrid a")).unwrap();
        write_vault_mark(
            &far,
            s_hyb,
            &json!({
                "session": s_hyb,
                "at": fresh,
                "log": hyb_log,
                "named": true,
                "place": far.place.to_string(),
                "runs": dead_runs,
                "owed": false,
                "unsure_version": {
                    "harness": "claude-code",
                    "native": s_hyb,
                    "snapshot": "d".repeat(64),
                    "total": 128
                }
            }),
        );
        far.door.clear_records();
        let ran = far.start_without_kit("sweep-11b-land", "hybrid local lands");
        assert!(ran.err.is_empty(), "{ran:?}");
        assert!(
            !far.door.take_sent().is_empty(),
            "state 11b: unsent hybrid local log must be handed over before removal"
        );
        assert!(
            far.vault_mark(s_hyb).is_none(),
            "state 11b: settled hybrid local mark must be removed"
        );
    }

    // State 14 & 15: Local present + settled + Unknown harness -> kept while fresh, removed after WAITED_DAYS.
    {
        let s = "sweep-14-local-unknown";
        let log_path = far
            .home_dir
            .path()
            .join("logs/sweep-14-local-unknown.jsonl");
        fs::write(&log_path, claude_exchange(s, 0, "u q", "u a")).unwrap();
        // First let the vault record the exact Stamp by handing it over with a live/unknown harness.
        write_vault_mark(
            &far,
            s,
            &json!({
                "session": s,
                "at": fresh,
                "log": log_path,
                "named": true,
                "place": far.place.to_string(),
                "runs": far_runs,
                "owed": true,
            }),
        );
        let ran = far.start_without_kit("sweep-14-seed", "seed stamp");
        assert!(ran.err.is_empty(), "{ran:?}");
        // Because `runs` is Unknown (`far_runs`) and fresh, settled local mark stays.
        let m = far
            .vault_mark(s)
            .expect("state 14: fresh settled Unknown local mark stays");
        assert_eq!(m["owed"], json!(false));
        // Once aged past WAITED_DAYS and unchanged, next non-own start removes it.
        edit_vault_mark(&far, s, |m| m["at"] = json!(aged));
        let ran = far.start_without_kit("sweep-15-expire", "remove aged settled local");
        assert!(ran.err.is_empty(), "{ran:?}");
        assert!(
            far.vault_mark(s).is_none(),
            "state 15: aged settled Unknown local mark must be removed"
        );
    }

    // State 15b: Local present + settled + Lives -> stays while live (even aged), removed once Gone;
    // Local present + open turn (Live -> untouched; Gone -> recovered).
    {
        let s_live = "sweep-15b-local-live";
        let live_log = far.home_dir.path().join("logs/sweep-15b-local-live.jsonl");
        fs::write(&live_log, claude_exchange(s_live, 0, "live q", "live a")).unwrap();
        write_vault_mark(
            &far,
            s_live,
            &json!({
                "session": s_live,
                "at": at_live(),
                "log": live_log,
                "named": true,
                "place": far.place.to_string(),
                "runs": present,
                "owed": true,
            }),
        );
        let ran = far.start_without_kit("sweep-15b-seed", "land live local");
        assert!(ran.err.is_empty(), "{ran:?}");
        assert_eq!(
            far.vault_mark(s_live).unwrap()["owed"],
            false,
            "state 15b: settled local mark with live harness stays"
        );
        edit_vault_mark(&far, s_live, |m| {
            m["runs"] = json!(dead_runs);
            m["at"] = json!(aged);
        });
        let _ = far.start_without_kit("sweep-15b-gone", "clean dead local");
        assert!(
            far.vault_mark(s_live).is_none(),
            "state 15b: settled local mark removed once harness exits"
        );

        let s_open = "sweep-15c-local-open";
        let open_log = far.home_dir.path().join("logs/sweep-15c-local-open.jsonl");
        fs::write(
            &open_log,
            claude_exchange(s_open, 0, "open turn 15c", "open reply 15c"),
        )
        .unwrap();
        // Open a real turn in the room so closing/binding succeeds against the real vault.
        let _ = far.start_without_kit(s_open, "open turn 15c");
        let open_path = far
            .seat
            .folder
            .join(OPEN_TURNS)
            .join(hex::encode(s_open.as_bytes()));
        let open_text = fs::read_to_string(&open_path).expect("real open turn mark");
        assert!(open_text.contains(&live_runs), "{open_text}");
        // Mark the open turn as Unknown (`far_runs`, neither gone nor left): untouched while open.
        fs::write(&open_path, open_text.replace(&live_runs, &far_runs)).unwrap();
        write_vault_mark(
            &far,
            s_open,
            &json!({
                "session": s_open,
                "at": fresh,
                "log": open_log,
                "named": true,
                "place": far.place.to_string(),
                "runs": far_runs,
                "owed": true,
            }),
        );
        far.door.clear_records();
        let _ = far.start_without_kit("sweep-15c-open", "open untouched");
        assert!(
            far.door.take_sent().is_empty() && far.vault_mark(s_open).is_some(),
            "state 15c: local mark inside non-gone open turn is untouched"
        );
        // Once the open turn's harness is dead (`dead_runs`), and its start past the grace ago (a harness read from the
        // start's ancestors), the next start recovers and clears it.
        let began = std::time::SystemTime::now()
            - std::time::Duration::from_secs(HARNESS_GONE_GRACE_SECONDS + 5);
        let began = began.duration_since(std::time::UNIX_EPOCH).unwrap();
        let mut dead: Vec<String> = open_text
            .replace(&live_runs, &dead_runs)
            .lines()
            .map(str::to_owned)
            .collect();
        dead[1] = began.as_nanos().to_string();
        fs::write(&open_path, dead.join("\n") + "\n").unwrap();
        edit_vault_mark(&far, s_open, |m| m["runs"] = json!(dead_runs));
        far.door.clear_records();
        let _ = far.start_without_kit("sweep-15c-dead", "open dead local recovered");
        assert!(
            !far.door.take_sent().is_empty(),
            "state 15c: local mark whose open turn harness died is recovered"
        );
        assert!(!open_path.exists(), "state 15c: dead open turn closed");
        assert!(
            far.vault_mark(s_open).is_none(),
            "state 15c: recovered dead local mark removed"
        );
    }

    // State 16: Own session mark (`own == true`) is NOT removed during its own start (even when A3 clears it);
    // removed once another session starts.
    {
        let s_own_a3 = "sweep-16a-own-a3";
        let whole_own = heavy_multi_piece_log(s_own_a3, "own a3 kept", 120);
        let _ = run_unanswered_last_piece(
            &home,
            &far,
            s_own_a3,
            "own a3 kept",
            &whole_own,
            LastPieceOrder::CommitAfterHookGivesUp,
        );
        remove_kit_mark(&far, s_own_a3);
        far.door.clear_records();
        let ran = far.start_without_kit(s_own_a3, "own start runs a3");
        assert!(ran.err.is_empty(), "{ran:?}");
        assert!(
            !far.door.take_asks().is_empty(),
            "state 16a: own non-kit start asks A3"
        );
        let own_mark = far
            .vault_mark(s_own_a3)
            .expect("state 16a: own mark is kept during its own start");
        assert!(
            own_mark["unsure_version"].is_null(),
            "state 16a: unsure_version cleared: {own_mark}"
        );
        let open_path = far
            .seat
            .folder
            .join(OPEN_TURNS)
            .join(hex::encode(s_own_a3.as_bytes()));
        let _ = fs::remove_file(&open_path);
        edit_vault_mark(&far, s_own_a3, |m| {
            m["log"] = Value::Null;
            m["runs"] = json!(far_runs);
            m["owed"] = json!(false);
            m["links"] = json!([]);
        });
        let _ = far.start_without_kit("sweep-16a-other", "other removes cleared own mark");
        assert!(
            far.vault_mark(s_own_a3).is_none(),
            "state 16a: removed on next non-own start"
        );
    }

    // State 16b: Own settled mark (`own == true`) is NOT removed during its own start; removed once another session starts.
    {
        let s = "sweep-16-own";
        write_vault_mark(
            &far,
            s,
            &json!({
                "session": s,
                "at": fresh,
                "log": null,
                "named": true,
                "place": far.place.to_string(),
                "runs": far_runs,
                "owed": false,
            }),
        );
        let _ = far.start_without_kit(s, "own start keeps mark");
        assert!(
            far.vault_mark(s).is_some(),
            "state 16: own mark must not be removed during its own start"
        );
        // Clean up the open mark created by `start_without_kit(s, ...)` and mark its runs as Unknown so another session removes it.
        let open_path = far
            .seat
            .folder
            .join(OPEN_TURNS)
            .join(hex::encode(s.as_bytes()));
        let _ = fs::remove_file(&open_path);
        edit_vault_mark(&far, s, |m| {
            m["log"] = Value::Null;
            m["runs"] = json!(far_runs);
            m["owed"] = json!(false);
            m["links"] = json!([]);
        });
        let _ = far.start_without_kit("sweep-16-other", "other start removes settled mark");
        assert!(
            far.vault_mark(s).is_none(),
            "state 16: settled mark removed once another session starts"
        );
    }
}
