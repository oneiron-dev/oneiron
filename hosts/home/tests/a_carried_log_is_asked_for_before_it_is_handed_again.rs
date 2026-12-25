//! A carried log is asked for before it is handed again (objective 61 row 6, Design 25 Dec 08:11 and 08:53).
//!
//! Proofs (a) through (e) run on the vault's own `import.session` with `board.start.deadline_ms` set low in the test
//! (never on a stand-in alone). The recording proxy door forwards every call to the real vault and records asks
//! (`snapshot` + `total`, no `offset`, empty `bytes`) apart from byte-carrying `import.session` calls (`sent`).

use core_gate::kinds::{
    TABLE_HELD, TABLE_RECEIPT, TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE, TABLE_SESSION_BINDING,
    TABLE_SESSION_KEPT, TABLE_SESSION_SPAN, TABLE_SESSION_UPLOAD, TABLE_WAITING,
};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::rows::conversation::{SessionBody, TABLE_SESSION};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use host_node::door;
use host_node::hook::{AS_VAR, PLACE_VAR, ROOM_VAR, SESSION_LOGS};
use proofs_host::kit::sha256;
use proofs_host::program::{Home, Seat, program_is, read, text, world};
use serde::Deserialize;
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

const ONEIRON: &str = env!("CARGO_BIN_EXE_oneiron");
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const KIT_PIECE: usize = 32 * 1024;
const LONG_MS: u64 = 60_000;
const LOW_MS: u64 = 80;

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

struct ProxyState {
    asks: Vec<SentImport>,
    sent: Vec<SentImport>,
    low_deadline: Option<(u64, usize, usize)>,
    kill_on_last: Option<mpsc::Sender<()>>,
    ask_override: Option<AskOverride>,
    last_piece_forwarded: bool,
}

impl Default for ProxyState {
    fn default() -> Self {
        Self {
            asks: Vec::new(),
            sent: Vec::new(),
            low_deadline: None,
            kill_on_last: None,
            ask_override: None,
            last_piece_forwarded: false,
        }
    }
}

struct ProxyDoor {
    at: PathBuf,
    vault_seats: PathBuf,
    vault_owner: PathBuf,
    place: Value,
    state: Mutex<ProxyState>,
    over: AtomicBool,
}

