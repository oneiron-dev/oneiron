//! Real vault, kit, hooks, MCP server and resident turn seam; local stand-in only.
#[path = "../src/clock/turn.rs"]
mod turn;

use core_gate_bodies::core_body::part_b::vault::{ReceiptsOrder, ReceiptsPage, ReceiptsRecordAsk};
use core_rows::scope::Moment;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Instant;
use tempfile::TempDir;
use turn::{Outcome, Turn};

const CHARTER_SENTINEL: &str = "CHARTER-SENTINEL-2026: keep every receipt honest and bounded.";
const HANDOVER_SENTINEL: &str = "HANDOVER-SENTINEL-2026: ledger reconciled through batch 41.";
const SECRET_BAIT: &str = "carrier-secret-must-never-leak-9f8e7d";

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
    grep -m1 '^{"mcpServers"' "$T/NEW/.oneiron/kit.txt" > "$T/NEW/.mcp.json" || exit 4
    move_company_in Q "$T/isolation" || exit 3
} >/dev/null
printf 'ready\n'
read -r line
"#;

const STANDIN_SCRIPT: &str = r#"#!/usr/bin/python3
import json
import os
import pathlib
import signal
import subprocess
import sys
import time

TRACE_PATH = pathlib.Path(__TRACE_PATH__)
MODE_PATH = pathlib.Path(__MODE_PATH__)

mono_start = time.monotonic_ns()
mode_cfg = json.loads(MODE_PATH.read_text(encoding="utf-8"))
mode = mode_cfg["mode"]
nonce = mode_cfg["nonce"]

stdin_text = sys.stdin.read()
signals_seen = []

def on_term(signum, _frame):
    signals_seen.append(signum)

signal.signal(signal.SIGTERM, on_term)

record = {
    "mono_start_ns": mono_start,
    "cwd": os.getcwd(),
    "argv": sys.argv[1:],
    "env_keys": sorted(os.environ.keys()),
    "home": os.environ.get("HOME"),
    "path": os.environ.get("PATH"),
    "session": os.environ.get("ONEIRON_SESSION"),
    "door": os.environ.get("ONEIRON_DOOR"),
    "as_dir": os.environ.get("ONEIRON_AS"),
    "room": os.environ.get("ONEIRON_ROOM"),
    "place": os.environ.get("ONEIRON_PLACE"),
    "table": os.environ.get("ONEIRON_TABLE"),
    "stdin": stdin_text,
    "kit_exists": pathlib.Path(".oneiron/kit.txt").is_file(),
    "mcp_exists": pathlib.Path(".mcp.json").is_file(),
    "pid": os.getpid(),
    "ppid": os.getppid(),
    "pgid": os.getpgrp(),
    "mcp_pid": None,
    "mcp_note_id": None,
    "mcp_actor": None,
    "signals": signals_seen,
    "exit_code": None,
    "exit_signal": None,
}

def write_trace():
    record["mono_end_ns"] = time.monotonic_ns()
    fd = os.open(str(TRACE_PATH), os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
    try:
        os.write(fd, (json.dumps(record, ensure_ascii=False) + "\n").encode("utf-8"))
    finally:
        os.close(fd)

if mode == "normal":
    cfg = json.loads(pathlib.Path(".mcp.json").read_text(encoding="utf-8"))
    server = cfg["mcpServers"]["oneiron"]
    mcp_env = {**os.environ, **server["env"]}
    proc = subprocess.Popen(
        [server["command"]] + list(server["args"]),
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        env=mcp_env,
    )
    record["mcp_pid"] = proc.pid

    def rpc(method, params, req_id=None):
        msg = {"jsonrpc": "2.0", "method": method, "params": params}
        if req_id is not None:
            msg["id"] = req_id
        proc.stdin.write(json.dumps(msg) + "\n")
        proc.stdin.flush()
        if req_id is None:
            return None
        line = proc.stdout.readline()
        return json.loads(line)["result"]

    rpc(
        "initialize",
        {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "clock-kit-standin", "version": "1"},
        },
        1,
    )
    rpc("notifications/initialized", {})
    listed = rpc("tools/list", {}, 2)
    tool_names = [t["name"] for t in listed["tools"]]
    assert "notes_create" in tool_names
    note_args = {
        "kind": "decision",
        "title": mode_cfg["note_title"],
        "text": mode_cfg["note_body"],
        "tags": ["clock-turn"],
        "about": [],
        "overrides": {
            "extraction": None,
            "level": None,
            "retention": None,
            "archive_after_days": None,
        },
        "source": "Observed",
        "written_from": [],
        "origin": None,
    }
    res = rpc(
        "tools/call",
        {"name": "notes_create", "arguments": {"args": note_args}},
        3,
    )
    assert not res.get("isError"), f"MCP notes_create failed: {res}"
    body = json.loads(res["content"][0]["text"])
    record["mcp_note_id"] = body["output"]["note"]
    record["mcp_actor"] = body["receipt"]["actor"]["id"]
    proc.stdin.close()
    proc.wait(timeout=15)
    record["exit_code"] = 0
    write_trace()
    sys.stdout.write(f"resident turn done; nonce={nonce}\n")
    sys.stdout.flush()
    sys.exit(0)

