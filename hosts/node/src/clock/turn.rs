//! One local resident Claude Code turn driven strictly by its installed kit: resumed ([`run_turn`]), or opened
//! without local history ([`run_fresh`]).

// The tests include this file by path, and a file so included looks its modules up beside it: the fresh branch is
// declared by its own path. A test that includes this file and drives resumed turns alone leaves it unused.
#[allow(dead_code)]
#[path = "turn/fresh.rs"]
mod fresh;

#[allow(unused_imports)]
pub(crate) use fresh::run_fresh;

use core_rows::scope::Place;
use host_door_client::{OwnKey, ask, call_as};
use host_node::clock::{HarnessHold, HarnessProtocol};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::thread;

const OPENED: &str = "turn started with the vault's recall";
const SESSION_PREFIX: &str = "session: ";
const ASKED_PREFIX: &str = "asked: ";
const DONE_PREFIX: &str = "done and said: ";
const WROTE_PREFIX: &str = "\nwrote: ";
const SEAT_END_PREFIX: &str = "\nseat end: ";
const EXCHANGE_HEADER: &str = "[oneiron.exchange/1]\n";
const UNREAD_PREFIX: &str = "the end of this turn is not kept: ";
const CUT_PREFIX: &str = "this turn was cut by the next ask of its session";
const DIED_PREFIX: &str = "the harness of this turn ended without an answer: ";
const DOOR_SESSION: &str = "door-start-";
const HOOK_SESSION: &str = "hook-start-";
const NOT_OWNERS_SIDE: &str = "host.door_not_the_owners_side";
const TRANSCRIPT_UNREAD: &str = "hook.transcript_unread";
const NOT_KEPT_WHOLE: &str = "hook.turn_not_kept_whole";
const SAFE_PATH: &str = "/usr/local/bin:/usr/bin:/bin";
const MAX_MCP_BYTES: u64 = 64 * 1024;
const MAX_HOOK_BYTES: usize = 16 * 1024 * 1024;
const MAX_TRANSCRIPT_BYTES: usize = 16 * 1024 * 1024;
pub(super) const MAX_ROOM_PAGES: usize = 64;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Turn {
    pub(crate) program: PathBuf,
    pub(crate) harness: PathBuf,
    pub(crate) new: PathBuf,
    pub(crate) seats: PathBuf,
    pub(crate) lead_key: PathBuf,
    pub(crate) place: String,
    pub(crate) room: String,
    #[serde(default)]
    pub(crate) thread: Option<String>,
    #[serde(default)]
    pub(crate) answers: Option<String>,
    pub(crate) lead: String,
    pub(crate) resume: String,
    pub(crate) session: String,
    pub(crate) task: String,
    pub(crate) table: Option<String>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct TurnLaunch {
    #[serde(default)]
    pub(crate) model: Option<String>,
    #[serde(default)]
    pub(crate) opening_lines: Vec<String>,
    #[serde(default)]
    pub(crate) harness_protocol: HarnessProtocol,
    #[serde(default)]
    pub(crate) harness_hold: HarnessHold,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Outcome {
    pub(crate) code: Option<i32>,
    pub(crate) signal: Option<i32>,
    pub(crate) kept_turn: Option<String>,
    pub(crate) failure: Option<String>,
}

impl Outcome {
    pub(crate) fn succeeded(&self) -> bool {
        self.code == Some(0)
            && self.signal.is_none()
            && self.kept_turn.is_some()
            && self.failure.is_none()
    }

    fn failed(category: &'static str) -> Self {
        Self {
            code: None,
            signal: None,
            kept_turn: None,
            failure: Some(category.to_string()),
        }
    }

    fn with_status(code: Option<i32>, signal: Option<i32>, category: &'static str) -> Self {
        Self {
            code,
            signal,
            kept_turn: None,
            failure: Some(category.to_string()),
        }
    }
}

#[derive(Default)]
struct KitEnv {
    reply_budget: Option<String>,
    /// How the kit's replies and starts show the vault's ids; none: the model's short ones.
    reply_view: Option<String>,
    harness: Option<String>,
    model: Option<String>,
}

struct Validated {
    program_canon: PathBuf,
    harness_canon: PathBuf,
    new_canon: PathBuf,
    seats_canon: PathBuf,
    lead_key: OwnKey,
    place_value: Value,
    home: OsString,
    kit_env: KitEnv,
    harness_hold: HarnessHold,
}

enum RoomSnapshot {
    /// Room pages run backwards until the head or a turn we already saw.
    Room {
        head: Option<String>,
        ids: BTreeSet<String>,
    },
    /// Thread pages run forwards from the last reply, or from the beginning.
    Thread { after: Option<String> },
}

struct Opening {
    turn_id: String,
    msg_count: usize,
    recall: String,
}

enum Transcript {
    Readable(String),
    Unread(&'static str),
}

struct HarnessRun {
    code: Option<i32>,
    signal: Option<i32>,
    transcript: Transcript,
}

struct Captured {
    status: ExitStatus,
    stdout: Vec<u8>,
    stdout_truncated: bool,
    stderr: Vec<u8>,
}

#[allow(dead_code)]
pub(crate) fn run_turn(t: &Turn, allow_exec: &mut dyn FnMut() -> bool) -> Outcome {
    run_turn_with(t, &TurnLaunch::default(), allow_exec)
}

#[allow(dead_code)]
pub(crate) fn run_turn_with(
    t: &Turn,
    launch: &TurnLaunch,
    allow_exec: &mut dyn FnMut() -> bool,
) -> Outcome {
    let valid = match validate_for(t, launch.harness_protocol, launch.harness_hold) {
        Ok(v) => v,
        Err(cat) => return Outcome::failed(cat),
    };
    if let Err(cat) = validate_launch(launch) {
        return Outcome::failed(cat);
    }
    let snapshot = match snapshot_room(t, &valid) {
        Ok(s) => s,
        Err(cat) => return Outcome::failed(cat),
    };
    let opening = match open_turn(t, &valid, &snapshot) {
        Ok(o) => o,
        Err(cat) => return Outcome::failed(cat),
    };
    if !allow_exec() {
        return Outcome::failed("exec_denied");
    }
    let ran = match run_harness_with(t, &valid, &opening, launch) {
        Ok(r) => r,
        Err(cat) => {
            let _ = record_unread(t, &valid, &opening, exec_failure_why(cat));
            return Outcome::failed(cat);
        }
    };
    finish_turn(t, &valid, &snapshot, &opening, ran)
}

fn validate_launch(launch: &TurnLaunch) -> Result<(), &'static str> {
    if let Some(model) = launch.model.as_deref()
        && (model.is_empty()
            || model.starts_with('-')
            || model.chars().any(|c| c.is_control() || c.is_whitespace()))
    {
        return Err("invalid_model");
    }
    if launch
        .opening_lines
        .iter()
        .any(|line| line.contains('\0') || line.contains('\n') || line.contains('\r'))
    {
        return Err("invalid_opening");
    }
    Ok(())
}

fn validate_for(
    t: &Turn,
    expected_harness: HarnessProtocol,
    harness_hold: HarnessHold,
) -> Result<Validated, &'static str> {
    validate_with_mode(t, expected_harness, harness_hold, |t| {
        validate_session_and_resume(&t.session, &t.resume)
    })
}

/// The checks of the kit and the turn, with `session` as the check of its session (and of what it resumes).
fn validate_with(
    t: &Turn,
    session: fn(&Turn) -> Result<(), &'static str>,
) -> Result<Validated, &'static str> {
    validate_with_mode(t, HarnessProtocol::ClaudeCode, HarnessHold::Boxed, session)
}