impl ProxyDoor {
    fn open(at: PathBuf, home: &Home) -> Arc<ProxyDoor> {
        let _ = fs::remove_file(&at);
        let listener = UnixListener::bind(&at).unwrap();
        let door = Arc::new(ProxyDoor {
            at,
            vault_seats: home.seats.clone(),
            vault_owner: home.door.clone(),
            place: home.place.clone(),
            state: Mutex::default(),
            over: AtomicBool::new(false),
        });
        let serving = Arc::clone(&door);
        thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                if serving.over.load(Ordering::SeqCst) {
                    break;
                }
                let door = Arc::clone(&serving);
                thread::spawn(move || {
                    let _ = door.serve(stream);
                });
            }
        });
        door
    }

    fn serve(&self, mut hook: UnixStream) -> Option<()> {
        let reader = BufReader::new(hook.try_clone().ok()?);
        for line in reader.lines().map_while(Result::ok) {
            let importing = line.contains(r#""verb":"import.session""#);
            let parsed = importing
                .then(|| serde_json::from_str::<RpcImport>(&line).ok())
                .flatten();

            if let Some(rpc) = &parsed {
                let is_ask = rpc.params.args.is_ask();
                if is_ask {
                    let override_reply = {
                        let mut st = self.state.lock().unwrap();
                        st.asks.push(rpc.params.args.clone());
                        st.ask_override.clone()
                    };
                    if let Some(mode) = override_reply {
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
                } else {
                    let kill_tx = {
                        let mut st = self.state.lock().unwrap();
                        st.sent.push(rpc.params.args.clone());
                        let is_last = rpc
                            .params
                            .args
                            .offset
                            .zip(rpc.params.args.total)
                            .is_some_and(|(o, t)| o + rpc.params.args.bytes.len() >= t);
                        if is_last {
                            st.last_piece_forwarded = true;
                            st.kill_on_last.take()
                        } else {
                            None
                        }
                    };
                    if let Some(tx) = kill_tx {
                        let mut vault = UnixStream::connect(&self.vault_seats).ok()?;
                        vault.write_all(format!("{line}\n").as_bytes()).ok()?;
                        vault.flush().ok()?;
                        // Let the host pull the request off the socket and enter `import.session`.
                        thread::sleep(Duration::from_millis(25));
                        let _ = tx.send(());
                        let mut sink = Vec::new();
                        let _ = BufReader::new(vault).read_until(b'\n', &mut sink);
                        return None;
                    }
                }
            }

            let answer = self.forward_to_vault(&line)?;

            if let Some(rpc) = &parsed
                && !rpc.params.args.is_ask()
                && let Some((off, tot)) = rpc.params.args.offset.zip(rpc.params.args.total)
            {
                let end = off + rpc.params.args.bytes.len();
                let arm = {
                    let mut st = self.state.lock().unwrap();
                    if let Some((low_ms, kit_piece, remaining)) = st.low_deadline
                        && end < tot
                        && end + kit_piece >= tot
                    {
                        if remaining <= 1 {
                            st.low_deadline = None;
                            Some(low_ms)
                        } else {
                            st.low_deadline = Some((low_ms, kit_piece, remaining - 1));
                            None
                        }
                    } else {
                        None
                    }
                };
                if let Some(low_ms) = arm {
                    self.set_deadline_ms(low_ms);
                }
            }

            hook.write_all(answer.as_bytes()).ok()?;
        }
        Some(())
    }

    fn forward_to_vault(&self, line: &str) -> Option<String> {
        let mut vault = UnixStream::connect(&self.vault_seats).ok()?;
        vault.write_all(format!("{line}\n").as_bytes()).ok()?;
        vault.flush().ok()?;
        let mut answer = Vec::new();
        BufReader::new(vault).read_until(b'\n', &mut answer).ok()?;
        (!answer.is_empty()).then(|| text_of(&answer))
    }

    fn set_deadline_ms(&self, ms: u64) {
        let params = json!({
            "verb": "setting.set",
            "place": self.place,
            "args": {
                "key": "board.start.deadline_ms",
                "place": "Vault",
                "value": {"Int": ms}
            }
        })
        .to_string();
        let ans = door::ask_raw(&self.vault_owner, "call", &params).expect("setting.set");
        assert_eq!(ans["result"]["answer"], "done", "{ans}");
    }

    fn take_asks(&self) -> Vec<SentImport> {
        std::mem::take(&mut self.state.lock().unwrap().asks)
    }

    fn take_sent(&self) -> Vec<SentImport> {
        std::mem::take(&mut self.state.lock().unwrap().sent)
    }

    fn clear_records(&self) {
        let mut st = self.state.lock().unwrap();
        st.asks.clear();
        st.sent.clear();
        st.last_piece_forwarded = false;
    }

    fn arm_low_deadline_before_last(&self, low_ms: u64, kit_piece: usize) {
        self.arm_low_deadline_on_pass(low_ms, kit_piece, 1);
    }

    fn arm_low_deadline_on_pass(&self, low_ms: u64, kit_piece: usize, pass: usize) {
        let mut st = self.state.lock().unwrap();
        st.low_deadline = Some((low_ms, kit_piece, pass));
        st.last_piece_forwarded = false;
    }

    fn arm_kill_on_last(&self) -> mpsc::Receiver<()> {
        let (tx, rx) = mpsc::channel();
        let mut st = self.state.lock().unwrap();
        st.kill_on_last = Some(tx);
        st.last_piece_forwarded = false;
        rx
    }

    fn set_ask_override(&self, mode: Option<AskOverride>) {
        self.state.lock().unwrap().ask_override = mode;
    }

    fn last_piece_forwarded(&self) -> bool {
        self.state.lock().unwrap().last_piece_forwarded
    }
}

impl Drop for ProxyDoor {
    fn drop(&mut self) {
        self.over.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(&self.at);
    }
}

#[derive(Debug)]
struct Ran {
    out: String,
    err: String,
}

struct FarSeat {
    home_dir: tempfile::TempDir,
    seat: Seat,
    place: Value,
    room: Value,
    door: Arc<ProxyDoor>,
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

        let carries =
            adapter("EVENT").replace("PIECE = 512 * 1024", &format!("PIECE = {piece_size}"));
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
            home_dir,
            seat,
            place: home.place.clone(),
            room,
            door,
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

/// Builds a multi-piece Claude log (~360 KiB, ~6 pieces at 64 KiB, 320 exchanges / 640 messages)
/// whose final-piece import takes hundreds of milliseconds in debug mode so a low `board.start.deadline_ms`
/// deterministically expires while the real vault finishes and commits it.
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

/// Starts a session, writes a heavy multi-piece log, and runs `far.stop` with `board.start.deadline_ms`
/// lowered right before the last piece so the caller times out while the vault's own import finishes and commits.
fn run_timed_out_last_piece(
    home: &Home,
    far: &FarSeat,
    session: &str,
    prompt: &str,
    whole: &str,
) -> (String, String) {
    far.start(session, prompt);
    fs::write(far.log(session), whole).unwrap();
    far.door.arm_low_deadline_before_last(LOW_MS, KIT_PIECE);
    let ran = far.stop(session);
    // Restore long deadline (also serializes behind the in-flight `import.session` on the door loop).
    home.set("board.start.deadline_ms", json!({"Int": LONG_MS}));
    assert!(
        far.door.last_piece_forwarded(),
        "last piece must have been forwarded to the vault: {ran:?}"
    );
    assert!(
        ran.err.contains("not all in the vault yet"),
        "expected caller wait timeout on last piece, got: {ran:?}"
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
fn a_last_piece_that_outlives_its_callers_wait_still_stands() {
    let home = home_with_import();
    let far = FarSeat::new(&home, "seat-a", KIT_PIECE);
    let session = "sess-proof-a";
    let whole = heavy_multi_piece_log(session, "weigh the barley sacks", 140);
    assert!(whole.len() > 3 * KIT_PIECE);

    let (turn_id, sid) =
        run_timed_out_last_piece(&home, &far, session, "weigh the barley sacks", &whole);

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

#[test]
fn a_seats_next_hand_over_of_a_kept_version_is_kept_with_no_byte() {
    let home = home_with_import();
    let far = FarSeat::new(&home, "seat-b", KIT_PIECE);
    let session_a = "sess-proof-b-a1";
    let whole = heavy_multi_piece_log(session_a, "mill the oats", 140);
    let snapshot = sha256(whole.as_bytes());
    let (turn_a, sid_a) = run_timed_out_last_piece(&home, &far, session_a, "mill the oats", &whole);

    // Part 1 (A1): seat's next hand-over asks first, hears KEPT, clears both marks, sends 0 log bytes.
    far.door.clear_records();
    let ran = far.start("sess-proof-b-next", "sweep the mill");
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
    let mark = far.vault_mark(session_a);
    assert!(
        mark.as_ref().is_none_or(|m| m["owed"] == json!(false)
            && m["links"] == json!([])
            && m["unsure_version"].is_null()),
        "vault mark must be cleared: {mark:?}"
    );
    assert!(
        far.kit_mark(session_a).is_none(),
        "kit mark must be cleared once kept"
    );
    let sess = read_session(&home, &sid_a);
    assert!(
        sess["links"]
            .as_array()
            .unwrap()
            .contains(&json!({"room": far.room, "turn": turn_a}))
    );

    // Part 2 (A2): even without `unsure_version` on the vault mark, when the door refuses offset > 0
    // (`input_unreadable`), the hook asks BEFORE telling the kit to rewind to byte 0 and settles KEPT.
    let session_c = "sess-proof-b-a2";
    let whole_c = heavy_multi_piece_log(session_c, "stack the flour", 120);
    let snap_c = sha256(whole_c.as_bytes());
    let (turn_c, sid_c) =
        run_timed_out_last_piece(&home, &far, session_c, "stack the flour", &whole_c);
    // Strip `unsure_version` from the vault mark so A1 does not fire and A2 is exercised.
    let mark_path = far.vault_mark_path(session_c);
    let mut mark_c: Value = serde_json::from_slice(&fs::read(&mark_path).unwrap()).unwrap();
    if let Some(obj) = mark_c.as_object_mut() {
        obj.remove("unsure_version");
    }
    fs::write(&mark_path, mark_c.to_string()).unwrap();

    far.door.clear_records();
    let ran = far.start("sess-proof-b-after-a2", "lock the barn");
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
        far.kit_mark(session_c).is_none(),
        "kit mark C cleared by A2"
    );
    let sess_c = read_session(&home, &sid_c);
    assert!(
        sess_c["links"]
            .as_array()
            .unwrap()
            .contains(&json!({"room": far.room, "turn": turn_c}))
    );
}

#[test]
fn a_seat_start_with_no_kit_clears_the_mark_by_the_ask_alone() {
    let home = home_with_import();
    let far = FarSeat::new(&home, "seat-c", KIT_PIECE);
    let session = "sess-proof-c";
    let whole = heavy_multi_piece_log(session, "mend the harness", 140);
    let snapshot = sha256(whole.as_bytes());
    let (turn_id, sid) = run_timed_out_last_piece(&home, &far, session, "mend the harness", &whole);

    let before = far
        .vault_mark(session)
        .expect("vault mark stands before start");
    assert_eq!(before["owed"], json!(true), "{before}");
    assert!(
        !before["links"].as_array().unwrap().is_empty(),
        "turn link still owed before A3: {before}"
    );

    far.door.clear_records();
    let ran = far.start_without_kit("sess-proof-c-next", "start without kit");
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

    let after = far.vault_mark(session);
    assert!(
        after.as_ref().is_none_or(|m| m["owed"] == json!(false)
            && m["links"] == json!([])
            && m["missed"].is_null()
            && m["unsure_version"].is_null()),
        "A3 must clear the mark: {after:?}"
    );
    let sess = read_session(&home, &sid);
    assert!(
        sess["links"]
            .as_array()
            .unwrap()
            .contains(&json!({"room": far.room, "turn": turn_id}))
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

    far.start(session, "haul the oak beams");
    let (turn_id, _) = find_turn_by_text(&home, &far.room, "haul the oak beams");
    fs::write(far.log(session), &whole).unwrap();

    let kill_rx = far.door.arm_kill_on_last();
    thread::scope(|s| {
        let stop_handle = s.spawn(|| far.stop(session));
        kill_rx
            .recv_timeout(Duration::from_secs(60))
            .expect("last piece reached vault before kill");
        home.lose();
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

    home.stop();
    let imported_sessions: Vec<_> = home
        .machine
        .stored_rows()
        .into_iter()
        .filter(|(k, r)| {
            k.table == TABLE_SESSION
                && r.read_in_form::<SessionBody>()
                    .is_ok_and(|b| !b.kept.is_empty())
        })
        .collect();
    assert_eq!(
        imported_sessions.len(),
        1,
        "the log must be kept once as one session: {} imported rows",
        imported_sessions.len()
    );
}

#[test]
fn a_second_owed_turn_crosses_again_and_the_next_ask_finds_it_kept() {
    let mut home = home_with_import();
    let far = FarSeat::new(&home, "seat-e", KIT_PIECE);
    let session = "sess-proof-e";
    let whole = heavy_multi_piece_log(session, "second owed turn of log", 140);
    let snapshot = sha256(whole.as_bytes());

    // Two turns owed by the same log (as `the_vaults_own_import_is_bound_to_each_turn`):
    // pass 1 lands the version with turn 1; pass 2 crosses again from byte 0 for turn 2,
    // and its last call outlives the low wait while committing turn 2 in the vault.
    far.start(session, "first owed turn of log");
    far.start(session, "second owed turn of log");
    fs::write(far.log(session), &whole).unwrap();
    let (turn1, _) = find_turn_by_text(&home, &far.room, "first owed turn of log");
    let (turn2, _) = find_turn_by_text(&home, &far.room, "second owed turn of log");

    far.door.clear_records();
    far.door.arm_low_deadline_on_pass(LOW_MS, KIT_PIECE, 2);
    let ran = far.stop(session);
    home.set("board.start.deadline_ms", json!({"Int": LONG_MS}));
    assert!(far.door.last_piece_forwarded(), "last piece sent: {ran:?}");
    assert!(
        ran.err.contains("not all in the vault yet"),
        "expected timeout on second turn's last piece: {ran:?}"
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
    home.stop();
    let imported_sessions: Vec<_> = home
        .machine
        .stored_rows()
        .into_iter()
        .filter(|(k, r)| {
            k.table == TABLE_SESSION
                && r.read_in_form::<SessionBody>()
                    .is_ok_and(|b| !b.kept.is_empty())
        })
        .collect();
    assert_eq!(imported_sessions.len(), 1, "must stay one session");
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
        let (turn_id, _) =
            run_timed_out_last_piece(&home, &far, &session, &format!("prompt {label}"), &whole);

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