if mode == "empty_stdout":
    record["exit_code"] = 0
    write_trace()
    sys.exit(0)

if mode == "invalid_utf8":
    record["exit_code"] = 0
    write_trace()
    sys.stdout.buffer.write(b"\xff\xfe\xfd\n")
    sys.stdout.buffer.flush()
    sys.exit(0)

if mode == "nonzero":
    record["exit_code"] = 17
    write_trace()
    sys.stdout.write(f"partial before failure; nonce={nonce}\n")
    sys.stdout.flush()
    sys.exit(17)

if mode == "signal":
    record["exit_signal"] = int(signal.SIGUSR1)
    write_trace()
    os.kill(os.getpid(), signal.SIGUSR1)
    time.sleep(5)
    sys.exit(1)

if mode == "break_opening":
    cfg = json.loads(pathlib.Path(".mcp.json").read_text(encoding="utf-8"))
    program = cfg["mcpServers"]["oneiron"]["command"]
    unread_json = json.dumps({
        "asked": "verify exact opening completion check",
        "unread": "closed prematurely inside stand-in",
        "session": os.environ["ONEIRON_SESSION"],
    })
    p = subprocess.run(
        [program, "hook", "end", "--session", os.environ["ONEIRON_SESSION"]],
        input=unread_json,
        text=True,
        capture_output=True,
        env=dict(os.environ),
        timeout=30,
    )
    assert p.returncode == 0
    record["exit_code"] = 0
    write_trace()
    sys.stdout.write(f"post-tamper answer; nonce={nonce}\n")
    sys.stdout.flush()
    sys.exit(0)

record["exit_code"] = 99
write_trace()
sys.exit(99)
"#;

struct EnvGuard {
    saved: Vec<(&'static str, Option<OsString>)>,
}

impl EnvGuard {
    fn apply(pairs: &[(&'static str, OsString)]) -> Self {
        let mut saved = Vec::with_capacity(pairs.len());
        for (key, val) in pairs {
            saved.push((*key, env::var_os(key)));
            // SAFETY: this integration test runs single-threaded (`--test-threads=1`) and
            // restores every variable on drop before returning.
            unsafe {
                env::set_var(key, val);
            }
        }
        Self { saved }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        for (key, prev) in self.saved.iter().rev() {
            // SAFETY: restores the exact pre-test process environment.
            unsafe {
                match prev {
                    Some(v) => env::set_var(key, v),
                    None => env::remove_var(key),
                }
            }
        }
    }
}

struct Vault {
    host: Child,
    root: TempDir,
    program: PathBuf,
    standin: PathBuf,
    trace_path: PathBuf,
    mode_path: PathBuf,
}

impl Drop for Vault {
    fn drop(&mut self) {
        drop(self.host.stdin.take());
        let _ = self.host.wait();
    }
}

impl Vault {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        for dir in ["owner", "home", "OLD", "isolation", "bin", "evil-bin"] {
            fs::create_dir(root.path().join(dir)).unwrap();
        }
        fs::write(
            root.path().join("OLD/CHARTER.md"),
            format!("# Charter\n{CHARTER_SENTINEL}\n"),
        )
        .unwrap();
        fs::write(
            root.path().join("OLD/HANDOVER.md"),
            format!("# Handover\n{HANDOVER_SENTINEL}\n"),
        )
        .unwrap();
        fs::write(
            root.path().join("OLD/keep.txt"),
            "old workspace stays untouched\n",
        )
        .unwrap();

        let program = env::var_os("M1_PROGRAM")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_BIN_EXE_host-node")).with_file_name("oneiron")
            });
        assert!(
            program.is_file(),
            "missing oneiron binary at {}",
            program.display()
        );

        let trace_path = root.path().join("trace.jsonl");
        let mode_path = root.path().join("standin-mode.json");
        let standin = root.path().join("bin/claude-standin");
        let script = STANDIN_SCRIPT
            .replace(
                "__TRACE_PATH__",
                &serde_json::to_string(trace_path.to_str().unwrap()).unwrap(),
            )
            .replace(
                "__MODE_PATH__",
                &serde_json::to_string(mode_path.to_str().unwrap()).unwrap(),
            );
        fs::write(&standin, script).unwrap();
        fs::set_permissions(&standin, fs::Permissions::from_mode(0o755)).unwrap();