fn validate_with_mode(
    t: &Turn,
    expected_harness: HarnessProtocol,
    harness_hold: HarnessHold,
    session: fn(&Turn) -> Result<(), &'static str>,
) -> Result<Validated, &'static str> {
    let program_canon = validate_exec(&t.program, "invalid_program")?;
    let harness_canon = validate_exec(&t.harness, "invalid_harness")?;
    let new_canon = validate_dir(&t.new, "invalid_workspace")?;
    let seats_canon = validate_seats(&t.seats)?;
    let lead_key_canon = validate_dir(&t.lead_key, "invalid_lead_key")?;
    let lead_key = OwnKey::open(&lead_key_canon).map_err(|_| "invalid_lead_key")?;
    let (place, place_value) = validate_place(&t.place, "invalid_place")?;
    let table = validate_table(t.table.as_deref())?;
    validate_token(&t.room, "invalid_room")?;
    validate_token(&t.lead, "invalid_lead")?;
    session(t)?;
    validate_task(&t.task)?;
    let home = validate_home()?;
    let kit_env = validate_mcp(
        &t.new.join(".mcp.json"),
        &program_canon,
        &lead_key_canon,
        &seats_canon,
        place,
        &t.room,
        table,
        expected_harness,
    )?;
    Ok(Validated {
        program_canon,
        harness_canon,
        new_canon,
        seats_canon,
        lead_key,
        place_value,
        home,
        kit_env,
        harness_hold,
    })
}

fn validate_exec(path: &Path, err: &'static str) -> Result<PathBuf, &'static str> {
    if !path.is_absolute() {
        return Err(err);
    }
    let meta = fs::metadata(path).map_err(|_| err)?;
    if !meta.is_file() || (meta.permissions().mode() & 0o111 == 0) {
        return Err(err);
    }
    fs::canonicalize(path).map_err(|_| err)
}

fn validate_dir(path: &Path, err: &'static str) -> Result<PathBuf, &'static str> {
    if !path.is_absolute() {
        return Err(err);
    }
    let meta = fs::metadata(path).map_err(|_| err)?;
    if !meta.is_dir() {
        return Err(err);
    }
    fs::canonicalize(path).map_err(|_| err)
}

fn validate_seats(path: &Path) -> Result<PathBuf, &'static str> {
    if !path.is_absolute() {
        return Err("invalid_seats");
    }
    let meta = fs::metadata(path).map_err(|_| "invalid_seats")?;
    if !meta.file_type().is_socket() {
        return Err("invalid_seats");
    }
    let canon = fs::canonicalize(path).map_err(|_| "invalid_seats")?;
    let reply = ask(&canon, "call", &json!({})).map_err(|_| "invalid_seats")?;
    let word = reply.pointer("/error/data/word").and_then(Value::as_str);
    if word != Some(NOT_OWNERS_SIDE) {
        return Err("invalid_seats");
    }
    Ok(canon)
}

fn validate_place(text: &str, err: &'static str) -> Result<(Place, Value), &'static str> {
    if text.trim().is_empty() || text.contains('\0') {
        return Err(err);
    }
    let place: Place = serde_json::from_str(text).map_err(|_| err)?;
    let value: Value = serde_json::from_str(text).map_err(|_| err)?;
    Ok((place, value))
}

fn validate_table(table: Option<&str>) -> Result<Option<Place>, &'static str> {
    match table {
        None => Ok(None),
        Some(text) => validate_place(text, "invalid_table").map(|(place, _)| Some(place)),
    }
}

fn validate_token(text: &str, err: &'static str) -> Result<(), &'static str> {
    let bad = text.is_empty()
        || text.trim() != text
        || text.chars().any(|c| c.is_control() || c.is_whitespace());
    if bad { Err(err) } else { Ok(()) }
}

fn validate_session(session: &str) -> Result<(), &'static str> {
    validate_token(session, "invalid_session")?;
    if session.len() > 127 || session.starts_with(DOOR_SESSION) || session.starts_with(HOOK_SESSION)
    {
        return Err("invalid_session");
    }
    Ok(())
}

fn validate_session_and_resume(session: &str, resume: &str) -> Result<(), &'static str> {
    validate_session(session)?;
    validate_token(resume, "invalid_resume")?;
    if resume.starts_with('-') {
        return Err("invalid_resume");
    }
    if session == resume {
        return Err("invalid_session");
    }
    Ok(())
}

fn validate_task(task: &str) -> Result<(), &'static str> {
    if task.trim().is_empty() || task.contains('\0') {
        return Err("invalid_task");
    }
    Ok(())
}

fn validate_home() -> Result<OsString, &'static str> {
    let home = std::env::var_os("HOME").ok_or("invalid_home")?;
    let path = Path::new(&home);
    if home.is_empty() || !path.is_absolute() || !path.is_dir() {
        return Err("invalid_home");
    }
    Ok(home)
}

fn same_existing_path(candidate: &str, expected_canon: &Path) -> bool {
    let path = Path::new(candidate);
    path.is_absolute() && fs::canonicalize(path).is_ok_and(|canon| canon == expected_canon)
}

#[allow(dead_code)]
pub(super) fn preflight(program: &Path, harness: &Path, resume: &str) -> Result<(), &'static str> {
    validate_exec(program, "invalid_program")?;
    validate_exec(harness, "invalid_harness")?;
    validate_session_and_resume(&host_door_client::fresh_name(), resume)
}

