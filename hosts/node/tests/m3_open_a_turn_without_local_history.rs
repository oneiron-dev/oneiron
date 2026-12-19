//! A fresh local kit with no prior transcript opens ONE turn on the verified preceding outcome: real vault, kit,
//! hooks, MCP server and room; a local stand-in harness only (row m3-open-a-turn-without-local-history).
#[path = "../src/clock/turn.rs"]
mod turn;

use core_gate_bodies::core_body::part_b::vault::{ReceiptsOrder, ReceiptsPage, ReceiptsRecordAsk};
use core_rows::scope::Moment;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use tempfile::TempDir;
use turn::{Outcome, Turn};

const CHARTER_SENTINEL: &str = "CHARTER-SENTINEL-FRESH-KIT: every turn is kept whole.";
const HANDOVER_SENTINEL: &str = "HANDOVER-SENTINEL-FRESH-KIT: the ledger stands at batch 7.";
const SECRET_BAIT: &str = "parent-secret-must-never-leak-5c4b3a";
const WARM_BAIT: &str = "warm-transcript-bait-is-no-conversation-8d7e";
/// The custody revision the local checkouts are verified at, and another one a pin may carry.
const REVISION: &str = "tree-3f9a6c1e";
const OTHER_REVISION: &str = "tree-77b0d24a";
const ALLOWANCE: usize = 4096;
const PREVIOUS: &str = "previous outcome, as data";
/// What the opening's own line of the pinned turn says in place of its text, which the block shows.
const SHOWN_BELOW: &str = "shown below, as the previous outcome";
/// The model an entry names; another one a kit may name.
const ENTRY_MODEL: &str = "claude-entry-model";
const KIT_MODEL: &str = "claude-kit-model";
const OPENED: &str = "turn started with the vault's recall";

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
import subprocess
import sys

TRACE_PATH = pathlib.Path(__TRACE_PATH__)
MODE_PATH = pathlib.Path(__MODE_PATH__)

mode_cfg = json.loads(MODE_PATH.read_text(encoding="utf-8"))
record = {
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
    "stdin": sys.stdin.read(),
    "kit_exists": pathlib.Path(".oneiron/kit.txt").is_file(),
    "mcp_exists": pathlib.Path(".mcp.json").is_file(),
}

server = json.loads(pathlib.Path(".mcp.json").read_text(encoding="utf-8"))["mcpServers"]["oneiron"]
proc = subprocess.Popen(
    [server["command"]] + list(server["args"]),
    stdin=subprocess.PIPE,
    stdout=subprocess.PIPE,
    stderr=subprocess.DEVNULL,
    text=True,
    env={**os.environ, **server["env"]},
)

def rpc(method, params, req_id=None):
    msg = {"jsonrpc": "2.0", "method": method, "params": params}
    if req_id is not None:
        msg["id"] = req_id
    proc.stdin.write(json.dumps(msg) + "\n")
    proc.stdin.flush()
    if req_id is None:
        return None
    return json.loads(proc.stdout.readline())["result"]