        let host = Command::new("/bin/bash")
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .args(["-c", VAULT_SETUP])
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
            standin,
            trace_path,
            mode_path,
        };
        let mut ready = String::new();
        BufReader::new(vault.host.stdout.take().unwrap())
            .read_line(&mut ready)
            .unwrap();
        assert_eq!(ready, "ready\n", "local vault failed to initialize");
        vault
    }

    fn set_mode(&self, mode: &str, nonce: &str, note_title: &str, note_body: &str) {
        let payload = json!({
            "mode": mode,
            "nonce": nonce,
            "note_title": note_title,
            "note_body": note_body,
        });
        fs::write(&self.mode_path, payload.to_string()).unwrap();
    }

    fn traces(&self) -> Vec<Value> {
        let Ok(raw) = fs::read_to_string(&self.trace_path) else {
            return Vec::new();
        };
        raw.lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect()
    }

    fn field(&self, prefix: &str, company: &str, key: &str) -> String {
        let made = self.root.path().join(format!("{prefix}-{company}.made"));
        fs::read_to_string(made)
            .unwrap()
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{key}=")))
            .unwrap()
            .to_owned()
    }

    fn lead_field(&self, company: &str, key: &str) -> String {
        self.field("lead", company, key)
    }

    fn carrier_id(&self, company: &str) -> String {
        self.field("carrier", company, "person")
    }

    fn owner_call(&self, verb: &str, place: Option<&str>, args: &str) -> Value {
        let mut cmd = Command::new(&self.program);
        cmd.current_dir(self.root.path())
            .env_clear()
            .env("ONEIRON_DOOR", self.root.path().join("a.keys/door"))
            .args(["call", verb]);
        if let Some(p) = place {
            cmd.args(["--place", p]);
        }
        cmd.arg(args);
        let out = cmd.output().unwrap();
        serde_json::from_slice(&out.stdout).expect("owner door call must print JSON")
    }

    fn owner_call_raw(&self, verb: &str, args_raw_hex: &str) -> Value {
        let out = Command::new(&self.program)
            .current_dir(self.root.path())
            .env_clear()
            .env("ONEIRON_DOOR", self.root.path().join("a.keys/door"))
            .args(["call", verb, "--args-raw", args_raw_hex])
            .output()
            .unwrap();
        serde_json::from_slice(&out.stdout).expect("owner raw call must print JSON")
    }

    fn seat_call(&self, key_dir: &Path, verb: &str, place: &str, args: &str) -> Value {
        let out = Command::new(&self.program)
            .current_dir(self.root.path())
            .env_clear()
            .env("ONEIRON_DOOR", self.root.path().join("a.seat"))
            .arg("--as")
            .arg(key_dir)
            .args(["call", verb, "--place", place, args])
            .output()
            .unwrap();
        serde_json::from_slice(&out.stdout).expect("seat door call must print JSON")
    }

    fn owner_room_turns(&self, company: &str) -> Vec<Value> {
        let place = self.lead_field(company, "place");
        let room = self.lead_field(company, "room");
        let mut turns = Vec::new();
        let mut after = Value::Null;
        loop {
            let args = json!({
                "room": room,
                "after": after,
                "rows": 64,
                "order": "OldestFirst",
            })
            .to_string();
            let resp = self.owner_call("talk.read.room", Some(&place), &args);
            assert_eq!(resp["answer"], "done", "owner talk.read.room: {resp}");
            let out = &resp["output"];
            turns.extend(out["turns"].as_array().cloned().unwrap_or_default());
            if out["next_after"].is_null() {
                break;
            }
            after = out["next_after"].clone();
        }
        turns
    }

    fn owner_notes(&self, company: &str) -> Vec<Value> {
        let place = self.lead_field(company, "place");
        let args = json!({
            "kind": null,
            "tag": null,
            "about": null,
            "count": null,
        })
        .to_string();
        let resp = self.owner_call("notes.list", Some(&place), &args);
        assert_eq!(resp["answer"], "done", "owner notes.list: {resp}");
        resp["output"].as_array().cloned().unwrap_or_default()
    }

    fn owner_doc_text(&self, company: &str, note_id: &str) -> String {
        let place = self.lead_field(company, "place");
        let args = json!({
            "document": {"entity": note_id, "fork": null},
            "at": null,
            "offset": 0,
            "count": 200000,
        })
        .to_string();
        let resp = self.owner_call("memory.read_document_at", Some(&place), &args);
        assert_eq!(
            resp["answer"], "done",
            "owner memory.read_document_at: {resp}"
        );
        resp["output"]["text"].as_str().unwrap().to_string()
    }

    fn owner_receipts_paged(&self) -> (Vec<Value>, usize) {
        let mut all = Vec::new();
        let mut after = None;
        let mut pages = 0usize;
        loop {
            let ask = ReceiptsRecordAsk {
                from: Moment(0),
                to: Moment(u64::MAX),
                after,
                under: None,
                order: ReceiptsOrder::Oldest,
                size: Some(16),
            };
            let raw = core_base::hex::encode(&postcard::to_allocvec(&ask).unwrap());
            let resp = self.owner_call_raw("vault.receipts", &raw);
            assert_eq!(resp["answer"], "done", "owner vault.receipts: {resp}");
            pages += 1;
            let bytes =
                core_base::hex::decode_vec_any_case(resp["output_raw"].as_str().unwrap()).unwrap();
            let page: ReceiptsPage = postcard::from_bytes(&bytes).unwrap();
            all.extend(
                resp["output"]["receipts"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default(),
            );
            after = page.next;
            if after.is_none() {
                break;
            }
        }
        (all, pages)
    }

    fn base_turn(&self, session: &str, resume: &str, task: &str) -> Turn {
        Turn {
            program: self.program.clone(),
            harness: self.standin.clone(),
            new: self.root.path().join("NEW"),
            seats: self.root.path().join("a.seat"),
            lead_key: self.root.path().join("lead-P"),
            place: self.lead_field("P", "place"),
            room: self.lead_field("P", "room"),
            lead: self.lead_field("P", "person"),
            resume: resume.to_string(),
            session: session.to_string(),
            task: task.to_string(),
            table: None,
        }
    }
}