#[allow(dead_code, clippy::too_many_arguments)]
pub(super) fn installed(
    path: &Path,
    program: &Path,
    key: &Path,
    seats: &Path,
    place: Place,
    room: &str,
    table: Option<&str>,
    expected_harness: HarnessProtocol,
) -> Result<(), &'static str> {
    let meta = fs::symlink_metadata(path).map_err(|_| "invalid_mcp_config")?;
    if !meta.file_type().is_file() || meta.len() > MAX_MCP_BYTES {
        return Err("invalid_mcp_config");
    }
    let text = fs::read_to_string(path).map_err(|_| "invalid_mcp_config")?;
    let root: Value = serde_json::from_str(&text).map_err(|_| "invalid_mcp_config")?;
    let server = mcp_oneiron_server(&root)?;
    validate_mcp_command_and_args(server, program, key)?;
    let expected_table = validate_table(table)?;
    let kit = validate_mcp_env(
        server,
        key,
        seats,
        place,
        room,
        expected_table,
        expected_harness,
    )?;
    if expected_table.is_some()
        && server
            .get("env")
            .and_then(Value::as_object)
            .and_then(|env| env.get("ONEIRON_TABLE"))
            .is_none()
    {
        return Err("invalid_mcp_config");
    }
    let expected_wire = expected_harness.wire_name();
    let ok = match expected_harness {
        HarnessProtocol::ClaudeCode => kit.harness.as_deref().is_none_or(|h| h == expected_wire),
        HarnessProtocol::Antigravity => kit.harness.as_deref() == Some(expected_wire),
    };
    ok.then_some(()).ok_or("invalid_harness")
}

#[allow(clippy::too_many_arguments)]
fn validate_mcp(
    path: &Path,
    program_canon: &Path,
    lead_key_canon: &Path,
    seats_canon: &Path,
    expected_place: Place,
    expected_room: &str,
    expected_table: Option<Place>,
    expected_harness: HarnessProtocol,
) -> Result<KitEnv, &'static str> {
    let meta = fs::symlink_metadata(path).map_err(|_| "invalid_mcp_config")?;
    if !meta.file_type().is_file() || meta.len() > MAX_MCP_BYTES {
        return Err("invalid_mcp_config");
    }
    let text = fs::read_to_string(path).map_err(|_| "invalid_mcp_config")?;
    let root: Value = serde_json::from_str(&text).map_err(|_| "invalid_mcp_config")?;
    let server = mcp_oneiron_server(&root)?;
    validate_mcp_command_and_args(server, program_canon, lead_key_canon)?;
    validate_mcp_env(
        server,
        lead_key_canon,
        seats_canon,
        expected_place,
        expected_room,
        expected_table,
        expected_harness,
    )
}

fn mcp_oneiron_server(root: &Value) -> Result<&serde_json::Map<String, Value>, &'static str> {
    let top = root.as_object().ok_or("invalid_mcp_config")?;
    if top.len() != 1 {
        return Err("invalid_mcp_config");
    }
    let servers = top
        .get("mcpServers")
        .and_then(Value::as_object)
        .ok_or("invalid_mcp_config")?;
    if servers.len() != 1 {
        return Err("invalid_mcp_config");
    }
    servers
        .get("oneiron")
        .and_then(Value::as_object)
        .ok_or("invalid_mcp_config")
}

fn validate_mcp_command_and_args(
    server: &serde_json::Map<String, Value>,
    program_canon: &Path,
    lead_key_canon: &Path,
) -> Result<(), &'static str> {
    for key in server.keys() {
        if !matches!(key.as_str(), "command" | "args" | "env" | "type") {
            return Err("invalid_mcp_config");
        }
    }
    if let Some(kind) = server.get("type")
        && kind.as_str() != Some("stdio")
    {
        return Err("invalid_mcp_config");
    }
    let command = server
        .get("command")
        .and_then(Value::as_str)
        .ok_or("invalid_mcp_config")?;
    if !same_existing_path(command, program_canon) {
        return Err("invalid_mcp_config");
    }
    let args = server
        .get("args")
        .and_then(Value::as_array)
        .ok_or("invalid_mcp_config")?;
    if args.len() != 3 {
        return Err("invalid_mcp_config");
    }
    let a0 = args[0].as_str().ok_or("invalid_mcp_config")?;
    let a1 = args[1].as_str().ok_or("invalid_mcp_config")?;
    let a2 = args[2].as_str().ok_or("invalid_mcp_config")?;
    if a0 != "--as" || a2 != "mcp" || !same_existing_path(a1, lead_key_canon) {
        return Err("invalid_mcp_config");
    }
    Ok(())
}

fn validate_mcp_required_env(
    env: &serde_json::Map<String, Value>,
    seats_canon: &Path,
    expected_place: Place,
    expected_room: &str,
) -> Result<(), &'static str> {
    let door = env
        .get("ONEIRON_DOOR")
        .and_then(Value::as_str)
        .ok_or("invalid_mcp_config")?;
    let place = env
        .get("ONEIRON_PLACE")
        .and_then(Value::as_str)
        .ok_or("invalid_mcp_config")?;
    let room = env
        .get("ONEIRON_ROOM")
        .and_then(Value::as_str)
        .ok_or("invalid_mcp_config")?;
    let parsed_place: Place = serde_json::from_str(place).map_err(|_| "invalid_mcp_config")?;
    if !same_existing_path(door, seats_canon)
        || parsed_place != expected_place
        || room != expected_room
    {
        return Err("invalid_mcp_config");
    }
    Ok(())
}

fn validate_mcp_optional_entry(
    key: &str,
    val: &str,
    lead_key_canon: &Path,
    expected_table: Option<Place>,
    expected_harness: HarnessProtocol,
    kit: &mut KitEnv,
) -> Result<(), &'static str> {
    match key {
        "ONEIRON_DOOR" | "ONEIRON_PLACE" | "ONEIRON_ROOM" => Ok(()),
        "ONEIRON_AS" => same_existing_path(val, lead_key_canon)
            .then_some(())
            .ok_or("invalid_mcp_config"),
        "ONEIRON_TABLE" => {
            let want = expected_table.ok_or("invalid_mcp_config")?;
            let parsed: Place = serde_json::from_str(val).map_err(|_| "invalid_mcp_config")?;
            (parsed == want).then_some(()).ok_or("invalid_mcp_config")
        }
        "ONEIRON_REPLY_BUDGET" => {
            let ok = !val.is_empty() && val.bytes().all(|b| b.is_ascii_digit());
            ok.then(|| kit.reply_budget = Some(val.to_string()))
                .ok_or("invalid_mcp_config")
        }
        // Any word: the start and the kit's server read one that names no view as none.
        "ONEIRON_REPLY_VIEW" => {
            let ok = !val.chars().any(char::is_control);
            ok.then(|| kit.reply_view = Some(val.to_string()))
                .ok_or("invalid_mcp_config")
        }
        "ONEIRON_HARNESS" => (val == expected_harness.wire_name())
            .then(|| kit.harness = Some(val.to_string()))
            .ok_or("invalid_mcp_config"),
        "ONEIRON_MODEL" => {
            let ok = !val.trim().is_empty() && !val.chars().any(char::is_control);
            ok.then(|| kit.model = Some(val.to_string()))
                .ok_or("invalid_mcp_config")
        }
        _ => Err("invalid_mcp_config"),
    }
}