rpc("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "fresh-kit-standin", "version": "1"}}, 1)
rpc("notifications/initialized", {})
note = {
    "kind": "decision",
    "title": mode_cfg["note_title"],
    "text": mode_cfg["note_body"],
    "tags": ["fresh-turn"],
    "about": [],
    "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
    "source": "Observed",
    "written_from": [],
    "origin": None,
}
res = rpc("tools/call", {"name": "notes_create", "arguments": {"args": note}}, 2)
assert not res.get("isError"), f"MCP notes_create failed: {res}"
body = json.loads(res["content"][0]["text"])
record["mcp_note_id"] = body["output"]["note"]
record["mcp_actor"] = body["receipt"]["actor"]["id"]
proc.stdin.close()
proc.wait(timeout=15)
fd = os.open(str(TRACE_PATH), os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
try:
    os.write(fd, (json.dumps(record, ensure_ascii=False) + "\n").encode("utf-8"))
finally:
    os.close(fd)
sys.stdout.write(mode_cfg["answer"] + "\n")
sys.stdout.flush()
"#;

/// Both tests set the process environment the runner reads (`HOME`, the parent's poison) and start hosts that inherit
/// it: they run one at a time, whatever the test harness's threads. Held first, for the whole test.
fn one_at_a_time() -> MutexGuard<'static, ()> {
    static ENVIRONMENT: Mutex<()> = Mutex::new(());
    ENVIRONMENT.lock().unwrap_or_else(PoisonError::into_inner)
}

struct EnvGuard {
    saved: Vec<(&'static str, Option<OsString>)>,
}

impl EnvGuard {
    fn apply(pairs: &[(&'static str, OsString)]) -> Self {
        let mut saved = Vec::with_capacity(pairs.len());
        for (key, val) in pairs {
            saved.push((*key, env::var_os(key)));
            // SAFETY: the tests of this target run one at a time ([`one_at_a_time`], held for the whole test) and
            // restore every variable on drop before returning.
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
        let old = root.path().join("OLD");
        fs::write(
            old.join("CHARTER.md"),
            format!("# Charter\n{CHARTER_SENTINEL}\n"),
        )
        .unwrap();
        fs::write(
            old.join("HANDOVER.md"),
            format!("# Handover\n{HANDOVER_SENTINEL}\n"),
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
        let quoted = |p: &Path| serde_json::to_string(p.to_str().unwrap()).unwrap();
        let script = STANDIN_SCRIPT
            .replace("__TRACE_PATH__", &quoted(&trace_path))
            .replace("__MODE_PATH__", &quoted(&mode_path));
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

    /// The parent's environment, poisoned: a fresh turn takes nothing from it but HOME.
    fn parent_env(&self) -> EnvGuard {
        let at = |rel: &str| self.root.path().join(rel).into_os_string();
        EnvGuard::apply(&[
            ("HOME", at("home")),
            ("ONEIRON_DOOR", at("a.keys/door")),
            ("ONEIRON_AS", at("carrier-P")),
            ("ONEIRON_PLACE", self.lead_field("Q", "place").into()),
            ("ONEIRON_ROOM", self.lead_field("Q", "room").into()),
            ("ONEIRON_SESSION", "poisoned-parent-session".into()),
            ("ONEIRON_TABLE", self.lead_field("Q", "place").into()),
            ("CLAUDE_CONFIG_DIR", at("evil-claude")),
            ("XDG_CONFIG_HOME", at("evil-xdg")),
            ("CARRIER_SECRET_TOKEN", SECRET_BAIT.into()),
            (
                "PATH",
                format!(
                    "{}:/usr/bin:/bin",
                    self.root.path().join("evil-bin").display()
                )
                .into(),
            ),
        ])
    }

    fn set_answer(&self, nonce: &str, answer: &str) {
        let payload = json!({
            "note_title": format!("fresh-turn-note-{nonce}"),
            "note_body": format!("written through the installed MCP server; nonce={nonce}"),
            "answer": answer,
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

    fn owner_call(&self, verb: &str, place: &str, args: &str) -> Value {
        let out = Command::new(&self.program)
            .current_dir(self.root.path())
            .env_clear()
            .env("ONEIRON_DOOR", self.root.path().join("a.keys/door"))
            .args(["call", verb, "--place", place, args])
            .output()
            .unwrap();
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

    /// Every turn of a company's room as the Owner reads it, oldest first.
    fn room_turns(&self, company: &str) -> Vec<Value> {
        let place = self.lead_field(company, "place");
        let room = self.lead_field(company, "room");
        let mut turns = Vec::new();
        let mut after = Value::Null;
        loop {
            let args = json!({"room": room, "after": after, "rows": 64, "order": "OldestFirst"});
            let resp = self.owner_call("talk.read.room", &place, &args.to_string());
            assert_eq!(resp["answer"], "done", "owner talk.read.room: {resp}");
            let out = &resp["output"];
            turns.extend(out["turns"].as_array().cloned().unwrap_or_default());
            if out["next_after"].is_null() {
                return turns;
            }
            after = out["next_after"].clone();
        }
    }

    /// Every receipt of the vault, oldest first.
    fn receipts(&self) -> Vec<Value> {
        let mut all = Vec::new();
        let mut after = None;
        loop {
            let ask = ReceiptsRecordAsk {
                from: Moment(0),
                to: Moment(u64::MAX),
                after,
                under: None,
                order: ReceiptsOrder::Oldest,
                size: Some(64),
            };
            let raw = core_base::hex::encode(&postcard::to_allocvec(&ask).unwrap());
            let resp = self.owner_call_raw("vault.receipts", &raw);
            assert_eq!(resp["answer"], "done", "owner vault.receipts: {resp}");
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
                return all;
            }
        }
    }

    /// A turn written straight into a company's room: by the key `as_key` at the seats' side, else by the Owner.
    fn post(&self, as_key: Option<&Path>, company: &str, text: &str, end: &str) -> String {
        let place = self.lead_field(company, "place");
        let room = self.lead_field(company, "room");
        let page = json!({"room": room, "after": null, "rows": 1, "order": "NewestFirst"});
        let read = self.owner_call("talk.read.room", &place, &page.to_string());
        assert_eq!(read["answer"], "done", "owner talk.read.room: {read}");
        let args = json!({
            "placing": {
                "room": room,
                "thread": null,
                "head": read["output"]["head"],
                "answers": null,
                "addressed": [],
                "once_for": null,
                "continues": null,
                "regenerates": null,
                "started_session": null,
            },
            "parts": [{"text": text, "quote": null}],
            "end": end,
            "level": null,
        })
        .to_string();
        let resp = match as_key {
            Some(key) => self.seat_call(key, "talk.turn.post", &place, &args),
            None => self.owner_call("talk.turn.post", &place, &args),
        };
        assert_eq!(resp["answer"], "done", "talk.turn.post: {resp}");
        resp["output"]["turn"].as_str().unwrap().to_string()
    }

    /// The model the kit installed in `new` names.
    fn kit_model(&self, new: &Path) -> String {
        let mcp = fs::read_to_string(new.join(".mcp.json")).unwrap();
        let mcp: Value = serde_json::from_str(&mcp).unwrap();
        mcp["mcpServers"]["oneiron"]["env"]["ONEIRON_MODEL"]
            .as_str()
            .unwrap()
            .to_string()
    }

    /// The kit installed in `new`, naming `model` as its harness's.
    fn set_kit_model(&self, new: &Path, model: &str) {
        let path = new.join(".mcp.json");
        let mut mcp: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        mcp["mcpServers"]["oneiron"]["env"]["ONEIRON_MODEL"] = json!(model);
        fs::write(&path, mcp.to_string()).unwrap();
    }

    /// A fresh local NEW: a folder of its own with the installed kit, and no transcript of any session.
    fn fresh_new(&self, name: &str) -> PathBuf {
        let fresh = self.root.path().join(name);
        fs::create_dir_all(fresh.join(".oneiron")).unwrap();
        let warm = self.root.path().join("NEW");
        fs::copy(
            warm.join(".oneiron/kit.txt"),
            fresh.join(".oneiron/kit.txt"),
        )
        .unwrap();
        fs::copy(warm.join(".mcp.json"), fresh.join(".mcp.json")).unwrap();
        fresh
    }

    /// Warm data on the machine: a harness's session store under HOME, never a conversation of a fresh turn.
    fn plant_session_store(&self) {
        let store = self.root.path().join("home/.claude/projects/-warm-NEW");
        fs::create_dir_all(&store).unwrap();
        let line = json!({"type": "user", "message": {"role": "user", "content": WARM_BAIT}});
        fs::write(
            store.join("claude-resume-warm-01.jsonl"),
            format!("{line}\n"),
        )
        .unwrap();
    }

    fn turn_in(&self, new: &Path, session: &str, resume: &str, task: &str) -> Turn {
        Turn {
            program: self.program.clone(),
            harness: self.standin.clone(),
            new: new.to_path_buf(),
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

    /// Take back every Standing Grant held by the lead at the company's place and remove the lead
    /// from the company's room.
    fn revoke_lead_access(&self, company: &str) {
        let place = self.lead_field(company, "place");
        let room = self.lead_field(company, "room");
        let lead = self.lead_field(company, "person");
        let shown = self.owner_call("grant.show", &place, "null");
        assert_eq!(shown["answer"], "done", "owner grant.show: {shown}");
        let mut taken = 0usize;
        for pair in shown["output"]["grants"].as_array().unwrap() {
            let grant = &pair[0];
            let state = pair[1].as_str().unwrap_or_default();
            if state == "Standing" && grant["holder"]["id"].as_str() == Some(lead.as_str()) {
                let args = json!({"grant": grant["id"]}).to_string();
                let resp = self.owner_call("grant.take_back", &place, &args);
                assert_eq!(resp["answer"], "done", "owner grant.take_back: {resp}");
                taken += 1;
            }
        }
        assert!(taken > 0, "lead held at least one standing grant");
        let args = json!({"room": room, "who": lead}).to_string();
        let removed = self.owner_call("scope.remove_from_room", &place, &args);
        assert_eq!(
            removed["answer"], "done",
            "owner scope.remove_from_room: {removed}"
        );
    }

    /// Continue an open turn as the company's lead with explicit message parts.
    fn continue_turn_as_lead(&self, company: &str, open_turn_id: &str, parts: &[&str], end: &str) {
        let place = self.lead_field(company, "place");
        let room = self.lead_field(company, "room");
        let page = json!({"room": room, "after": null, "rows": 1, "order": "NewestFirst"});
        let read = self.owner_call("talk.read.room", &place, &page.to_string());
        assert_eq!(read["answer"], "done", "owner talk.read.room: {read}");
        let part_values: Vec<Value> = parts
            .iter()
            .map(|text| json!({"text": text, "quote": null}))
            .collect();
        let args = json!({
            "placing": {
                "room": room,
                "thread": null,
                "head": read["output"]["head"],
                "answers": null,
                "addressed": [],
                "once_for": null,
                "continues": open_turn_id,
                "regenerates": null,
                "started_session": null,
            },
            "parts": part_values,
            "end": end,
            "level": null,
        })
        .to_string();
        let key = self.root.path().join(format!("lead-{company}"));
        let resp = self.seat_call(&key, "talk.turn.post", &place, &args);
        assert_eq!(resp["answer"], "done", "lead talk.turn.post: {resp}");
        assert_eq!(resp["output"]["turn"].as_str(), Some(open_turn_id));
    }

    /// Open a real turn via `run_turn` (stopped at `allow_exec`), then complete it as the lead.
    fn open_and_complete_with_parts(
        &self,
        new: &Path,
        session: &str,
        task: &str,
        parts: &[&str],
    ) -> String {
        let before = ids(&self.room_turns("P"), "turn");
        let req = self.turn_in(new, session, "claude-resume-open", task);
        let out = turn::run_turn(&req, &mut || false);
        assert_eq!(out.failure.as_deref(), Some("exec_denied"));
        let openings: Vec<Value> = openings_of(&self.room_turns("P"), session)
            .into_iter()
            .filter(|t| !before.contains(t["turn"].as_str().unwrap()))
            .collect();
        assert_eq!(openings.len(), 1, "one real opening to continue");
        let open_id = openings[0]["turn"].as_str().unwrap().to_string();
        self.continue_turn_as_lead("P", &open_id, parts, "Complete");
        open_id
    }

    /// Stand-in harness that reads only the start of stdin, closes fd 0 early, writes a normal
    /// answer, and exits 0.
    fn write_early_close_harness(&self, marker_path: &Path, answer: &str) -> PathBuf {
        let harness = self.root.path().join("bin/early-close-harness");
        let marker = serde_json::to_string(marker_path.to_str().unwrap()).unwrap();
        let answer_lit = serde_json::to_string(answer).unwrap();
        let script = r#"#!/usr/bin/python3
import json
import os
import pathlib
import sys

chunk = os.read(0, 64)
os.close(0)
pathlib.Path(__MARKER__).write_text(
    json.dumps({"read_bytes": len(chunk)}), encoding="utf-8"
)
sys.stdout.write(__ANSWER__ + "\n")
sys.stdout.flush()
"#
        .replace("__MARKER__", &marker)
        .replace("__ANSWER__", &answer_lit);
        fs::write(&harness, script).unwrap();
        fs::set_permissions(&harness, fs::Permissions::from_mode(0o755)).unwrap();
        harness
    }
}

fn ids(values: &[Value], key: &str) -> BTreeSet<String> {
    values
        .iter()
        .filter_map(|v| v[key].as_str().map(str::to_string))
        .collect()
}

fn whole_text(turn: &Value) -> String {
    turn["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["text"].as_str())
        .collect()
}

/// What a kept turn holds after its opening: the outcome a later fresh turn is shown.
fn kept_outcome(turn: &Value) -> String {
    let texts: Vec<&str> = turn["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["text"].as_str().unwrap())
        .collect();
    let after_opening = match texts.as_slice() {
        [first, rest @ ..] if first.starts_with(OPENED) => rest,
        all => all,
    };
    after_opening.iter().copied().collect()
}

fn turn_of<'a>(turns: &'a [Value], id: &str) -> &'a Value {
    turns
        .iter()
        .find(|t| t["turn"].as_str() == Some(id))
        .unwrap_or_else(|| panic!("no turn {id} in the room"))
}

fn openings_of(turns: &[Value], session: &str) -> Vec<Value> {
    let needle = format!("session: {session}");
    turns
        .iter()
        .filter(|t| {
            let text = whole_text(t);
            text.starts_with(OPENED) && text.lines().any(|line| line.trim() == needle)
        })
        .cloned()
        .collect()
}

/// The receipts written since `before`, oldest first, top-level, by the person `actor`.
fn new_receipts_of<'a>(
    receipts: &'a [Value],
    before: &BTreeSet<String>,
    actor: &str,
) -> Vec<&'a Value> {
    receipts
        .iter()
        .filter(|r| !before.contains(r["receipt"].as_str().unwrap()))
        .filter(|r| r["outer"].is_null())
        .filter(|r| r["actor"]["kind"] == "Person" && r["actor"]["id"].as_str() == Some(actor))
        .collect()
}

fn count_verb(receipts: &[&Value], verb: &str) -> usize {
    receipts.iter().filter(|r| r["verb"] == verb).count()
}

/// The previous outcome's block as the harness read it: from its label to the literal task, its blank line after.
fn block_of<'a>(stdin: &'a str, label: &str, task: &str) -> &'a str {
    let at = stdin
        .find(label)
        .expect("the labelled previous outcome is shown");
    assert!(
        stdin[..at].ends_with("\n\n"),
        "a blank line after the opening"
    );
    assert!(stdin.ends_with(task), "the literal task is the suffix");
    &stdin[at..stdin.len() - task.len()]
}

/// One fresh turn that must succeed. The go-ahead is asked once, before the harness runs, when the opening stands
/// Incomplete and, with a pin, after the lead's read of the pinned turn (its first act); a first turn reads none.
/// Then: one new lead turn in the room, the opening's own, Complete; two top-level posts, both the lead's.
/// Gives the stand-in's trace and the kept turn.
fn fresh_turn(
    v: &Vault,
    req: &Turn,
    entry: &[&str],
    pin: Option<(&str, &str)>,
    allowance: usize,
) -> (Value, String) {
    let lead = v.lead_field("P", "person");
    let before_receipts = ids(&v.receipts(), "receipt");
    let before_turns = ids(&v.room_turns("P"), "turn");
    let traces_before = v.traces().len();
    let mut asked = 0usize;
    let mut opening_id = None;
    let out = turn::run_fresh(req, entry, REVISION, pin, allowance, &mut || {
        asked += 1;
        assert_eq!(
            v.traces().len(),
            traces_before,
            "the harness ran before the go-ahead"
        );
        let openings: Vec<Value> = openings_of(&v.room_turns("P"), &req.session)
            .into_iter()
            .filter(|t| !before_turns.contains(t["turn"].as_str().unwrap()))
            .collect();
        assert_eq!(
            openings.len(),
            1,
            "one verified opening before the go-ahead"
        );
        assert_eq!(openings[0]["end"], "Incomplete");
        assert_eq!(openings[0]["row"]["author"], lead);
        let receipts = v.receipts();
        let mine = new_receipts_of(&receipts, &before_receipts, &lead);
        let first = mine.first().map(|r| r["verb"].clone());
        assert_eq!(
            first == Some(json!("talk.read.turn")),
            pin.is_some(),
            "the pin is read first, and only a pin"
        );
        opening_id = openings[0]["turn"].as_str().map(str::to_string);
        true
    });
    assert_eq!(asked, 1, "the go-ahead is asked once");
    let kept = opening_id.unwrap();
    let want = Outcome {
        code: Some(0),
        signal: None,
        kept_turn: Some(kept.clone()),
        failure: None,
    };
    assert_eq!(out, want);
    assert!(out.succeeded());
    let traces = v.traces();
    assert_eq!(traces.len(), traces_before + 1, "the harness ran once");

    let turns = v.room_turns("P");
    let new_turns: Vec<&Value> = turns
        .iter()
        .filter(|t| !before_turns.contains(t["turn"].as_str().unwrap()))
        .collect();
    assert_eq!(new_turns.len(), 1, "one new turn: the opening, kept");
    assert_eq!(new_turns[0]["turn"], kept);
    assert_eq!(new_turns[0]["end"], "Complete");
    assert_eq!(new_turns[0]["row"]["author"], lead);
    assert_eq!(new_turns[0]["row"]["room"], req.room);
    let receipts = v.receipts();
    let mine = new_receipts_of(&receipts, &before_receipts, &lead);
    assert_eq!(
        count_verb(&mine, "talk.turn.post"),
        2,
        "the opening and the completion"
    );
    let posts = receipts
        .iter()
        .filter(|r| !before_receipts.contains(r["receipt"].as_str().unwrap()))
        .filter(|r| r["verb"] == "talk.turn.post" && r["outer"].is_null())
        .count();
    assert_eq!(posts, 2, "no other turn is written, by anyone");
    (traces.last().unwrap().clone(), kept)
}

/// The harness ran as the kit's lead, in `new`, with the clean environment.
fn assert_clean_run(v: &Vault, tr: &Value, new: &Path, session: &str) {
    assert_eq!(
        PathBuf::from(tr["cwd"].as_str().unwrap()),
        fs::canonicalize(new).unwrap()
    );
    assert_eq!(tr["home"], v.root.path().join("home").to_str().unwrap());
    assert_eq!(tr["path"], "/usr/local/bin:/usr/bin:/bin");
    assert_eq!(tr["as_dir"], v.root.path().join("lead-P").to_str().unwrap());
    assert_eq!(tr["door"], v.root.path().join("a.seat").to_str().unwrap());
    assert_eq!(tr["room"], v.lead_field("P", "room"));
    assert_eq!(tr["place"], v.lead_field("P", "place"));
    assert_eq!(tr["session"], session);
    assert!(tr["table"].is_null());
    let env_keys: BTreeSet<&str> = tr["env_keys"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    for parent_only in [
        "CLAUDE_CONFIG_DIR",
        "XDG_CONFIG_HOME",
        "CARRIER_SECRET_TOKEN",
        "ONEIRON_TABLE",
    ] {
        assert!(!env_keys.contains(parent_only), "leaked {parent_only}");
    }
    assert_eq!(tr["kit_exists"], true);
    assert_eq!(tr["mcp_exists"], true);
    assert_eq!(
        tr["mcp_actor"],
        v.lead_field("P", "person"),
        "the kit's MCP server speaks as the lead"
    );
}

#[test]
fn fresh_kit_sees_the_preceding_turn() {
    let _one = one_at_a_time();
    let v = Vault::new();
    let _env = v.parent_env();
    let room = v.lead_field("P", "room");
    let lead = v.lead_field("P", "person");
    // The installed kit names no model (its caller named none): the entry's stands.
    let warm = v.root.path().join("NEW");
    assert_eq!(v.kit_model(&warm), "unknown");
    let entry = ["--model", ENTRY_MODEL];

    // The preceding turn: an ordinary resumed turn in the warm NEW; the old resume call stands.
    let warm_answer = "warm turn done: the ledger note is written; nonce-warm-6b1d";
    v.set_answer("nonce-warm-6b1d", warm_answer);
    let warm_task = "first task: write the ledger note";
    let warm_req = v.turn_in(&warm, "warm-session-01", "claude-resume-warm-01", warm_task);
    let warm_out = turn::run_turn(&warm_req, &mut || true);
    assert!(warm_out.succeeded(), "the ordinary turn: {warm_out:?}");
    let pinned = warm_out.kept_turn.clone().unwrap();
    assert_eq!(pinned.len(), 66, "a kept turn is named by its full id");
    let warm_trace = v.traces().pop().unwrap();
    assert_eq!(
        warm_trace["argv"],
        json!(["-p", "--resume", "claude-resume-warm-01"])
    );

    // Warm data stays on the machine, and the room holds a newer turn than the pinned one.
    v.plant_session_store();
    let latest = "LATEST-ROOM-TEXT: the Owner's newest word, never a previous outcome";
    v.post(None, "P", latest, "Complete");

    // A fresh local kit: its own NEW with the installed kit, no transcript, no resume token.
    let fresh = v.fresh_new("NEW-fresh");
    let task = "second task: check the ledger note \"as written\"; touch PWNED && echo $(id)";
    // A long answer: the next fresh turn, which pins this one, is shown its outcome cut.
    let long_answer = format!(
        "見積りは確認済み: the ledger note checks out; nonce-fresh-2c9e. {}",
        "Every line of the ledger was read against the note, and each agrees. ".repeat(8)
    );
    v.set_answer("nonce-fresh-2c9e", &long_answer);
    let req = v.turn_in(&fresh, "fresh-session-01", "", task);
    let (tr, kept) = fresh_turn(&v, &req, &entry, Some((&pinned, REVISION)), ALLOWANCE);
    assert_eq!(
        tr["argv"],
        json!(["-p", "--model", ENTRY_MODEL]),
        "print mode and the entry, no resume"
    );
    assert_clean_run(&v, &tr, &fresh, "fresh-session-01");

    // What it read: the normal opening, then the outcome the pinned turn kept, labelled, then the literal task.
    let turns = v.room_turns("P");
    let outcome = kept_outcome(turn_of(&turns, &pinned));
    assert!(outcome.contains(warm_answer));
    assert!(
        !outcome.contains(warm_task),
        "its opening is not its outcome"
    );
    let stdin = tr["stdin"].as_str().unwrap();
    let label = format!("{PREVIOUS}: turn {pinned}, tree {REVISION}\n");
    let block = block_of(stdin, &label, task);
    assert_eq!(
        block,
        format!("{label}{outcome}\n\n"),
        "the outcome whole, as kept"
    );
    assert!(2 + block.len() <= ALLOWANCE);
    let at = stdin.find(&label).unwrap();
    assert!(
        stdin.find(CHARTER_SENTINEL).is_some_and(|c| c < at),
        "the opening comes first"
    );
    assert!(
        stdin.find(HANDOVER_SENTINEL).is_some_and(|h| h < at),
        "the opening comes first"
    );
    assert_eq!(stdin.matches(&label).count(), 1);
    assert_eq!(stdin.matches(task).count(), 1, "the task once, as data");
    // No unit twice: this first start of the session carries the pinned turn into the opening, whose line of it
    // names it without its text; the block shows that text, once.
    assert_eq!(stdin.matches(warm_answer).count(), 1, "the outcome once");
    let own = format!("- turn {pinned} in room {room}, kept by {lead} at ");
    let lines: Vec<&str> = stdin[..at]
        .lines()
        .filter(|l| l.starts_with(&own))
        .collect();
    assert_eq!(lines.len(), 1, "the opening's line of the pinned turn");
    assert!(
        lines[0].ends_with(&format!(", before this session: {SHOWN_BELOW}")),
        "{}",
        lines[0]
    );
    assert!(!block.contains(latest), "never the room's latest text");
    assert!(
        !stdin.contains(WARM_BAIT),
        "warm data is not a warm conversation"
    );
    assert!(!fresh.join("PWNED").exists() && !v.root.path().join("PWNED").exists());
    assert!(whole_text(turn_of(&v.room_turns("P"), &kept)).contains("nonce-fresh-2c9e"));

    // Cut to fit: the next fresh turn pins the turn just kept, in an allowance that ends one byte inside a
    // character of its outcome.
    let outcome = kept_outcome(turn_of(&v.room_turns("P"), &kept));
    let read = json!({"room": room, "turn": kept});
    let recovery = format!("the rest: talk.read.turn {read} (tree {REVISION})");
    let jp = outcome.find('見').unwrap();
    let longest_head = format!(
        "{PREVIOUS}, cut to its first {n} of {n} bytes:",
        n = outcome.len()
    );
    let small = 4 + longest_head.len() + 1 + (jp + 1) + 1 + recovery.len();
    assert!(small < outcome.len(), "an outcome too long to show whole");
    let next = v.fresh_new("NEW-fresh-2");
    let next_task = "third task: read on where the last turn stopped";
    v.set_answer("nonce-next-7f30", "third turn done; nonce-next-7f30");
    let next_req = v.turn_in(&next, "fresh-session-02", "", next_task);
    let (tr, _) = fresh_turn(&v, &next_req, &entry, Some((&kept, REVISION)), small);
    assert_eq!(tr["argv"], json!(["-p", "--model", ENTRY_MODEL]));
    let stdin = tr["stdin"].as_str().unwrap();
    let label = format!("{PREVIOUS}, cut to its first ");
    let block = block_of(stdin, &label, next_task);
    assert!(2 + block.len() <= small, "the block within its allowance");
    let (head, rest) = block.split_once('\n').unwrap();
    let said = format!("{label}{jp} of {} bytes:", outcome.len());
    assert_eq!(
        head, said,
        "cut between characters, never inside one, and said so"
    );
    let shown = format!("{}\n{recovery}\n\n", &outcome[..jp]);
    assert_eq!(
        rest, shown,
        "the outcome's first bytes, then the pinned recovery read"
    );
    assert!(
        !stdin.contains("見積りは確認済み"),
        "what the cut left out is not shown by the opening either"
    );
    let own = format!("- turn {kept} in room {room}, kept by {lead} at ");
    assert!(
        stdin
            .lines()
            .filter(|l| l.starts_with(&own))
            .all(|l| l.ends_with(SHOWN_BELOW))
    );

    // A first turn pins none, and shows none: no invented predecessor, never the room's latest text. Its kit names
    // its harness's model, and the entry names the same.
    let first = v.fresh_new("NEW-first");
    v.set_kit_model(&first, KIT_MODEL);
    let first_task = "a task of a fresh seat with no predecessor";
    v.set_answer("nonce-first-0a11", "first turn done; nonce-first-0a11");
    let first_req = v.turn_in(&first, "fresh-session-03", "", first_task);
    let (tr, _) = fresh_turn(&v, &first_req, &["--model", KIT_MODEL], None, ALLOWANCE);
    assert_eq!(tr["argv"], json!(["-p", "--model", KIT_MODEL]));
    assert_clean_run(&v, &tr, &first, "fresh-session-03");
    let stdin = tr["stdin"].as_str().unwrap();
    assert!(!stdin.contains(PREVIOUS), "no previous outcome is invented");
    assert!(stdin.ends_with(&format!("\n\n{first_task}")));

    // The ordinary resumed turn still runs as it did.
    v.set_answer("nonce-warm-again-5e", "warm again; nonce-warm-again-5e");
    let again = v.turn_in(
        &warm,
        "warm-session-02",
        "claude-resume-warm-01",
        "fourth task: resume as before",
    );
    assert!(turn::run_turn(&again, &mut || true).succeeded());
    assert_eq!(
        v.traces().pop().unwrap()["argv"],
        json!(["-p", "--resume", "claude-resume-warm-01"])
    );
    let trace_raw = fs::read_to_string(&v.trace_path).unwrap();
    assert!(!trace_raw.contains(SECRET_BAIT), "a parent's secret leaked");
}

#[test]
fn no_release_on_invisible_outcome() {
    let _one = one_at_a_time();
    let v = Vault::new();
    let _env = v.parent_env();
    let lead = v.lead_field("P", "person");
    let entry = ["--model", ENTRY_MODEL];

    // A kept lead turn to pin; then turns that are no preceding outcome of this lead in this room.
    v.set_answer("nonce-kept-3d2c", "kept turn done; nonce-kept-3d2c");
    let warm = v.root.path().join("NEW");
    let warm_req = v.turn_in(
        &warm,
        "warm-session-01",
        "claude-resume-warm-01",
        "write the ledger note",
    );
    let warm_out = turn::run_turn(&warm_req, &mut || true);
    assert!(warm_out.succeeded(), "the ordinary turn: {warm_out:?}");
    let pinned = warm_out.kept_turn.unwrap();
    let lead_q = v.root.path().join("lead-Q");
    let foreign = v.post(
        Some(&lead_q),
        "Q",
        "a Complete turn of another company's room",
        "Complete",
    );
    let owners = v.post(
        None,
        "P",
        "a Complete turn the Owner wrote in this room",
        "Complete",
    );
    let lead_p = v.root.path().join("lead-P");
    let open = v.post(
        Some(&lead_p),
        "P",
        "a turn the lead left open",
        "Incomplete",
    );
    let missing = format!("01{}", "5a".repeat(32));
    let upper = pinned.to_uppercase();
    let pinned_before = turn_of(&v.room_turns("P"), &pinned).clone();

    let fresh = v.fresh_new("NEW-fresh");
    // A kit that names its harness's model, which the entry does not.
    let named = v.fresh_new("NEW-named");
    v.set_kit_model(&named, KIT_MODEL);
    let no_model = ["--verbose"];
    let resumes = ["--model", ENTRY_MODEL, "--resume", "claude-resume-warm-01"];
    let continues = ["--continue", "--model", ENTRY_MODEL];
    let prints = ["--print", "--model", ENTRY_MODEL];
    let unread = "predecessor_unread";
    let unverified = "predecessor_unverified";
    let cases: Vec<(&str, &[&str], Option<(&str, &str)>, usize, &str)> = vec![
        (
            "no such turn",
            &entry[..],
            Some((&missing, REVISION)),
            ALLOWANCE,
            unread,
        ),
        (
            "a turn of another room",
            &entry[..],
            Some((&foreign, REVISION)),
            ALLOWANCE,
            unread,
        ),
        (
            "another's turn",
            &entry[..],
            Some((&owners, REVISION)),
            ALLOWANCE,
            unverified,
        ),
        (
            "a turn left open",
            &entry[..],
            Some((&open, REVISION)),
            ALLOWANCE,
            unverified,
        ),
        (
            "kept at another tree",
            &entry[..],
            Some((&pinned, OTHER_REVISION)),
            ALLOWANCE,
            "predecessor_lag",
        ),
        (
            "not even its reference fits",
            &entry[..],
            Some((&pinned, REVISION)),
            200,
            "predecessor_unfit",
        ),
        (
            "no allowance",
            &entry[..],
            Some((&pinned, REVISION)),
            0,
            "predecessor_unfit",
        ),
        (
            "a short id",
            &entry[..],
            Some((&pinned[..12], REVISION)),
            ALLOWANCE,
            "invalid_predecessor",
        ),
        (
            "an id not in Engine hex",
            &entry[..],
            Some((&upper, REVISION)),
            ALLOWANCE,
            "invalid_predecessor",
        ),
        (
            "no model",
            &no_model[..],
            Some((&pinned, REVISION)),
            ALLOWANCE,
            "invalid_entry",
        ),
        (
            "a resume",
            &resumes[..],
            Some((&pinned, REVISION)),
            ALLOWANCE,
            "invalid_entry",
        ),
        (
            "a continue",
            &continues[..],
            None,
            ALLOWANCE,
            "invalid_entry",
        ),
        (
            "a second print switch",
            &prints[..],
            None,
            ALLOWANCE,
            "invalid_entry",
        ),
        (
            "no checkout revision to hold the pin to",
            &entry[..],
            Some((&pinned, REVISION)),
            ALLOWANCE,
            "invalid_revision",
        ),
        (
            "a model the kit does not name",
            &entry[..],
            Some((&pinned, REVISION)),
            ALLOWANCE,
            "entry_model_mismatch",
        ),
    ];
    for (n, (why, entry, pin, allowance, want)) in cases.into_iter().enumerate() {
        v.set_answer("nonce-never-9b", "never released; nonce-never-9b");
        let new = if want == "entry_model_mismatch" {
            &named
        } else {
            &fresh
        };
        let req = v.turn_in(
            new,
            &format!("refused-session-{n:02}"),
            "",
            "a task that must not run",
        );
        let checkout = if want == "invalid_revision" {
            ""
        } else {
            REVISION
        };
        let before_receipts = ids(&v.receipts(), "receipt");
        let before_turns = ids(&v.room_turns("P"), "turn");
        let traces_before = v.traces().len();
        let mut asked = false;
        let out = turn::run_fresh(&req, entry, checkout, pin, allowance, &mut || {
            asked = true;
            true
        });
        assert!(!asked, "{why}: no go-ahead is asked");
        let failure = out.failure.clone().unwrap_or_default();
        assert!(!failure.is_empty(), "{why}: the reason is kept");
        assert_eq!(failure, want, "{why}");
        assert_eq!(
            (out.code, out.signal, out.kept_turn.clone()),
            (None, None, None),
            "{why}"
        );
        assert!(!out.succeeded());
        assert_eq!(
            v.traces().len(),
            traces_before,
            "{why}: no harness is released"
        );
        assert_eq!(
            ids(&v.room_turns("P"), "turn"),
            before_turns,
            "{why}: no turn is written"
        );
        let receipts = v.receipts();
        let mine = new_receipts_of(&receipts, &before_receipts, &lead);
        assert_eq!(
            count_verb(&mine, "talk.turn.post"),
            0,
            "{why}: nothing is posted"
        );
        let reads = count_verb(&mine, "talk.read.turn");
        let read_first = matches!(
            want,
            "predecessor_unread" | "predecessor_unverified" | "predecessor_unfit"
        );
        assert_eq!(
            reads,
            usize::from(read_first),
            "{why}: the pin is read once by id, as the lead, or not at all"
        );
    }

    // The pinned turn reads as it did: nothing unseen was marked or changed.
    assert_eq!(turn_of(&v.room_turns("P"), &pinned), &pinned_before);
    let trace_raw = fs::read_to_string(&v.trace_path).unwrap();
    assert!(!trace_raw.contains("nonce-never-9b"));
}

#[test]
fn access_revoked_during_allow_exec_fails_closed_before_spawn() {
    let _one = one_at_a_time();
    let v = Vault::new();
    let _env = v.parent_env();
    let warm = v.root.path().join("NEW");
    let entry = ["--model", ENTRY_MODEL];

    let warm_answer = "pinned secret outcome; nonce-revoke-base-4a1e";
    v.set_answer("nonce-revoke-base-4a1e", warm_answer);
    let warm_req = v.turn_in(
        &warm,
        "warm-session-revoke-01",
        "claude-resume-warm-01",
        "write the base turn",
    );
    let warm_out = turn::run_turn(&warm_req, &mut || true);
    assert!(warm_out.succeeded(), "base turn: {warm_out:?}");
    let pinned = warm_out.kept_turn.unwrap();

    let fresh = v.fresh_new("NEW-fresh-revoke");
    v.set_answer("nonce-revoked-01", "must never spawn; nonce-revoked-01");
    let req = v.turn_in(
        &fresh,
        "fresh-session-revoke-01",
        "",
        "task that must not see a revoked pin",
    );
    let traces_before = v.traces().len();
    let before_turns = ids(&v.room_turns("P"), "turn");
    let mut asked = 0usize;
    let mut opened_id = None;
    let out = turn::run_fresh(
        &req,
        &entry,
        REVISION,
        Some((&pinned, REVISION)),
        ALLOWANCE,
        &mut || {
            asked += 1;
            assert_eq!(v.traces().len(), traces_before);
            let openings: Vec<Value> = openings_of(&v.room_turns("P"), &req.session)
                .into_iter()
                .filter(|t| !before_turns.contains(t["turn"].as_str().unwrap()))
                .collect();
            assert_eq!(openings.len(), 1, "one Incomplete opening at allow_exec");
            assert_eq!(openings[0]["end"], "Incomplete");
            opened_id = openings[0]["turn"].as_str().map(str::to_string);
            v.revoke_lead_access("P");
            let read_args = json!({"room": req.room, "turn": pinned}).to_string();
            let check = v.seat_call(
                &v.root.path().join("lead-P"),
                "talk.read.turn",
                &req.place,
                &read_args,
            );
            assert_ne!(
                check["answer"], "done",
                "lead read of pinned turn must be refused after revocation"
            );
            true
        },
    );

    assert_eq!(asked, 1, "allow_exec ran once");
    assert!(!out.succeeded(), "must fail closed after revocation");
    assert_eq!(out.kept_turn, None, "no kept turn id");
    assert_eq!(out.code, None);
    assert_eq!(out.signal, None);
    assert_eq!(out.failure.as_deref(), Some("predecessor_unread"));
    assert_eq!(
        v.traces().len(),
        traces_before,
        "harness must never be spawned after access revocation"
    );

    let opened_id = opened_id.unwrap();
    let turns = v.room_turns("P");
    let new_turns: Vec<&Value> = turns
        .iter()
        .filter(|t| !before_turns.contains(t["turn"].as_str().unwrap()))
        .collect();
    assert_eq!(
        new_turns.len(),
        1,
        "no new turn created beyond the pre-release opening"
    );
    assert_eq!(new_turns[0]["turn"].as_str(), Some(opened_id.as_str()));
    assert_eq!(new_turns[0]["end"], "Incomplete");
    assert!(!whole_text(new_turns[0]).contains("nonce-revoked-01"));
    let trace_raw = fs::read_to_string(&v.trace_path).unwrap_or_default();
    assert!(!trace_raw.contains("nonce-revoked-01"));
}

#[test]
fn kept_outcome_preserves_answer_parts_starting_with_opening_prefix() {
    let _one = one_at_a_time();
    let v = Vault::new();
    let _env = v.parent_env();
    let warm = v.root.path().join("NEW");
    let entry = ["--model", ENTRY_MODEL];

    let matching_part = format!("{OPENED} is the line I fixed");
    let second_part = "Tests passed.";
    let multi_pinned = v.open_and_complete_with_parts(
        &warm,
        "open-prefix-multi-01",
        "fix the opening line handling",
        &[&matching_part, second_part],
    );

    let fresh_multi = v.fresh_new("NEW-fresh-prefix-multi");
    let task_multi = "verify multi-part answer starting with opening prefix";
    v.set_answer("nonce-prefix-multi-11", "multi-part verified");
    let req_multi = v.turn_in(&fresh_multi, "fresh-prefix-multi-01", "", task_multi);
    let (tr_multi, _) = fresh_turn(
        &v,
        &req_multi,
        &entry,
        Some((&multi_pinned, REVISION)),
        ALLOWANCE,
    );
    let stdin_multi = tr_multi["stdin"].as_str().unwrap();
    let label_multi = format!("{PREVIOUS}: turn {multi_pinned}, tree {REVISION}\n");
    let block_multi = block_of(stdin_multi, &label_multi, task_multi);
    let expected_multi = format!("{matching_part}{second_part}");
    assert_eq!(
        block_multi,
        format!("{label_multi}{expected_multi}\n\n"),
        "both answer parts must survive verbatim in order"
    );

    let single_pinned = v.open_and_complete_with_parts(
        &warm,
        "open-prefix-single-01",
        "answer only with the matching prefix line",
        &[&matching_part],
    );
    let fresh_single = v.fresh_new("NEW-fresh-prefix-single");
    let task_single = "verify single-part answer starting with opening prefix";
    v.set_answer("nonce-prefix-single-22", "single-part verified");
    let req_single = v.turn_in(&fresh_single, "fresh-prefix-single-01", "", task_single);
    let (tr_single, _) = fresh_turn(
        &v,
        &req_single,
        &entry,
        Some((&single_pinned, REVISION)),
        ALLOWANCE,
    );
    let stdin_single = tr_single["stdin"].as_str().unwrap();
    let label_single = format!("{PREVIOUS}: turn {single_pinned}, tree {REVISION}\n");
    let block_single = block_of(stdin_single, &label_single, task_single);
    assert_eq!(
        block_single,
        format!("{label_single}{matching_part}\n\n"),
        "single matching answer part must be accepted and preserved verbatim"
    );
}

#[test]
fn exact_allowance_cut_uses_emitted_shown_length() {
    let _one = one_at_a_time();
    let v = Vault::new();
    let _env = v.parent_env();
    let warm = v.root.path().join("NEW");
    let room = v.lead_field("P", "room");
    let entry = ["--model", ENTRY_MODEL];

    let outcome_text = format!("A{}", "x".repeat(999));
    assert_eq!(outcome_text.len(), 1000);
    let pinned = v.open_and_complete_with_parts(
        &warm,
        "open-exact-cut-01",
        "produce a 1000-byte ASCII outcome",
        &[&outcome_text],
    );
    assert_eq!(room.len(), 66);
    assert_eq!(pinned.len(), 66);
    assert_eq!(
        kept_outcome(turn_of(&v.room_turns("P"), &pinned)),
        outcome_text
    );

    let read = json!({"room": room, "turn": pinned});
    let recovery = format!("the rest: talk.read.turn {read} (tree {REVISION})");
    assert_eq!(recovery.len(), 199);

    let check_cut = |name: &str, session: &str, allowance: usize, want_shown: usize| {
        let fresh = v.fresh_new(name);
        let task = format!("check exact cut allowance {allowance}");
        v.set_answer(session, &format!("done {session}"));
        let req = v.turn_in(&fresh, session, "", &task);
        let (tr, _) = fresh_turn(&v, &req, &entry, Some((&pinned, REVISION)), allowance);
        let stdin = tr["stdin"].as_str().unwrap();
        let label = format!("{PREVIOUS}, cut to its first ");
        let block = block_of(stdin, &label, &task);
        assert!(
            2 + block.len() <= allowance,
            "allowance {allowance} exceeded"
        );
        let (head, rest) = block.split_once('\n').unwrap();
        assert_eq!(head, format!("{label}{want_shown} of 1000 bytes:"));
        assert_eq!(
            rest,
            format!("{}\n{recovery}\n\n", &outcome_text[..want_shown])
        );
    };

    // Exact 266-byte allowance: 60 label + 1 data + 199 recovery + 2 newlines + 4 breaks = 266.
    check_cut("NEW-cut-266", "fresh-cut-266", 266, 1);
    // Exact 265-byte allowance: 0-byte cut + recovery read still fits.
    check_cut("NEW-cut-265", "fresh-cut-265", 265, 0);
    // Digit transition 99 -> 100: 99 bytes fits in 365 (and 366), 100 bytes needs 367.
    check_cut("NEW-cut-365", "fresh-cut-365", 365, 99);
    check_cut("NEW-cut-366", "fresh-cut-366", 366, 99);
    check_cut("NEW-cut-367", "fresh-cut-367", 367, 100);

    // 264 bytes is 1 byte short of even a 0-byte cut: must fail closed before allow_exec.
    let fresh_too_small = v.fresh_new("NEW-cut-264");
    let req_small = v.turn_in(&fresh_too_small, "fresh-cut-264", "", "too small");
    let traces_before = v.traces().len();
    let mut asked = false;
    let out = turn::run_fresh(
        &req_small,
        &entry,
        REVISION,
        Some((&pinned, REVISION)),
        264,
        &mut || {
            asked = true;
            true
        },
    );
    assert!(!asked);
    assert!(!out.succeeded());
    assert_eq!(out.kept_turn, None);
    assert_eq!(out.failure.as_deref(), Some("predecessor_unfit"));
    assert_eq!(v.traces().len(), traces_before);
}

#[test]
fn early_stdin_close_on_oversized_prompt_fails_turn() {
    let _one = one_at_a_time();
    let v = Vault::new();
    let _env = v.parent_env();
    let warm = v.root.path().join("NEW");
    let entry = ["--model", ENTRY_MODEL];

    // Build a pinned outcome well above Linux's 64 KiB pipe buffer using two 80 KiB posts.
    let before = ids(&v.room_turns("P"), "turn");
    let open_req = v.turn_in(
        &warm,
        "open-oversized-01",
        "claude-resume-open",
        "build oversized predecessor",
    );
    let open_out = turn::run_turn(&open_req, &mut || false);
    assert_eq!(open_out.failure.as_deref(), Some("exec_denied"));
    let openings: Vec<Value> = openings_of(&v.room_turns("P"), "open-oversized-01")
        .into_iter()
        .filter(|t| !before.contains(t["turn"].as_str().unwrap()))
        .collect();
    assert_eq!(openings.len(), 1);
    let pinned = openings[0]["turn"].as_str().unwrap().to_string();
    let chunk = "B".repeat(80 * 1024);
    v.continue_turn_as_lead("P", &pinned, &[&chunk], "Incomplete");
    v.continue_turn_as_lead("P", &pinned, &[&chunk], "Complete");
    assert_eq!(
        kept_outcome(turn_of(&v.room_turns("P"), &pinned)).len(),
        160 * 1024
    );

    let marker = v.root.path().join("early-close-marker.json");
    let fake_answer = "normal answer after closing stdin early; nonce-early-close-1a2b";
    let early_harness = v.write_early_close_harness(&marker, fake_answer);
    let fresh = v.fresh_new("NEW-fresh-early-close");
    let mut req = v.turn_in(
        &fresh,
        "fresh-early-close-01",
        "",
        "literal task that must be delivered on stdin",
    );
    req.harness = early_harness;

    let before_turns = ids(&v.room_turns("P"), "turn");
    let out = turn::run_fresh(
        &req,
        &entry,
        REVISION,
        Some((&pinned, REVISION)),
        256 * 1024,
        &mut || true,
    );

    let ran: Value = serde_json::from_str(&fs::read_to_string(&marker).unwrap()).unwrap();
    assert_eq!(
        ran["read_bytes"], 64,
        "harness ran and read only the prefix"
    );
    assert!(!out.succeeded(), "broken pipe on stdin must fail the turn");
    assert_eq!(out.kept_turn, None);
    assert_eq!(out.failure.as_deref(), Some("harness_stdin_failed"));

    let turns = v.room_turns("P");
    let new_turns: Vec<&Value> = turns
        .iter()
        .filter(|t| !before_turns.contains(t["turn"].as_str().unwrap()))
        .collect();
    assert_eq!(new_turns.len(), 1);
    assert_eq!(new_turns[0]["end"], "Incomplete");
    let text = whole_text(new_turns[0]);
    assert!(
        text.contains("the end of this turn is not kept: "),
        "opened turn must be marked unread: {text}"
    );
    assert!(
        !text.contains("nonce-early-close-1a2b"),
        "answer from truncated-stdin run must not be kept"
    );
}