fn dir_snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        for entry in fs::read_dir(&cur).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let rel = path.strip_prefix(dir).unwrap().to_path_buf();
                out.insert(rel, fs::read(&path).unwrap());
            }
        }
    }
    out
}

fn whole_text(turn: &Value) -> String {
    turn["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["text"].as_str())
        .collect()
}

fn turns_with_session(turns: &[Value], session: &str) -> Vec<Value> {
    let needle = format!("session: {session}");
    turns
        .iter()
        .filter(|t| {
            let text = whole_text(t);
            text.starts_with("turn started with the vault's recall")
                && text.lines().any(|line| line.trim() == needle)
        })
        .cloned()
        .collect()
}

fn verify_isolation_controls(v: &Vault) {
    let place_p = v.lead_field("P", "place");
    let room_p = v.lead_field("P", "room");
    let lead_p = v.lead_field("P", "person");
    let place_q = v.lead_field("Q", "place");
    let room_q = v.lead_field("Q", "room");
    let lead_q = v.lead_field("Q", "person");
    let carrier_key = v.root.path().join("carrier-P");
    assert_ne!(place_p, place_q);
    assert_ne!(room_p, room_q);
    assert_ne!(lead_p, lead_q);

    let c_on_q = v.seat_call(
        &carrier_key,
        "talk.wake.read",
        &place_q,
        &json!({"room": room_q, "lead": lead_q, "page": 64}).to_string(),
    );
    assert_eq!(c_on_q["data"]["word"], "grant.missing_power");

    let c_read_room = v.seat_call(
        &carrier_key,
        "talk.read.room",
        &place_p,
        &json!({"room": room_p, "after": null, "rows": 8}).to_string(),
    );
    assert_eq!(c_read_room["data"]["word"], "grant.missing_power");
}

fn run_primary_taken_turn(v: &Vault, old_snap: &BTreeMap<PathBuf, Vec<u8>>) {
    let place_p = v.lead_field("P", "place");
    let room_p = v.lead_field("P", "room");
    let lead_p = v.lead_field("P", "person");
    let carrier_p = v.carrier_id("P");
    let lead_key = v.root.path().join("lead-P");
    let carrier_key = v.root.path().join("carrier-P");

    let raw_reason = concat!(
        "review \"quoted\" 'single' 見積り—日本語; ",
        "touch PWNED_SEMI && touch PWNED_AND | echo $(touch PWNED_SUB) ",
        "`touch PWNED_BT` $HOME * ?"
    );
    let wake_note = json!({
        "kind": "plan",
        "title": "wake not before 1",
        "text": format!("the next wake's reason: {raw_reason}"),
        "tags": ["wake"],
        "about": [],
        "overrides": {
            "extraction": null,
            "level": null,
            "retention": null,
            "archive_after_days": null
        },
        "source": "Observed",
        "written_from": [],
        "origin": null
    })
    .to_string();
    let set_resp = v.seat_call(&lead_key, "notes.create", &place_p, &wake_note);
    assert_eq!(set_resp["answer"], "done", "wake set failed: {set_resp}");

    let take_args = json!({"room": room_p, "lead": lead_p, "page": 64}).to_string();
    let take_resp = v.seat_call(&carrier_key, "talk.wake.take", &place_p, &take_args);
    assert_eq!(take_resp["answer"], "done", "wake take failed: {take_resp}");
    assert_eq!(take_resp["output"]["taken"], true);
    let line = take_resp["output"]["line"].as_str().unwrap();
    let winning_reason = line.strip_prefix("taken: ").unwrap().to_string();
    assert_eq!(
        winning_reason,
        format!("the wake the lead set: {raw_reason}")
    );

    let take_again = v.seat_call(&carrier_key, "talk.wake.take", &place_p, &take_args);
    assert_eq!(take_again["answer"], "done");
    assert_eq!(take_again["output"]["taken"], false);

    let nonce = "nonce-real-turn-7f4c2a19";
    let note_title = format!("turn-note-{nonce}");
    let note_body = format!("written through installed MCP server; nonce={nonce}");
    v.set_mode("normal", nonce, &note_title, &note_body);

    let (before_receipts, _) = v.owner_receipts_paged();
    let before_receipt_ids: BTreeSet<String> = before_receipts
        .iter()
        .filter_map(|r| r["receipt"].as_str().map(str::to_string))
        .collect();
    let before_turns = v.owner_room_turns("P");
    let before_turn_ids: BTreeSet<String> = before_turns
        .iter()
        .filter_map(|t| t["turn"].as_str().map(str::to_string))
        .collect();

    let session_s = "clock-session-primary-01";
    let resume_id = "claude-resume-existing-99";
    let req = v.base_turn(session_s, resume_id, &winning_reason);

    let t_before = Instant::now();
    let mut t_allow = None;
    let mut allow_calls = 0usize;
    let mut observed_opening_id = None;
    let outcome = turn::run_turn(&req, &mut || {
        allow_calls += 1;
        t_allow = Some(Instant::now());
        assert!(v.traces().is_empty(), "harness executed before allow_exec");
        let now_turns = v.owner_room_turns("P");
        let openings: Vec<Value> = turns_with_session(&now_turns, session_s)
            .into_iter()
            .filter(|t| !before_turn_ids.contains(t["turn"].as_str().unwrap()))
            .collect();
        assert_eq!(
            openings.len(),
            1,
            "expected 1 new opening before allow_exec"
        );
        assert_eq!(openings[0]["end"], "Incomplete");
        assert_eq!(openings[0]["row"]["author"], lead_p);
        assert_eq!(openings[0]["row"]["room"], room_p);
        observed_opening_id = openings[0]["turn"].as_str().map(str::to_string);
        true
    });
    let t_after = Instant::now();

    assert_eq!(allow_calls, 1);
    let t_allow = t_allow.unwrap();
    assert!(t_before <= t_allow && t_allow <= t_after);
    let opening_id = observed_opening_id.expect("opening observed at allow_exec");

    assert!(outcome.succeeded(), "unexpected outcome: {outcome:?}");
    assert_eq!(
        outcome,
        Outcome {
            code: Some(0),
            signal: None,
            kept_turn: Some(opening_id.clone()),
            failure: None,
        }
    );

    let traces = v.traces();
    assert_eq!(traces.len(), 1);
    let tr = &traces[0];
    assert_eq!(
        PathBuf::from(tr["cwd"].as_str().unwrap()),
        fs::canonicalize(v.root.path().join("NEW")).unwrap()
    );
    assert_eq!(tr["argv"], json!(["-p", "--resume", resume_id]));
    assert_eq!(tr["session"], session_s);
    assert_ne!(tr["session"], resume_id);
    assert_eq!(tr["door"], v.root.path().join("a.seat").to_str().unwrap());
    assert_eq!(tr["as_dir"], lead_key.to_str().unwrap());
    assert_eq!(tr["room"], room_p);
    assert_eq!(tr["place"], place_p);
    assert!(tr["table"].is_null());
    assert_eq!(tr["home"], v.root.path().join("home").to_str().unwrap());
    assert_eq!(tr["path"], "/usr/local/bin:/usr/bin:/bin");
    let env_keys: BTreeSet<&str> = tr["env_keys"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    for forbidden in [
        "CLAUDE_CONFIG_DIR",
        "XDG_CONFIG_HOME",
        "CARRIER_SECRET_TOKEN",
        "ONEIRON_TABLE",
    ] {
        assert!(!env_keys.contains(forbidden), "leaked env var {forbidden}");
    }
    assert_eq!(tr["kit_exists"], true);
    assert_eq!(tr["mcp_exists"], true);
    assert!(tr["pid"].as_i64().unwrap() > 0);
    assert!(tr["mcp_pid"].as_i64().unwrap() > 0);
    assert_eq!(tr["mcp_actor"], lead_p);
    assert_eq!(tr["exit_code"], 0);
    assert_eq!(tr["signals"], json!([]));
    assert!(tr["mono_start_ns"].as_u64().unwrap() <= tr["mono_end_ns"].as_u64().unwrap());

    let stdin = tr["stdin"].as_str().unwrap();
    let charter_pos = stdin
        .find(CHARTER_SENTINEL)
        .expect("stand-in stdin missing current charter");
    let handover_pos = stdin
        .find(HANDOVER_SENTINEL)
        .expect("stand-in stdin missing current handover");
    let task_pos = stdin
        .find(&winning_reason)
        .expect("stand-in stdin missing literal task");
    assert!(charter_pos < task_pos, "charter must appear before task");
    assert!(handover_pos < task_pos, "handover must appear before task");
    assert_eq!(
        stdin.matches(&winning_reason).count(),
        1,
        "exact task must appear once as data"
    );
    assert!(stdin.ends_with(&winning_reason));

    for bad in ["PWNED_SEMI", "PWNED_AND", "PWNED_SUB", "PWNED_BT"] {
        assert!(!v.root.path().join("NEW").join(bad).exists());
        assert!(!v.root.path().join(bad).exists());
    }
    assert_eq!(dir_snapshot(&v.root.path().join("OLD")), *old_snap);

    let after_turns = v.owner_room_turns("P");
    let new_turns: Vec<Value> = after_turns
        .iter()
        .filter(|t| !before_turn_ids.contains(t["turn"].as_str().unwrap()))
        .cloned()
        .collect();
    assert_eq!(
        new_turns.len(),
        1,
        "expected exactly one turn added to R (no duplicate opening or C post)"
    );
    let completed = &new_turns[0];
    assert_eq!(completed["turn"], opening_id);
    assert_eq!(completed["end"], "Complete");
    assert_eq!(completed["row"]["author"], lead_p);
    assert_eq!(completed["row"]["room"], room_p);
    let full_text = whole_text(completed);
    let mcp_note_id = tr["mcp_note_id"].as_str().unwrap();
    assert!(
        full_text.contains(nonce),
        "nonce missing from completed turn"
    );
    assert!(
        full_text.contains(mcp_note_id),
        "MCP note id not booked in completed turn wrote: line"
    );
    assert!(!full_text.contains("the end of this turn is not kept:"));
    assert!(
        !after_turns
            .iter()
            .any(|t| t["row"]["author"].as_str() == Some(carrier_p.as_str())),
        "carrier C must never post in R"
    );

    let notes = v.owner_notes("P");
    let note = notes
        .iter()
        .find(|n| n["note"].as_str() == Some(mcp_note_id))
        .expect("MCP note missing from Owner notes.list");
    assert_eq!(note["writer"], lead_p);
    assert_eq!(note["title"], note_title);
    assert!(v.owner_doc_text("P", mcp_note_id).contains(nonce));

    let (after_receipts, pages) = v.owner_receipts_paged();
    assert!(pages >= 2, "expected paged receipts across multiple pages");
    let new_receipts: Vec<&Value> = after_receipts
        .iter()
        .filter(|r| !before_receipt_ids.contains(r["receipt"].as_str().unwrap()))
        .collect();
    let post_receipts: Vec<&&Value> = new_receipts
        .iter()
        .filter(|r| r["verb"].as_str() == Some("talk.turn.post") && r["outer"].is_null())
        .collect();
    assert_eq!(
        post_receipts.len(),
        2,
        "expected exactly 2 top-level talk.turn.post receipts (open + complete)"
    );
    for r in &post_receipts {
        assert_eq!(r["actor"]["kind"], "Person");
        assert_eq!(r["actor"]["id"], lead_p);
    }
    let note_create_receipts: Vec<&&Value> = new_receipts
        .iter()
        .filter(|r| r["verb"].as_str() == Some("notes.create") && r["outer"].is_null())
        .collect();
    assert!(
        !note_create_receipts.is_empty(),
        "expected MCP notes.create receipt"
    );
    for r in &note_create_receipts {
        assert_eq!(r["actor"]["kind"], "Person");
        assert_eq!(r["actor"]["id"], lead_p);
    }
    assert!(
        !new_receipts
            .iter()
            .any(|r| r["actor"]["id"].as_str() == Some(carrier_p.as_str())),
        "no carrier receipts should occur during run_turn"
    );
}

fn verify_allow_exec_denial(v: &Vault) {
    let trace_before = v.traces().len();
    let req = v.base_turn(
        "clock-session-deny-02",
        "claude-resume-existing-99",
        "check deny gate",
    );
    let mut called = 0usize;
    let out = turn::run_turn(&req, &mut || {
        called += 1;
        let openings = turns_with_session(&v.owner_room_turns("P"), "clock-session-deny-02");
        assert_eq!(openings.len(), 1);
        assert_eq!(openings[0]["end"], "Incomplete");
        false
    });
    assert_eq!(called, 1);
    assert!(!out.succeeded());
    assert_eq!(
        out,
        Outcome {
            code: None,
            signal: None,
            kept_turn: None,
            failure: Some("exec_denied".into()),
        }
    );
    assert_eq!(v.traces().len(), trace_before, "harness ran despite false");
    let openings = turns_with_session(&v.owner_room_turns("P"), "clock-session-deny-02");
    assert_eq!(openings.len(), 1);
    assert_eq!(openings[0]["end"], "Incomplete");
}

fn verify_preopen_rejections(v: &Vault) {
    let mcp_path = v.root.path().join("NEW/.mcp.json");
    let good_mcp = fs::read_to_string(&mcp_path).unwrap();
    let turns_before = v.owner_room_turns("P").len();
    let traces_before = v.traces().len();

    let assert_rejected = |req: &Turn, want: &str| {
        let mut called = false;
        let out = turn::run_turn(req, &mut || {
            called = true;
            true
        });
        assert!(!called, "allow_exec called on rejected case {want}");
        assert!(!out.succeeded());
        assert_eq!(out.code, None);
        assert_eq!(out.signal, None);
        assert_eq!(out.kept_turn, None);
        assert_eq!(out.failure.as_deref(), Some(want), "got {out:?}");
    };

    let mut owner_door = v.base_turn("s-owner-door", "r-1", "task");
    owner_door.seats = v.root.path().join("a.keys/door");
    assert_rejected(&owner_door, "invalid_seats");

    let same_id = v.base_turn("same-id-01", "same-id-01", "task");
    assert_rejected(&same_id, "invalid_session");

    let mut bad_place = v.base_turn("s-bad-place", "r-1", "task");
    bad_place.place = "not-json".into();
    assert_rejected(&bad_place, "invalid_place");

    let mut bad_table = v.base_turn("s-bad-table", "r-1", "task");
    bad_table.table = Some("{}".into());
    assert_rejected(&bad_table, "invalid_table");

    let mut carrier_key_turn = v.base_turn("s-carrier-key", "r-1", "task");
    carrier_key_turn.lead_key = v.root.path().join("carrier-P");
    assert_rejected(&carrier_key_turn, "invalid_mcp_config");

    let mut tampered: Value = serde_json::from_str(&good_mcp).unwrap();
    tampered["mcpServers"]["oneiron"]["args"] = json!([
        "--as",
        v.root.path().join("carrier-P").to_str().unwrap(),
        "mcp"
    ]);
    fs::write(&mcp_path, tampered.to_string()).unwrap();
    assert_rejected(&carrier_key_turn, "room_unreadable");

    let tamper_cases: Vec<Box<dyn Fn(&mut Value)>> = vec![
        Box::new(|doc| {
            doc["mcpServers"]["oneiron"]["env"]["ONEIRON_DOOR"] =
                json!(v.root.path().join("a.keys/door").to_str().unwrap());
        }),
        Box::new(|doc| {
            doc["mcpServers"]["oneiron"]["env"]["ONEIRON_PLACE"] =
                json!(v.lead_field("Q", "place"));
        }),
        Box::new(|doc| {
            doc["mcpServers"]["oneiron"]["env"]["ONEIRON_ROOM"] = json!(v.lead_field("Q", "room"));
        }),
        Box::new(|doc| {
            doc["mcpServers"]["oneiron"]["args"] = json!([
                "--as",
                v.root.path().join("lead-Q").to_str().unwrap(),
                "mcp"
            ]);
        }),
        Box::new(|doc| {
            doc["mcpServers"]["oneiron"]["command"] = json!("/bin/echo");
        }),
        Box::new(|doc| {
            doc["mcpServers"]["oneiron"]["env"]["ONEIRON_SESSION"] = json!("hardcoded");
        }),
        Box::new(|doc| {
            doc["mcpServers"]["rogue"] = json!({"command": "/bin/true", "args": [], "env": {}});
        }),
    ];
    let valid_req = v.base_turn("s-tamper", "r-1", "task");
    for mutate in tamper_cases {
        let mut doc: Value = serde_json::from_str(&good_mcp).unwrap();
        mutate(&mut doc);
        fs::write(&mcp_path, doc.to_string()).unwrap();
        assert_rejected(&valid_req, "invalid_mcp_config");
    }
    fs::write(&mcp_path, &good_mcp).unwrap();

    let reused = v.base_turn("clock-session-deny-02", "r-1", "reused session");
    assert_rejected(&reused, "session_already_open");

    let noop_prog = v.root.path().join("bin/noop-hook-start");
    fs::write(&noop_prog, "#!/bin/sh\necho fake recall\nexit 0\n").unwrap();
    fs::set_permissions(&noop_prog, fs::Permissions::from_mode(0o755)).unwrap();
    let mut doc: Value = serde_json::from_str(&good_mcp).unwrap();
    doc["mcpServers"]["oneiron"]["command"] = json!(noop_prog.to_str().unwrap());
    fs::write(&mcp_path, doc.to_string()).unwrap();
    let mut noop_req = v.base_turn("s-noop-start", "r-1", "task");
    noop_req.program = noop_prog;
    assert_rejected(&noop_req, "opening_unverified");
    fs::write(&mcp_path, &good_mcp).unwrap();

    assert_eq!(v.owner_room_turns("P").len(), turns_before);
    assert_eq!(v.traces().len(), traces_before);
}

fn verify_unread_and_failure_modes(v: &Vault) {
    let cases = [
        (
            "empty_stdout",
            "s-unread-empty",
            Some(0),
            None,
            "transcript_unread",
        ),
        (
            "invalid_utf8",
            "s-unread-utf8",
            Some(0),
            None,
            "transcript_unread",
        ),
        ("nonzero", "s-exit-17", Some(17), None, "harness_nonzero"),
        ("signal", "s-sigusr1", None, Some(10), "harness_signaled"),
    ];
    for (mode, session, want_code, want_sig, want_fail) in cases {
        v.set_mode(mode, "nonce-unused", "t", "b");
        let req = v.base_turn(
            session,
            "claude-resume-existing-99",
            "verify failure reporting",
        );
        let out = turn::run_turn(&req, &mut || true);
        assert!(!out.succeeded());
        assert_eq!(
            out,
            Outcome {
                code: want_code,
                signal: want_sig,
                kept_turn: None,
                failure: Some(want_fail.into()),
            },
            "mode {mode}"
        );
        let openings = turns_with_session(&v.owner_room_turns("P"), session);
        assert_eq!(openings.len(), 1, "mode {mode}");
        assert_eq!(
            openings[0]["end"], "Incomplete",
            "mode {mode} must stay Incomplete"
        );
        assert!(
            whole_text(&openings[0]).contains("the end of this turn is not kept: "),
            "mode {mode} must record unread marker"
        );
    }

    v.set_mode("break_opening", "nonce-tamper", "t", "b");
    let req = v.base_turn(
        "s-break-opening",
        "claude-resume-existing-99",
        "verify exact opening completion check",
    );
    let out = turn::run_turn(&req, &mut || true);
    assert!(!out.succeeded());
    assert_eq!(
        out,
        Outcome {
            code: Some(0),
            signal: None,
            kept_turn: None,
            failure: Some("completion_unverified".into()),
        }
    );

    let mcp_path = v.root.path().join("NEW/.mcp.json");
    let good_mcp = fs::read_to_string(&mcp_path).unwrap();
    let fail_end_prog = v.root.path().join("bin/fail-hook-end");
    let real_prog = v.program.to_str().unwrap();
    fs::write(
        &fail_end_prog,
        format!(
            "#!/bin/sh\nif [ \"$1\" = \"hook\" ] && [ \"$2\" = \"end\" ]; then exit 1; fi\nexec \"{real_prog}\" \"$@\"\n"
        ),
    )
    .unwrap();
    fs::set_permissions(&fail_end_prog, fs::Permissions::from_mode(0o755)).unwrap();
    let mut doc: Value = serde_json::from_str(&good_mcp).unwrap();
    doc["mcpServers"]["oneiron"]["command"] = json!(fail_end_prog.to_str().unwrap());
    fs::write(&mcp_path, doc.to_string()).unwrap();

    v.set_mode(
        "normal",
        "nonce-fail-end",
        "fail-end-note",
        "note body for failed hook end verification",
    );
    let mut req = v.base_turn(
        "s-fail-hook-end",
        "claude-resume-existing-99",
        "verify failed hook end keeps clean exit code",
    );
    req.program = fail_end_prog;
    let out = turn::run_turn(&req, &mut || true);
    fs::write(&mcp_path, &good_mcp).unwrap();
    assert!(!out.succeeded());
    assert_eq!(
        out,
        Outcome {
            code: Some(0),
            signal: None,
            kept_turn: None,
            failure: Some("hook_end_failed".into()),
        }
    );
    let openings = turns_with_session(&v.owner_room_turns("P"), "s-fail-hook-end");
    assert_eq!(openings.len(), 1);
    assert_eq!(openings[0]["end"], "Incomplete");
}

fn verify_table_passthrough(v: &Vault) {
    let nonce = "nonce-table-ok-55aa";
    v.set_mode(
        "normal",
        nonce,
        "table-note",
        &format!("note with table {nonce}"),
    );
    let mut req = v.base_turn(
        "s-with-table",
        "claude-resume-existing-99",
        "turn with table",
    );
    req.table = Some(v.lead_field("P", "place"));
    let out = turn::run_turn(&req, &mut || true);
    assert!(out.succeeded(), "table turn failed: {out:?}");
    let last = v.traces().pop().unwrap();
    assert_eq!(last["table"].as_str(), req.table.as_deref());
}

#[test]
fn clock_kit_turn() {
    let v = Vault::new();
    verify_isolation_controls(&v);
    let old_snap = dir_snapshot(&v.root.path().join("OLD"));
    let q_turns_before = v.owner_room_turns("Q");
    let q_notes_before = v.owner_notes("Q");

    let _env = EnvGuard::apply(&[
        ("HOME", v.root.path().join("home").into_os_string()),
        (
            "ONEIRON_DOOR",
            v.root.path().join("a.keys/door").into_os_string(),
        ),
        (
            "ONEIRON_AS",
            v.root.path().join("carrier-P").into_os_string(),
        ),
        ("ONEIRON_PLACE", v.lead_field("Q", "place").into()),
        ("ONEIRON_ROOM", v.lead_field("Q", "room").into()),
        ("ONEIRON_SESSION", "poisoned-parent-session".into()),
        ("ONEIRON_TABLE", v.lead_field("Q", "place").into()),
        (
            "CLAUDE_CONFIG_DIR",
            v.root.path().join("evil-claude").into_os_string(),
        ),
        (
            "XDG_CONFIG_HOME",
            v.root.path().join("evil-xdg").into_os_string(),
        ),
        ("CARRIER_SECRET_TOKEN", SECRET_BAIT.into()),
        (
            "PATH",
            format!("{}:/usr/bin:/bin", v.root.path().join("evil-bin").display()).into(),
        ),
    ]);

    run_primary_taken_turn(&v, &old_snap);
    verify_allow_exec_denial(&v);
    verify_preopen_rejections(&v);
    verify_unread_and_failure_modes(&v);
    verify_table_passthrough(&v);

    assert_eq!(dir_snapshot(&v.root.path().join("OLD")), old_snap);
    assert_eq!(v.owner_room_turns("Q"), q_turns_before);
    assert_eq!(v.owner_notes("Q"), q_notes_before);

    let trace_raw = fs::read_to_string(&v.trace_path).unwrap();
    assert!(!trace_raw.contains(SECRET_BAIT), "secret leaked into trace");
}