fn validate_mcp_env(
    server: &serde_json::Map<String, Value>,
    lead_key_canon: &Path,
    seats_canon: &Path,
    expected_place: Place,
    expected_room: &str,
    expected_table: Option<Place>,
    expected_harness: HarnessProtocol,
) -> Result<KitEnv, &'static str> {
    let env = server
        .get("env")
        .and_then(Value::as_object)
        .ok_or("invalid_mcp_config")?;
    validate_mcp_required_env(env, seats_canon, expected_place, expected_room)?;
    let mut kit = KitEnv::default();
    for (key, raw) in env {
        let val = raw.as_str().ok_or("invalid_mcp_config")?;
        validate_mcp_optional_entry(
            key,
            val,
            lead_key_canon,
            expected_table,
            expected_harness,
            &mut kit,
        )?;
    }
    if expected_harness != HarnessProtocol::ClaudeCode && kit.harness.is_none() {
        return Err("invalid_mcp_config");
    }
    Ok(kit)
}

fn call_as_lead(
    t: &Turn,
    v: &Validated,
    verb: &str,
    args: Value,
    err: &'static str,
) -> Result<Value, &'static str> {
    let params = json!({
        "verb": verb,
        "place": v.place_value,
        "args": args,
    });
    let mut result = result_as_lead(t, v, &params, err)?;
    result.get_mut("output").map(Value::take).ok_or(err)
}

/// The result of the call `params` tells, done and answered to the lead.
fn result_as_lead(
    t: &Turn,
    v: &Validated,
    params: &Value,
    err: &'static str,
) -> Result<Value, &'static str> {
    let (mut reply, _) =
        call_as(&v.seats_canon, &v.lead_key, &params.to_string()).map_err(|_| err)?;
    if reply.get("error").is_some() {
        return Err(err);
    }
    let result = reply.get_mut("result").map(Value::take).ok_or(err)?;
    if result.get("answer").and_then(Value::as_str) != Some("done") {
        return Err(err);
    }
    let actor_kind = result
        .pointer("/receipt/actor/kind")
        .and_then(Value::as_str);
    let actor_id = result.pointer("/receipt/actor/id").and_then(Value::as_str);
    if actor_kind != Some("Person") || actor_id != Some(t.lead.as_str()) {
        return Err(err);
    }
    Ok(result)
}

pub(super) fn page_query(t: &Turn, after: &Value, rows: usize) -> (&'static str, Value) {
    match &t.thread {
        Some(thread) => (
            "talk.read.thread",
            json!({"room": t.room, "thread": thread, "after": after, "rows": rows}),
        ),
        None => (
            "talk.read.room",
            json!({"room": t.room, "after": after, "rows": rows, "order": "NewestFirst"}),
        ),
    }
}

fn read_room_page(
    t: &Turn,
    v: &Validated,
    after: &Value,
    rows: usize,
    err: &'static str,
) -> Result<Value, &'static str> {
    let (verb, args) = page_query(t, after, rows);
    call_as_lead(t, v, verb, args, err)
}

fn read_turn(
    t: &Turn,
    v: &Validated,
    turn_id: &str,
    err: &'static str,
) -> Result<Value, &'static str> {
    let out = call_as_lead(
        t,
        v,
        "talk.read.turn",
        json!({
            "room": t.room,
            "turn": turn_id,
        }),
        err,
    )?;
    out.get("turn")
        .filter(|turn| turn.is_object())
        .cloned()
        .ok_or(err)
}

fn snapshot_room(t: &Turn, v: &Validated) -> Result<RoomSnapshot, &'static str> {
    let mut after = Value::Null;
    for _ in 0..MAX_ROOM_PAGES {
        let page = read_room_page(t, v, &after, 64, "room_unreadable")?;
        let turns = page["turns"].as_array().ok_or("room_unreadable")?;
        if turns.iter().any(|turn| is_open_session_turn(turn, t)) {
            return Err("session_already_open");
        }
        if t.thread.is_none() {
            return Ok(RoomSnapshot::Room {
                head: page["head"].as_str().map(str::to_owned),
                ids: turns
                    .iter()
                    .filter_map(|turn| turn["turn"].as_str().map(str::to_owned))
                    .collect(),
            });
        }
        // Thread pages are oldest first. Their last id, not a room head, is the
        // exclusive cursor for both reads back, even when there is just one page.
        let next = &page["next_after"];
        if next.is_null() {
            let last = turns
                .last()
                .map(|turn| turn["turn"].as_str().ok_or("room_unreadable"))
                .transpose()?;
            return Ok(RoomSnapshot::Thread {
                after: last.map(str::to_owned),
            });
        }
        if *next == after {
            return Err("room_unreadable");
        }
        after = next.clone();
    }
    Err("room_unreadable")
}

fn whole_text(turn: &Value) -> String {
    turn["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["text"].as_str())
        .collect()
}

fn messages_text_range(turn: &Value, start: usize, end: usize) -> Option<String> {
    let msgs = turn["messages"].as_array()?;
    let slice = msgs.get(start..end)?;
    let mut out = String::new();
    for m in slice {
        out.push_str(m["text"].as_str()?);
    }
    Some(out)
}

/// Whether a message of the turn closes it with no answer: the clock goes on with no such turn.
fn has_unkept_message(turn: &Value) -> bool {
    let closes = [UNREAD_PREFIX, CUT_PREFIX, DIED_PREFIX];
    turn["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["text"].as_str())
        .any(|text| closes.iter().any(|words| text.starts_with(words)))
}

fn opening_matches_session(text: &str, session: &str) -> bool {
    if !text.starts_with(OPENED) {
        return false;
    }
    let header = text
        .split_once(&format!("\n{ASKED_PREFIX}"))
        .map_or(text, |(h, _)| h);
    header
        .lines()
        .any(|line| line.strip_prefix(SESSION_PREFIX).map(str::trim) == Some(session))
}

fn opening_matches_session_and_task(text: &str, session: &str, task: &str) -> bool {
    if !text.starts_with(OPENED) {
        return false;
    }
    let Some((header, asked)) = text.split_once(&format!("\n{ASKED_PREFIX}")) else {
        return false;
    };
    let same_session = header
        .lines()
        .any(|line| line.strip_prefix(SESSION_PREFIX).map(str::trim) == Some(session));
    same_session && asked == task
}

pub(super) fn is_open_session_turn(turn: &Value, t: &Turn) -> bool {
    turn["row"]["room"].as_str() == Some(t.room.as_str())
        && turn["row"]["author"].as_str() == Some(t.lead.as_str())
        && turn["end"].as_str() == Some("Incomplete")
        && !has_unkept_message(turn)
        && opening_matches_session(&whole_text(turn), &t.session)
}

fn in_target(turn: &Value, t: &Turn) -> bool {
    turn["row"]["thread"].as_str() == t.thread.as_deref()
        && t.answers
            .as_ref()
            .is_none_or(|msg| turn["row"]["answers"] == *msg)
}

fn is_exact_opening(turn: &Value, t: &Turn) -> bool {
    turn["row"]["room"].as_str() == Some(t.room.as_str())
        && in_target(turn, t)
        && turn["row"]["author"].as_str() == Some(t.lead.as_str())
        && turn["end"].as_str() == Some("Incomplete")
        && !has_unkept_message(turn)
        && opening_matches_session_and_task(&whole_text(turn), &t.session, &t.task)
}

fn append_page_new_turns(
    turns: &[Value],
    head: Option<&str>,
    ids: &BTreeSet<String>,
    collected: &mut Vec<Value>,
    err: &'static str,
) -> Result<bool, &'static str> {
    for turn in turns {
        let id = turn.get("turn").and_then(Value::as_str).ok_or(err)?;
        if head == Some(id) || ids.contains(id) {
            return Ok(true);
        }
        collected.push(turn.clone());
    }
    Ok(false)
}

fn collect_new_turns(
    t: &Turn,
    v: &Validated,
    snapshot: &RoomSnapshot,
    err: &'static str,
) -> Result<Vec<Value>, &'static str> {
    let mut after = match snapshot {
        RoomSnapshot::Room { .. } => Value::Null,
        RoomSnapshot::Thread { after } => json!(after),
    };
    let mut collected = Vec::new();
    for _ in 0..MAX_ROOM_PAGES {
        let page = read_room_page(t, v, &after, 16, err)?;
        let turns = page.get("turns").and_then(Value::as_array).ok_or(err)?;
        match snapshot {
            RoomSnapshot::Thread { .. } => collected.extend_from_slice(turns),
            RoomSnapshot::Room { head, ids } => {
                if append_page_new_turns(turns, head.as_deref(), ids, &mut collected, err)? {
                    return Ok(collected);
                }
            }
        }
        let next = page.get("next_after").cloned().unwrap_or(Value::Null);
        if next.is_null() {
            return Ok(collected);
        }
        if next == after {
            return Err(err);
        }
        after = next;
    }
    Err(err)
}

fn apply_session_env(cmd: &mut Command, t: &Turn) {
    cmd.env("ONEIRON_DOOR", &t.seats)
        .env("ONEIRON_AS", &t.lead_key)
        .env("ONEIRON_PLACE", &t.place)
        .env("ONEIRON_ROOM", &t.room)
        .env("ONEIRON_SESSION", &t.session);
    if let Some(thread) = &t.thread {
        cmd.env("ONEIRON_THREAD", thread);
    }
    if let Some(table) = &t.table {
        cmd.env("ONEIRON_TABLE", table);
    }
    if let Some(path) = std::env::var_os("ONEIRON_MACHINE_ID_PATH") {
        cmd.env("ONEIRON_MACHINE_ID_PATH", path);
    }
}

fn apply_kit_env(cmd: &mut Command, t: &Turn, v: &Validated) {
    apply_session_env(cmd, t);
    if let Some(budget) = &v.kit_env.reply_budget {
        cmd.env("ONEIRON_REPLY_BUDGET", budget);
    }
    if let Some(view) = &v.kit_env.reply_view {
        cmd.env("ONEIRON_REPLY_VIEW", view);
    }
    if let Some(harness) = &v.kit_env.harness {
        cmd.env("ONEIRON_HARNESS", harness);
    }
    if let Some(model) = &v.kit_env.model {
        cmd.env("ONEIRON_MODEL", model);
    }
}

fn place_hook(cmd: &mut Command, t: &Turn) {
    if let Some(thread) = &t.thread {
        cmd.args(["--thread", thread]);
    }
    if let Some(answers) = &t.answers {
        cmd.args(["--answers", answers]);
    }
}

fn read_bounded(mut reader: impl Read, limit: usize) -> io::Result<(Vec<u8>, bool)> {
    let mut buf = Vec::new();
    let take_cap = u64::try_from(limit.saturating_add(1)).unwrap_or(u64::MAX);
    reader.by_ref().take(take_cap).read_to_end(&mut buf)?;
    let truncated = buf.len() > limit;
    if truncated {
        buf.truncate(limit);
        let _ = io::copy(&mut reader, &mut io::sink());
    }
    Ok((buf, truncated))
}

fn run_command_io(
    cmd: &mut Command,
    stdin_bytes: Option<&[u8]>,
    stdout_limit: usize,
    stderr_limit: usize,
) -> Result<Captured, &'static str> {
    cmd.stdin(if stdin_bytes.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|_| "spawn_failed")?;
    let stdin_pipe = child.stdin.take();
    let stdout_pipe = child.stdout.take().ok_or("spawn_failed")?;
    let stderr_pipe = child.stderr.take().ok_or("spawn_failed")?;

    let (out_res, err_res) = thread::scope(|scope| {
        if let (Some(mut pipe), Some(bytes)) = (stdin_pipe, stdin_bytes) {
            scope.spawn(move || {
                let _ = pipe.write_all(bytes);
                drop(pipe);
            });
        }
        let out_handle = scope.spawn(move || read_bounded(stdout_pipe, stdout_limit));
        let err_handle = scope.spawn(move || read_bounded(stderr_pipe, stderr_limit));
        let out_res = out_handle.join().map_err(|_| "io_failed");
        let err_res = err_handle.join().map_err(|_| "io_failed");
        (out_res, err_res)
    });

    let status = child.wait().map_err(|_| "wait_failed")?;
    let (stdout, stdout_truncated) = out_res?.map_err(|_| "io_failed")?;
    let (stderr, _) = err_res?.map_err(|_| "io_failed")?;
    Ok(Captured {
        status,
        stdout,
        stdout_truncated,
        stderr,
    })
}

fn open_turn(t: &Turn, v: &Validated, snapshot: &RoomSnapshot) -> Result<Opening, &'static str> {
    let mut cmd = Command::new(&v.program_canon);
    cmd.args(["hook", "start", "--query", &t.task, "--session", &t.session])
        .current_dir(&v.new_canon)
        .env_clear();
    apply_kit_env(&mut cmd, t, v);
    place_hook(&mut cmd, t);
    // The clock is the harness of the turn it opens: its mark is closed as soon as the clock is gone.
    cmd.envs(this_process().map(|me| ("ONEIRON_HARNESS_PID", me)));
    let cap = run_command_io(&mut cmd, None, MAX_HOOK_BYTES, 64 * 1024)
        .map_err(|_| "hook_start_failed")?;
    if cap.status.code() != Some(0) || cap.status.signal().is_some() || cap.stdout_truncated {
        return Err("hook_start_failed");
    }
    let recall = String::from_utf8(cap.stdout).map_err(|_| "hook_start_failed")?;
    let new_turns = collect_new_turns(t, v, snapshot, "opening_unverified")?;
    let mut matches: Vec<(String, usize)> = Vec::new();
    for turn in &new_turns {
        if is_exact_opening(turn, t) {
            let id = turn["turn"]
                .as_str()
                .ok_or("opening_unverified")?
                .to_string();
            let count = turn["messages"]
                .as_array()
                .map(Vec::len)
                .ok_or("opening_unverified")?;
            matches.push((id, count));
        }
    }
    if matches.len() != 1 {
        return Err("opening_unverified");
    }
    let (turn_id, msg_count) = matches.pop().ok_or("opening_unverified")?;
    Ok(Opening {
        turn_id,
        msg_count,
        recall,
    })
}

/// This process as `/proc` names it, `<pid>/<its start time>`: the harness a hook start names in its mark
/// (`ONEIRON_HARNESS_PID`, host-node's `hook::HARNESS_PID_VAR`).
fn this_process() -> Option<String> {
    let me = fs::read_link("/proc/self").ok()?;
    let pid = me.file_name()?.to_str()?.to_owned();
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let started = stat
        .rsplit_once(')')?
        .1
        .split_whitespace()
        .nth(19)?
        .to_owned();
    Some(format!("{pid}/{started}"))
}

fn prompt_stdin(recall: &str, task: &str) -> Vec<u8> {
    prompt_stdin_with(recall, &[], task)
}

fn prompt_stdin_with(recall: &str, opening_lines: &[String], task: &str) -> Vec<u8> {
    let recall = recall.trim_end_matches('\n');
    let has_recall = !recall.trim().is_empty();
    let has_opening = !opening_lines.is_empty();
    match (has_recall, has_opening) {
        (false, false) => task.as_bytes().to_vec(),
        (true, false) => format!("{recall}\n\n{task}").into_bytes(),
        (false, true) => format!("{}\n\n{task}", opening_lines.join("\n")).into_bytes(),
        (true, true) => format!("{recall}\n\n{}\n\n{task}", opening_lines.join("\n")).into_bytes(),
    }
}

fn run_harness_with(
    t: &Turn,
    v: &Validated,
    opening: &Opening,
    launch: &TurnLaunch,
) -> Result<HarnessRun, &'static str> {
    let input = prompt_stdin_with(&opening.recall, &launch.opening_lines, &t.task);
    let mut args = vec!["-p", "--resume", &t.resume];
    if let Some(model) = launch.model.as_deref() {
        args.push("--model");
        args.push(model);
    }
    exec_harness(t, v, &args, &input)
}

/// The harness run once in NEW with `args`, the clean environment and the kit's variables, `input` on its standard
/// input; its answer is its standard output.
fn exec_harness(
    t: &Turn,
    v: &Validated,
    args: &[&str],
    input: &[u8],
) -> Result<HarnessRun, &'static str> {
    let mut cmd = Command::new(&v.harness_canon);
    cmd.args(args)
        .current_dir(&v.new_canon)
        .env_clear()
        .env("HOME", &v.home);
    if v.harness_hold == HarnessHold::House {
        let path = std::env::var_os("PATH").unwrap_or_else(|| OsString::from(SAFE_PATH));
        cmd.env("PATH", path);
        for key in [
            "XDG_RUNTIME_DIR",
            "DBUS_SESSION_BUS_ADDRESS",
            "SSH_AUTH_SOCK",
            "USER",
            "LOGNAME",
        ] {
            if let Some(val) = std::env::var_os(key) {
                cmd.env(key, val);
            }
        }
    } else {
        cmd.env("PATH", SAFE_PATH);
    }
    apply_kit_env(&mut cmd, t, v);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|_| "harness_spawn_failed")?;
    let stdin_pipe = child.stdin.take().ok_or("harness_spawn_failed")?;
    let stdout_pipe = child.stdout.take().ok_or("harness_spawn_failed")?;
    let stderr_pipe = child.stderr.take().ok_or("harness_spawn_failed")?;

    let (stdin_res, out_res) = pump_harness_pipes(stdin_pipe, stdout_pipe, stderr_pipe, input);
    let status = child.wait().map_err(|_| "harness_wait_failed")?;
    build_harness_run(status, stdin_res, out_res)
}

fn exec_failure_why(category: &str) -> &'static str {
    match category {
        "harness_stdin_failed" => "harness prompt could not be written to stdin",
        "harness_wait_failed" => "harness exit status could not be awaited",
        _ => "harness failed to start",
    }
}

fn pump_harness_pipes(
    mut stdin_pipe: ChildStdin,
    stdout_pipe: ChildStdout,
    mut stderr_pipe: ChildStderr,
    input: &[u8],
) -> (io::Result<()>, io::Result<(Vec<u8>, bool)>) {
    thread::scope(|scope| {
        let stdin_handle = scope.spawn(move || {
            let res = stdin_pipe.write_all(input);
            drop(stdin_pipe);
            res
        });
        scope.spawn(move || {
            let _ = io::copy(&mut stderr_pipe, &mut io::sink());
        });
        let out_res = read_bounded(stdout_pipe, MAX_TRANSCRIPT_BYTES);
        let stdin_res = stdin_handle
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("harness stdin thread panicked")));
        (stdin_res, out_res)
    })
}

fn build_harness_run(
    status: ExitStatus,
    stdin_res: io::Result<()>,
    out_res: io::Result<(Vec<u8>, bool)>,
) -> Result<HarnessRun, &'static str> {
    if stdin_res.is_err() && status.code() == Some(0) && status.signal().is_none() {
        return Err("harness_stdin_failed");
    }
    Ok(HarnessRun {
        code: status.code(),
        signal: status.signal(),
        transcript: classify_transcript(out_res),
    })
}

fn classify_transcript(out_res: io::Result<(Vec<u8>, bool)>) -> Transcript {
    let (bytes, truncated) = match out_res {
        Ok(pair) => pair,
        Err(_) => return Transcript::Unread("harness stdout could not be read"),
    };
    if truncated {
        return Transcript::Unread("harness stdout exceeded the transcript size limit");
    }
    let Ok(text) = String::from_utf8(bytes) else {
        return Transcript::Unread("harness stdout is not valid UTF-8");
    };
    if text.trim().is_empty() {
        return Transcript::Unread("harness produced no answer text");
    }
    Transcript::Readable(text)
}

fn run_hook_end(t: &Turn, v: &Validated, payload: &[u8]) -> Result<Captured, &'static str> {
    let mut cmd = Command::new(&v.program_canon);
    cmd.args(["hook", "end", "--session", &t.session])
        .current_dir(&v.new_canon)
        .env_clear();
    apply_kit_env(&mut cmd, t, v);
    place_hook(&mut cmd, t);
    run_command_io(&mut cmd, Some(payload), 1024 * 1024, 1024 * 1024).map_err(|_| "hook_end_failed")
}

/// Called by the supervisor after the guard reaped the runner, only for an opening it found.
#[allow(dead_code)] // This module is also included directly by the kit tests.
pub(super) fn end_stopped(
    t: &Turn,
    opening: &str,
    protocol: HarnessProtocol,
    model: Option<&str>,
) -> Result<(), &'static str> {
    let mut cmd = Command::new(&t.program);
    cmd.args(["hook", "end", "--session", &t.session])
        .current_dir(&t.new)
        .env_clear();
    apply_session_env(&mut cmd, t);
    cmd.env("ONEIRON_HARNESS", protocol.wire_name());
    if let Some(model) = model {
        cmd.env("ONEIRON_MODEL", model);
    }
    if let Some(thread) = &t.thread {
        cmd.args(["--thread", thread]);
    }
    let cap = run_command_io(&mut cmd, Some(b"Stopped."), 1024 * 1024, 1024 * 1024)?;
    let out = String::from_utf8_lossy(&cap.stdout);
    if !cap.status.success() || kept_turn_id(&out, &t.room).as_deref() != Some(opening) {
        return Err("hook_end_failed");
    }
    Ok(())
}

fn build_end_payload(task: &str, answer: &str, session: &str) -> Vec<u8> {
    let said = answer.trim();
    let plain_break = format!("\n{}", DONE_PREFIX.trim_end());
    if !task.contains(&plain_break) {
        format!("{ASKED_PREFIX}{task}\n{DONE_PREFIX}{said}\n").into_bytes()
    } else {
        json!({
            "asked": task,
            "said": said,
            "session": session,
        })
        .to_string()
        .into_bytes()
    }
}

fn kept_turn_id(stdout: &str, room: &str) -> Option<String> {
    let suffix = format!(" in room {room}");
    let mut found = None;
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("kept turn ")
            && let Some(id) = rest.strip_suffix(&suffix)
            && !id.is_empty()
            && !id.chars().any(char::is_whitespace)
        {
            if found.is_some() {
                return None;
            }
            found = Some(id.to_string());
        }
    }
    found
}

fn record_unread(
    t: &Turn,
    v: &Validated,
    opening: &Opening,
    why: &str,
) -> Result<(), &'static str> {
    let payload = json!({
        "asked": t.task,
        "unread": why,
        "session": t.session,
    })
    .to_string();
    let cap = run_hook_end(t, v, payload.as_bytes())?;
    if cap.status.code() != Some(0) || cap.status.signal().is_some() {
        return Err("hook_end_failed");
    }
    let stderr = String::from_utf8_lossy(&cap.stderr);
    let want_marker = format!(
        "{TRANSCRIPT_UNREAD}: turn {} in room {}",
        opening.turn_id, t.room
    );
    if stderr.contains(NOT_KEPT_WHOLE) || !stderr.contains(&want_marker) {
        return Err("hook_end_failed");
    }
    let turn = read_turn(t, v, &opening.turn_id, "hook_end_failed")?;
    let total_msgs = turn["messages"]
        .as_array()
        .map(Vec::len)
        .ok_or("hook_end_failed")?;
    if turn["turn"].as_str() != Some(opening.turn_id.as_str())
        || turn["row"]["room"].as_str() != Some(t.room.as_str())
        || turn["row"]["author"].as_str() != Some(t.lead.as_str())
        || turn["end"].as_str() != Some("Incomplete")
        || total_msgs <= opening.msg_count
        || !has_unkept_message(&turn)
    {
        return Err("hook_end_failed");
    }
    let added =
        messages_text_range(&turn, opening.msg_count, total_msgs).ok_or("hook_end_failed")?;
    if !added.starts_with(UNREAD_PREFIX) {
        return Err("hook_end_failed");
    }
    Ok(())
}

fn is_nonempty_single_line(text: &str) -> bool {
    !text.trim().is_empty()
        && !text
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
}

fn is_valid_completion_trailer(rest: &str) -> bool {
    if rest.is_empty() {
        return true;
    }
    let after_wrote = match rest.strip_prefix(WROTE_PREFIX) {
        Some(tail) => {
            let (line, next) = tail.find('\n').map_or((tail, ""), |i| tail.split_at(i));
            if !is_nonempty_single_line(line) {
                return false;
            }
            if next.is_empty() {
                return true;
            }
            next
        }
        None => rest,
    };
    after_wrote
        .strip_prefix(SEAT_END_PREFIX)
        .is_some_and(is_nonempty_single_line)
}

fn take_decimal_len(input: &mut &str) -> Option<usize> {
    let (digits, rest) = input.split_once(':')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let len = digits.parse::<usize>().ok()?;
    *input = rest;
    Some(len)
}

fn take_field<'a>(input: &mut &'a str) -> Option<&'a str> {
    let len = take_decimal_len(input)?;
    let (value, rest) = input.split_at_checked(len)?;
    *input = rest;
    Some(value)
}

fn parse_exchange_source(input: &mut &str) -> Option<()> {
    if let Some(rest) = input.strip_prefix("external opened ") {
        *input = rest;
        let _ = take_decimal_len(input)?;
    } else if let Some(rest) = input.strip_prefix("external text ") {
        *input = rest;
        let _ = take_field(input)?;
    } else {
        return None;
    }
    while let Some(rest) = input.strip_prefix("\nexternal image_ref ") {
        *input = rest;
        let _ = take_field(input)?;
    }
    Some(())
}

fn parse_exchange_lead_part<'a>(input: &mut &'a str, spoken: &mut Vec<&'a str>) -> Option<()> {
    let (kind, rest) = input.split_once(' ')?;
    *input = rest;
    match kind {
        "text" => spoken.push(take_field(input)?),
        "image_ref" => {
            let _ = take_field(input)?;
        }
        "tool_call" => {
            let _ = take_field(input)?;
            let _ = take_field(input)?;
            let _ = take_field(input)?;
        }
        "tool_result" => {
            let _ = take_field(input)?;
            let _ = take_field(input)?;
        }
        _ => return None,
    }
    Some(())
}

fn parse_exchange_spoken(mut input: &str) -> Option<Vec<&str>> {
    parse_exchange_source(&mut input)?;
    let mut spoken = Vec::new();
    while let Some(rest) = input.strip_prefix("\nlead ") {
        input = rest;
        parse_exchange_lead_part(&mut input, &mut spoken)?;
    }
    input = input.strip_prefix("\nend ")?;
    let trailer = take_field(&mut input)?;
    if !input.is_empty() || !is_valid_completion_trailer(trailer) || spoken.is_empty() {
        return None;
    }
    Some(spoken)
}

fn verify_legacy_answer_text(added: &str, answer: &str) -> bool {
    let after_done = if let Some(rest) = added.strip_prefix(DONE_PREFIX) {
        Some(rest)
    } else if added.starts_with(ASKED_PREFIX) {
        added
            .split_once(&format!("\n{DONE_PREFIX}"))
            .map(|(_, rest)| rest)
    } else {
        None
    };
    after_done
        .and_then(|rest| rest.strip_prefix(answer.trim()))
        .is_some_and(is_valid_completion_trailer)
}

pub(crate) fn verify_answer_text(added: &str, answer: &str) -> bool {
    if let Some(body) = added.strip_prefix(EXCHANGE_HEADER) {
        return parse_exchange_spoken(body)
            .is_some_and(|spoken| spoken.join("\n").trim() == answer.trim());
    }
    verify_legacy_answer_text(added, answer)
}

fn verify_completed_opening(
    t: &Turn,
    v: &Validated,
    snapshot: &RoomSnapshot,
    opening: &Opening,
    answer: &str,
) -> Result<(), &'static str> {
    let turn = read_turn(t, v, &opening.turn_id, "completion_unverified")?;
    let total_msgs = turn["messages"]
        .as_array()
        .map(Vec::len)
        .ok_or("completion_unverified")?;
    if turn["turn"].as_str() != Some(opening.turn_id.as_str())
        || turn["row"]["room"].as_str() != Some(t.room.as_str())
        || turn["row"]["author"].as_str() != Some(t.lead.as_str())
        || !in_target(&turn, t)
        || turn["end"].as_str() != Some("Complete")
        || has_unkept_message(&turn)
        || total_msgs <= opening.msg_count
    {
        return Err("completion_unverified");
    }
    let opened = messages_text_range(&turn, 0, opening.msg_count).ok_or("completion_unverified")?;
    let added =
        messages_text_range(&turn, opening.msg_count, total_msgs).ok_or("completion_unverified")?;
    if !opening_matches_session_and_task(&opened, &t.session, &t.task)
        || !verify_answer_text(&added, answer)
    {
        return Err("completion_unverified");
    }
    let new_turns = collect_new_turns(t, v, snapshot, "completion_unverified")?;
    let session_openings = new_turns
        .iter()
        .filter(|turn| {
            turn["row"]["room"].as_str() == Some(t.room.as_str())
                && turn["row"]["author"].as_str() == Some(t.lead.as_str())
                && opening_matches_session(&whole_text(turn), &t.session)
        })
        .count();
    if session_openings != 1 {
        return Err("completion_unverified");
    }
    Ok(())
}

fn complete_clean_turn(
    t: &Turn,
    v: &Validated,
    snapshot: &RoomSnapshot,
    opening: &Opening,
    answer: &str,
) -> Result<String, &'static str> {
    let payload = build_end_payload(&t.task, answer, &t.session);
    let cap = run_hook_end(t, v, &payload)?;
    let stderr = String::from_utf8_lossy(&cap.stderr);
    if cap.status.code() != Some(0)
        || cap.status.signal().is_some()
        || stderr.contains(NOT_KEPT_WHOLE)
        || stderr.contains(TRANSCRIPT_UNREAD)
    {
        return Err("hook_end_failed");
    }
    let stdout = String::from_utf8(cap.stdout).map_err(|_| "hook_end_failed")?;
    if kept_turn_id(&stdout, &t.room).as_deref() != Some(opening.turn_id.as_str()) {
        return Err("completion_unverified");
    }
    verify_completed_opening(t, v, snapshot, opening, answer)?;
    Ok(opening.turn_id.clone())
}

fn unread_reason_and_category(ran: &HarnessRun) -> (String, &'static str) {
    match (ran.code, ran.signal, &ran.transcript) {
        (_, Some(sig), _) => (
            format!("harness terminated by signal {sig}"),
            "harness_signaled",
        ),
        (Some(code), None, _) if code != 0 => (
            format!("harness exited with code {code}"),
            "harness_nonzero",
        ),
        (_, None, Transcript::Unread(reason)) => ((*reason).to_string(), "transcript_unread"),
        _ => ("harness exited abnormally".to_string(), "harness_nonzero"),
    }
}

fn finish_turn(
    t: &Turn,
    v: &Validated,
    snapshot: &RoomSnapshot,
    opening: &Opening,
    ran: HarnessRun,
) -> Outcome {
    if ran.code == Some(0)
        && ran.signal.is_none()
        && let Transcript::Readable(ref answer) = ran.transcript
    {
        return match complete_clean_turn(t, v, snapshot, opening, answer) {
            Ok(kept) => Outcome {
                code: ran.code,
                signal: ran.signal,
                kept_turn: Some(kept),
                failure: None,
            },
            Err(cat) => Outcome::with_status(ran.code, ran.signal, cat),
        };
    }
    let (why, default_failure) = unread_reason_and_category(&ran);
    let category = record_unread(t, v, opening, &why)
        .map(|()| default_failure)
        .unwrap_or_else(|cat| cat);
    Outcome::with_status(ran.code, ran.signal, category)
}
