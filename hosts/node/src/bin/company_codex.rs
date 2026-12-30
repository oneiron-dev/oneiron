//! Native company Codex hook binary (`company_codex`).
//!
//! Emits native Codex `hooks.json` entries from a protected local seat binding and handles
//! `SessionStart`, `UserPromptSubmit`, `Stop`, and `SessionEnd` hook events read as JSON on stdin.
//! Never runs shell evaluation, never reads or writes raw key material, never connects to an
//! Owner-side door socket, and never accepts environment or event-JSON overrides of the binding.

use core_base::fingerprint::{Id, file_hash};
use core_base::hex;
use core_rows::scope::Place;
use host_door_client::RECOVERY_KIT_HEAD;
use host_node::door::{NOT_THE_OWNERS_SIDE, OwnKey};
use host_node::hook::{OPEN_TURNS, OPENED, closes};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::fs::{self, DirBuilder, Metadata, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::iter::Peekable;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::str::Chars;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const HOOK_EVENTS: [HookEvent; 4] = [
    HookEvent::SessionStart,
    HookEvent::UserPromptSubmit,
    HookEvent::Stop,
    HookEvent::SessionEnd,
];
const STATE_DIR_NAME: &str = "company-codex-sessions";
const STATE_VERSION: u32 = 1;
const HOOK_TIMEOUT_SECS: u64 = 60;
const DOOR_PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const DEFAULT_HARNESS: &str = "codex";
const SAFE_PATH_ENV: &str = "/usr/bin:/bin";
const KEYSTORE_FILES: [&str; 5] = [
    "machine.key",
    "keystore.sealed",
    "keystore.sealed.next",
    "keystore.lock",
    "key.public",
];
const FORBIDDEN_PROGRAMS: [&str; 12] = [
    "sh", "bash", "dash", "zsh", "fish", "ksh", "csh", "tcsh", "env", "ssh", "python", "python3",
];
const CONTEXT_TAGS: [&str; 16] = [
    "environment_context",
    "user_instructions",
    "recommended_plugins",
    "in-app-browser-context",
    "codex_delegation",
    "codex_internal_context",
    "image",
    "skill",
    "subagent_notification",
    "user_action",
    "external_codex_apps_open_page",
    "turn_aborted",
    "heartbeat",
    "user_shell_command",
    "permissions",
    "app-context",
];
const WRAPPER_HEADERS: [&str; 2] = [
    "# Context from my IDE setup:",
    "# Files mentioned by the user:",
];
const REQUEST_HEADER: &str = "## My request for Codex:";
const AGENTS_INSTRUCTIONS_HEADER: &str = "# AGENTS.md instructions for ";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HookEvent {
    SessionStart,
    UserPromptSubmit,
    Stop,
    SessionEnd,
}

impl HookEvent {
    fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "SessionStart" => Ok(Self::SessionStart),
            "UserPromptSubmit" => Ok(Self::UserPromptSubmit),
            "Stop" => Ok(Self::Stop),
            "SessionEnd" => Ok(Self::SessionEnd),
            other => Err(format!(
                "unknown hook event '{other}': expected SessionStart, UserPromptSubmit, Stop, or SessionEnd"
            )),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::SessionStart => "SessionStart",
            Self::UserPromptSubmit => "UserPromptSubmit",
            Self::Stop => "Stop",
            Self::SessionEnd => "SessionEnd",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum CliAction {
    Emit {
        binding: Option<PathBuf>,
        codex_dir: Option<PathBuf>,
    },
    Hook {
        event: HookEvent,
        binding: PathBuf,
    },
}

/// Validated non-empty session identifier bounded to fit safe hex filenames and standing epochs.
#[derive(Clone, Debug, PartialEq, Eq)]
struct SessionId(String);

impl SessionId {
    fn parse(raw: &str) -> Result<Self, String> {
        if raw.is_empty() || raw.len() > 120 {
            return Err("session_id must be 1..=120 bytes".into());
        }
        if raw.starts_with("door-start-") || raw.starts_with("hook-start-") {
            return Err("session_id uses a reserved internal prefix".into());
        }
        if raw.contains("..") || raw.bytes().any(is_forbidden_session_byte) {
            return Err("session_id contains forbidden characters".into());
        }
        Ok(Self(raw.to_string()))
    }

    fn as_str(&self) -> &str {
        &self.0
    }

    fn hex_name(&self) -> String {
        hex::encode(self.0.as_bytes())
    }
}

fn is_forbidden_session_byte(b: u8) -> bool {
    b == 0 || b == b'/' || b == b'\\' || b.is_ascii_control() || b.is_ascii_whitespace()
}

/// Validated protected local seat binding. Can only be built through [`ValidatedBinding::load`].
#[derive(Clone, Debug)]
struct ValidatedBinding {
    binding_path: PathBuf,
    binding_dir: PathBuf,
    program: PathBuf,
    door: PathBuf,
    key_dir: PathBuf,
    key_public: String,
    place: String,
    room: String,
    table: Option<String>,
    harness: String,
    model: Option<String>,
    fingerprint: String,
}

#[derive(Default, Debug)]
struct RawBinding {
    program: Option<String>,
    door: Option<String>,
    as_dir: Option<String>,
    place: Option<String>,
    room: Option<String>,
    table: Option<String>,
    harness: Option<String>,
    model: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SessionState {
    version: u32,
    session_id: String,
    binding_fingerprint: String,
    key_public: String,
    room: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    transcript_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    open_turn: Option<OpenTurn>,
    #[serde(default)]
    closed_turns: Vec<String>,
    #[serde(default)]
    consumed_exchanges: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct OpenTurn {
    turn_id: String,
    prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    codex_turn_id: Option<String>,
}

/// Typed subset of Codex hook stdin JSON; intentionally omits config/key/door/env override fields.
#[derive(Debug)]
struct EventInput {
    session_id: SessionId,
    prompt: Option<String>,
    transcript_path: Option<String>,
    source: Option<String>,
    turn_id: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
enum TranscriptOutcome {
    Matched {
        said: String,
        exchange_count: usize,
        bound_path: String,
    },
    Unconfirmed {
        reason: String,
        foreign: bool,
    },
}

#[derive(Debug, PartialEq, Eq)]
struct Exchange {
    asked: String,
    said_parts: Vec<String>,
}

#[derive(Debug)]
struct RunOutput {
    status_ok: bool,
    stdout: String,
    stderr: String,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("company_codex: {err}");
            ExitCode::from(1)
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    match parse_cli(args)? {
        CliAction::Emit { binding, codex_dir } => {
            let binding_path = match binding {
                Some(path) => path,
                None => std::env::current_dir()
                    .map_err(|e| format!("cannot read current directory: {e}"))?
                    .join(".oneiron")
                    .join("kit.txt"),
            };
            let validated = ValidatedBinding::load(&binding_path)?;
            let target_dir = resolve_codex_dir(&validated, codex_dir.as_deref())?;
            let written = emit_hooks(&validated, &target_dir)?;
            println!("emitted native Codex hooks to {}", written.display());
            Ok(())
        }
        CliAction::Hook { event, binding } => {
            let validated = ValidatedBinding::load(&binding)?;
            let raw_stdin = read_stdin()?;
            let input = parse_event_input(event, &raw_stdin)?;
            handle_hook(event, &validated, &input)
        }
    }
}

fn parse_cli(args: &[String]) -> Result<CliAction, String> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err(usage_text());
    };
    match sub {
        "emit" => parse_emit_args(&args[1..]),
        "hook" => parse_hook_args(&args[1..]),
        _ => Err(usage_text()),
    }
}

fn parse_emit_args(rest: &[String]) -> Result<CliAction, String> {
    let mut binding = None;
    let mut codex_dir = None;
    let mut i = 0;
    while i < rest.len() {
        let arg = rest[i].as_str();
        if let Some(val) = arg.strip_prefix("--binding=") {
            set_once(&mut binding, PathBuf::from(val), "--binding")?;
            i += 1;
        } else if let Some(val) = arg.strip_prefix("--codex-dir=") {
            set_once(&mut codex_dir, PathBuf::from(val), "--codex-dir")?;
            i += 1;
        } else if arg == "--binding" {
            let val = rest.get(i + 1).ok_or_else(usage_text)?;
            set_once(&mut binding, PathBuf::from(val), "--binding")?;
            i += 2;
        } else if arg == "--codex-dir" {
            let val = rest.get(i + 1).ok_or_else(usage_text)?;
            set_once(&mut codex_dir, PathBuf::from(val), "--codex-dir")?;
            i += 2;
        } else {
            return Err(usage_text());
        }
    }
    Ok(CliAction::Emit { binding, codex_dir })
}

fn parse_hook_args(rest: &[String]) -> Result<CliAction, String> {
    let mut event = None;
    let mut binding = None;
    let mut i = 0;
    while i < rest.len() {
        let arg = rest[i].as_str();
        if let Some(val) = arg.strip_prefix("--binding=") {
            set_once(&mut binding, PathBuf::from(val), "--binding")?;
            i += 1;
        } else if arg == "--binding" {
            let val = rest.get(i + 1).ok_or_else(usage_text)?;
            set_once(&mut binding, PathBuf::from(val), "--binding")?;
            i += 2;
        } else if arg.starts_with('-') {
            return Err(usage_text());
        } else {
            let parsed = HookEvent::parse(arg)?;
            set_once(&mut event, parsed, "hook event")?;
            i += 1;
        }
    }
    let event = event.ok_or_else(usage_text)?;
    let binding = binding.ok_or_else(|| "missing required --binding <kit>".to_string())?;
    Ok(CliAction::Hook { event, binding })
}

fn set_once<T>(slot: &mut Option<T>, value: T, name: &str) -> Result<(), String> {
    if slot.is_some() {
        return Err(format!("duplicate argument: {name}"));
    }
    *slot = Some(value);
    Ok(())
}

fn usage_text() -> String {
    "usage: company_codex emit [--binding <kit>] [--codex-dir <folder>] | \
     company_codex hook <SessionStart|UserPromptSubmit|Stop|SessionEnd> --binding <kit>"
        .to_string()
}

fn current_euid() -> u32 {
    unsafe extern "C" {
        fn geteuid() -> u32;
    }
    // SAFETY: POSIX geteuid has no preconditions or side effects.
    unsafe { geteuid() }
}

fn check_protected_file(path: &Path, label: &str) -> Result<Metadata, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("{label} {} cannot be read: {e}", path.display()))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!(
            "{label} {} must be a regular file (not a symlink)",
            path.display()
        ));
    }
    check_owner_private(&meta, path, label, "must not be group/world accessible")?;
    Ok(meta)
}

fn check_protected_dir(path: &Path, label: &str) -> Result<Metadata, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("{label} {} cannot be read: {e}", path.display()))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(format!(
            "{label} {} must be a real directory (not a symlink)",
            path.display()
        ));
    }
    check_owner_private(&meta, path, label, "must be mode 0700")?;
    Ok(meta)
}

fn check_owner_private(
    meta: &Metadata,
    path: &Path,
    label: &str,
    mode_hint: &str,
) -> Result<(), String> {
    if meta.uid() != current_euid() {
        return Err(format!(
            "{label} {} is not owned by the current user",
            path.display()
        ));
    }
    if meta.mode() & 0o077 != 0 {
        return Err(format!(
            "{label} {} {mode_hint} (mode {:o})",
            path.display(),
            meta.mode() & 0o777
        ));
    }
    Ok(())
}

fn check_clean_absolute(raw: &str, label: &str) -> Result<PathBuf, String> {
    if raw.is_empty() || raw.bytes().any(|b| b == 0 || b == b'\n' || b == b'\r') {
        return Err(format!("{label} is empty or contains control characters"));
    }
    let path = PathBuf::from(raw);
    if !path.is_absolute() {
        return Err(format!("{label} must be an absolute path: {raw}"));
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!("{label} must not contain '..': {raw}"));
    }
    Ok(path)
}

fn check_single_line_printable(raw: &str, label: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || !trimmed.chars().all(|c| !c.is_control()) {
        return Err(format!("{label} must be a non-empty printable single line"));
    }
    Ok(trimmed.to_string())
}

impl ValidatedBinding {
    fn load(path: &Path) -> Result<Self, String> {
        check_protected_file(path, "binding")?;
        // A bare file name (`--binding kit.txt`) has the empty parent: it lies in the current
        // folder, ".", which takes the same protected-folder and canonical-path checks. (A path
        // that names a regular file always has a parent, so nothing else falls back to ".".)
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        check_protected_dir(parent, "binding directory")?;
        let binding_dir = fs::canonicalize(parent)
            .map_err(|e| format!("cannot canonicalize binding directory: {e}"))?;
        let file_name = path
            .file_name()
            .ok_or_else(|| format!("binding {} has no file name", path.display()))?;
        let binding_path = binding_dir.join(file_name);
        let text = fs::read_to_string(&binding_path)
            .map_err(|e| format!("binding {} could not be read: {e}", binding_path.display()))?;
        let raw = parse_binding_text(&text)?;
        Self::validate(binding_path, binding_dir, raw)
    }

    fn validate(
        binding_path: PathBuf,
        binding_dir: PathBuf,
        raw: RawBinding,
    ) -> Result<Self, String> {
        let program = validate_program(raw.program.as_deref())?;
        let key_dir = validate_key_dir(raw.as_dir.as_deref())?;
        let own_key = OwnKey::open(&key_dir)
            .map_err(|e| format!("invalid seat key folder {}: {e}", key_dir.display()))?;
        let key_public = serde_json::to_string(&own_key.public())
            .map_err(|e| format!("cannot encode seat public key: {e}"))?;
        let place = validate_place(raw.place.as_deref(), "ONEIRON_PLACE")?;
        let table = match raw
            .table
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(t) => Some(validate_place(Some(t), "ONEIRON_TABLE")?),
            None => None,
        };
        let room = validate_room(raw.room.as_deref())?;
        let door = validate_seats_door(raw.door.as_deref(), &key_dir)?;
        let harness = match raw.harness.as_deref() {
            Some(h) => check_single_line_printable(h, "ONEIRON_HARNESS")?,
            None => DEFAULT_HARNESS.to_string(),
        };
        let model = match raw
            .model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(m) => Some(check_single_line_printable(m, "ONEIRON_MODEL")?),
            None => None,
        };
        let fp_input = json!([key_public, door.to_string_lossy(), place, room, table]).to_string();
        let fingerprint = hex::encode(&file_hash(fp_input.as_bytes()));
        Ok(Self {
            binding_path,
            binding_dir,
            program,
            door,
            key_dir,
            key_public,
            place,
            room,
            table,
            harness,
            model,
            fingerprint,
        })
    }

    fn env_pairs(&self, session: &SessionId) -> Vec<(&'static str, String)> {
        let mut pairs = vec![
            ("PATH", SAFE_PATH_ENV.to_string()),
            ("ONEIRON_DOOR", self.door.to_string_lossy().into_owned()),
            ("ONEIRON_AS", self.key_dir.to_string_lossy().into_owned()),
            ("ONEIRON_PLACE", self.place.clone()),
            ("ONEIRON_ROOM", self.room.clone()),
            ("ONEIRON_HARNESS", self.harness.clone()),
            ("ONEIRON_SESSION", session.as_str().to_string()),
        ];
        if let Some(table) = &self.table {
            pairs.push(("ONEIRON_TABLE", table.clone()));
        }
        if let Some(model) = &self.model {
            pairs.push(("ONEIRON_MODEL", model.clone()));
        }
        pairs
    }
}

fn parse_binding_text(text: &str) -> Result<RawBinding, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("binding file is empty".into());
    }
    if trimmed.starts_with(RECOVERY_KIT_HEAD) {
        return Err("binding must not contain a recovery kit or raw key".into());
    }
    if trimmed.starts_with('{') {
        let value: Value = serde_json::from_str(trimmed)
            .map_err(|e| format!("binding JSON does not parse: {e}"))?;
        return parse_json_binding(&value);
    }
    if let Some(seat_line) = text.lines().find_map(|l| l.trim().strip_prefix("SEAT = ")) {
        let value: Value = serde_json::from_str(seat_line)
            .map_err(|e| format!("kit SEAT line does not parse as JSON: {e}"))?;
        return parse_json_binding(&value);
    }
    parse_kit_or_env_binding(text)
}

fn reject_raw_key_or_remote(obj: &Map<String, Value>) -> Result<(), String> {
    if obj.get("host").is_some_and(|v| !v.is_null()) {
        return Err("remote SSH binding is not a local binding".into());
    }
    for bad in [
        "raw_key",
        "private_key",
        "secret_key",
        "seed",
        "recovery_kit",
    ] {
        if obj.contains_key(bad) {
            return Err(format!("binding must not contain raw key field '{bad}'"));
        }
    }
    Ok(())
}

fn parse_json_binding(value: &Value) -> Result<RawBinding, String> {
    let obj = value
        .as_object()
        .ok_or_else(|| "binding JSON must be an object".to_string())?;
    reject_raw_key_or_remote(obj)?;
    let mut raw = RawBinding::default();
    if let Some(prog) = obj.get("program").and_then(Value::as_str) {
        raw.program = Some(prog.to_string());
    }
    if let Some(env_val) = obj.get("env") {
        let env_obj = env_val
            .as_object()
            .ok_or_else(|| "binding 'env' field must be an object".to_string())?;
        reject_raw_key_or_remote(env_obj)?;
        apply_env_map(&mut raw, env_obj)?;
    }
    apply_env_map(&mut raw, obj)?;
    Ok(raw)
}

fn apply_env_map(raw: &mut RawBinding, map: &Map<String, Value>) -> Result<(), String> {
    for (k, v) in map {
        if !k.starts_with("ONEIRON_") {
            continue;
        }
        let val = v
            .as_str()
            .ok_or_else(|| format!("binding variable {k} must be a string"))?;
        assign_binding_var(raw, k, val)?;
    }
    Ok(())
}

fn parse_kit_or_env_binding(text: &str) -> Result<RawBinding, String> {
    let mut raw = RawBinding::default();
    let mcp = text
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("{\"mcpServers\":"));
    let exported = seat_export_lines(text);
    let names_seat = exported
        .iter()
        .any(|rest| rest.contains("ONEIRON_DOOR=") || rest.contains("ONEIRON_AS="));
    if mcp.is_none() && !names_seat {
        parse_plain_env_lines(text, &mut raw)?;
        return Ok(raw);
    }
    if let Some(line) = mcp {
        apply_mcp_server_line(&mut raw, line)?;
    }
    for rest in exported {
        parse_lexical_assignments(rest, &mut raw)?;
    }
    Ok(raw)
}

/// Every `export` line of a kit that names a seat variable (an `ONEIRON_` one), in file order:
/// the variables may share one line or take one line each, and an earlier line hides no later
/// one. Each is parsed whole and strictly. An `export` that names none (another tool's, such as a
/// builder's `M2_TABLE_EXPORT`) is not the seat's and is skipped.
fn seat_export_lines(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim)
        .filter_map(|l| l.strip_prefix("export "))
        .filter(|rest| rest.contains("ONEIRON_"))
        .collect()
}

fn parse_plain_env_lines(text: &str, raw: &mut RawBinding) -> Result<(), String> {
    let mut found_any = false;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let body = line.strip_prefix("export ").unwrap_or(line);
        parse_lexical_assignments(body, raw)?;
        found_any = true;
    }
    if !found_any {
        return Err("binding contains no recognized local seat definition".into());
    }
    Ok(())
}

fn apply_mcp_server_line(raw: &mut RawBinding, line: &str) -> Result<(), String> {
    let val: Value = serde_json::from_str(line)
        .map_err(|e| format!("kit mcpServers line does not parse: {e}"))?;
    let server = val
        .pointer("/mcpServers/oneiron")
        .and_then(Value::as_object)
        .ok_or_else(|| "kit mcpServers line missing oneiron entry".to_string())?;
    let cmd = server
        .get("command")
        .and_then(Value::as_str)
        .ok_or_else(|| "kit mcpServers.oneiron missing command".to_string())?;
    if cmd == "ssh" || cmd == "bash" || cmd == "sh" {
        return Err("remote SSH mcpServers entry is not a local binding".into());
    }
    raw.program = Some(cmd.to_string());
    if let Some(key_dir) = find_as_arg(server.get("args")) {
        assign_binding_var(raw, "ONEIRON_AS", key_dir)?;
    }
    if let Some(env_obj) = server.get("env").and_then(Value::as_object) {
        apply_env_map(raw, env_obj)?;
    }
    Ok(())
}

fn find_as_arg(args: Option<&Value>) -> Option<&str> {
    args?.as_array()?.windows(2).find_map(|pair| {
        if pair[0].as_str() == Some("--as") {
            pair[1].as_str()
        } else {
            None
        }
    })
}

/// Strictly lexical parser for `KEY=VALUE` pairs (no shell evaluation, no expansion).
fn parse_lexical_assignments(line: &str, raw: &mut RawBinding) -> Result<(), String> {
    for token in tokenize_static_words(line)? {
        let Some((key, val)) = token.split_once('=') else {
            return Err("invalid binding assignment syntax".into());
        };
        assign_binding_var(raw, key, val)?;
    }
    Ok(())
}

fn tokenize_static_words(line: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c == ' ' || c == '\t' {
            chars.next();
            continue;
        }
        words.push(read_static_word(&mut chars)?);
    }
    Ok(words)
}

fn read_static_word(chars: &mut Peekable<Chars<'_>>) -> Result<String, String> {
    let mut word = String::new();
    while let Some(&ch) = chars.peek() {
        match ch {
            ' ' | '\t' => break,
            '\'' => read_single_quoted(chars, &mut word)?,
            '"' => read_double_quoted(chars, &mut word)?,
            '\\' => read_escaped_char(chars, &mut word)?,
            c if is_shell_meta(c) => {
                return Err("shell metacharacter is forbidden in binding".into());
            }
            _ => {
                chars.next();
                word.push(ch);
            }
        }
    }
    Ok(word)
}

fn is_shell_meta(c: char) -> bool {
    matches!(
        c,
        '$' | '`' | ';' | '|' | '&' | '(' | ')' | '<' | '>' | '\n' | '\r' | '\0'
    )
}

fn read_single_quoted(chars: &mut Peekable<Chars<'_>>, out: &mut String) -> Result<(), String> {
    chars.next();
    for q in chars.by_ref() {
        if q == '\'' {
            return Ok(());
        }
        out.push(q);
    }
    Err("unterminated single quote in binding".into())
}

fn read_double_quoted(chars: &mut Peekable<Chars<'_>>, out: &mut String) -> Result<(), String> {
    chars.next();
    while let Some(q) = chars.next() {
        if q == '"' {
            return Ok(());
        }
        if q == '$' || q == '`' {
            return Err("shell expansion is forbidden in binding".into());
        }
        if q == '\\' {
            let next = chars
                .next()
                .ok_or_else(|| "dangling escape in binding".to_string())?;
            out.push(next);
        } else {
            out.push(q);
        }
    }
    Err("unterminated double quote in binding".into())
}

fn read_escaped_char(chars: &mut Peekable<Chars<'_>>, out: &mut String) -> Result<(), String> {
    chars.next();
    let next = chars
        .next()
        .ok_or_else(|| "dangling escape in binding".to_string())?;
    if next == '\n' || next == '\r' || next == '\0' {
        return Err("control character escape forbidden in binding".into());
    }
    out.push(next);
    Ok(())
}

fn assign_binding_var(raw: &mut RawBinding, key: &str, val: &str) -> Result<(), String> {
    let slot = match key {
        "ONEIRON_PROGRAM" => &mut raw.program,
        "ONEIRON_DOOR" => &mut raw.door,
        "ONEIRON_AS" => &mut raw.as_dir,
        "ONEIRON_PLACE" => &mut raw.place,
        "ONEIRON_ROOM" => &mut raw.room,
        "ONEIRON_TABLE" => &mut raw.table,
        "ONEIRON_HARNESS" => &mut raw.harness,
        "ONEIRON_MODEL" => &mut raw.model,
        "ONEIRON_REPLY_BUDGET" => return Ok(()),
        other => return Err(format!("unexpected variable '{other}' in binding")),
    };
    if let Some(prev) = slot
        && prev != val
    {
        return Err(format!("conflicting values for {key} in binding"));
    }
    *slot = Some(val.to_string());
    Ok(())
}

fn validate_program(raw: Option<&str>) -> Result<PathBuf, String> {
    let candidate = match raw {
        Some(p) => check_clean_absolute(p, "binding program")?,
        None => std::env::current_exe()
            .map_err(|e| format!("cannot locate current executable: {e}"))?
            .with_file_name("oneiron"),
    };
    let meta = fs::metadata(&candidate)
        .map_err(|e| format!("seat program {} not accessible: {e}", candidate.display()))?;
    if !meta.is_file() || meta.permissions().mode() & 0o111 == 0 {
        return Err(format!(
            "seat program {} is not an executable file",
            candidate.display()
        ));
    }
    let name = candidate
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "seat program has non-UTF-8 file name".to_string())?;
    if FORBIDDEN_PROGRAMS.contains(&name) {
        return Err(format!(
            "seat program must not be a shell or wrapper: {name}"
        ));
    }
    Ok(candidate)
}

fn validate_key_dir(raw: Option<&str>) -> Result<PathBuf, String> {
    let raw = raw.ok_or_else(|| "binding is missing ONEIRON_AS".to_string())?;
    let path = check_clean_absolute(raw, "ONEIRON_AS")?;
    check_protected_dir(&path, "ONEIRON_AS")?;
    if path.join("door").exists() {
        return Err(format!(
            "ONEIRON_AS {} appears to be an Owner keys folder (contains door socket)",
            path.display()
        ));
    }
    Ok(path)
}

fn validate_place(raw: Option<&str>, name: &str) -> Result<String, String> {
    let raw = raw.ok_or_else(|| format!("binding is missing {name}"))?;
    let trimmed = check_single_line_printable(raw, name)?;
    serde_json::from_str::<Place>(&trimmed)
        .map_err(|e| format!("{name} is not valid Place JSON: {e}"))?;
    Ok(trimmed)
}

fn validate_room(raw: Option<&str>) -> Result<String, String> {
    let raw = raw.ok_or_else(|| "binding is missing ONEIRON_ROOM".to_string())?;
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("ONEIRON_ROOM is empty or invalid".into());
    }
    let bytes = hex::decode_vec_any_case(trimmed)
        .ok_or_else(|| "ONEIRON_ROOM is not valid hex".to_string())?;
    Id::from_stored(&bytes).ok_or_else(|| "ONEIRON_ROOM is not a valid room Id".to_string())?;
    // The canonical lowercase form: the one the door's forms take and `oneiron hook end` names.
    Ok(hex::encode(&bytes))
}

fn validate_seats_door(raw: Option<&str>, key_dir: &Path) -> Result<PathBuf, String> {
    let raw = raw.ok_or_else(|| "binding is missing ONEIRON_DOOR".to_string())?;
    let door = check_clean_absolute(raw, "ONEIRON_DOOR")?;
    let meta = fs::symlink_metadata(&door)
        .map_err(|e| format!("ONEIRON_DOOR {} not accessible: {e}", door.display()))?;
    if meta.file_type().is_symlink() || !meta.file_type().is_socket() {
        return Err(format!(
            "ONEIRON_DOOR {} must be a direct Unix socket (not a symlink or file)",
            door.display()
        ));
    }
    reject_owner_door_path(&door, key_dir)?;
    probe_seats_side(&door)?;
    Ok(door)
}

fn reject_owner_door_path(door: &Path, key_dir: &Path) -> Result<(), String> {
    let parent = door
        .parent()
        .ok_or_else(|| format!("ONEIRON_DOOR {} has no parent directory", door.display()))?;
    if door.starts_with(key_dir) {
        return Err("ONEIRON_DOOR must not lie inside the key folder".into());
    }
    let canon_parent = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
    if has_keystore_marker(parent) || has_keystore_marker(&canon_parent) {
        return Err(format!(
            "ONEIRON_DOOR {} lies inside a keystore folder (Owner's side is forbidden)",
            door.display()
        ));
    }
    let file_name = door
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let parent_name = parent
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    if file_name == "door" && (parent_name == "keys" || parent_name.ends_with(".keys")) {
        return Err(format!(
            "ONEIRON_DOOR {} names an Owner-side door path",
            door.display()
        ));
    }
    Ok(())
}

fn has_keystore_marker(dir: &Path) -> bool {
    KEYSTORE_FILES
        .iter()
        .any(|marker| dir.join(marker).exists())
}

/// Proves the socket is the seats' side: `seal_row` with empty params is refused immediately with
/// `host.door_not_the_owners_side` on the seats' side and fails param parsing (-32602, touching no
/// Gate state) on a disguised Owner's side. Never runs if [`reject_owner_door_path`] already failed.
fn probe_seats_side(door: &Path) -> Result<(), String> {
    let mut stream = UnixStream::connect(door)
        .map_err(|e| format!("cannot connect to seats door {}: {e}", door.display()))?;
    let _ = stream.set_read_timeout(Some(DOOR_PROBE_TIMEOUT));
    let _ = stream.set_write_timeout(Some(DOOR_PROBE_TIMEOUT));
    let probe = r#"{"jsonrpc":"2.0","id":1,"method":"seal_row","params":{}}"#;
    stream
        .write_all(format!("{probe}\n").as_bytes())
        .map_err(|e| format!("seats door probe write failed: {e}"))?;
    let mut line = String::new();
    BufReader::new(stream)
        .read_line(&mut line)
        .map_err(|e| format!("seats door probe read failed: {e}"))?;
    let reply: Value = serde_json::from_str(line.trim())
        .map_err(|e| format!("seats door probe reply is not JSON: {e}"))?;
    let word = reply.pointer("/error/data/word").and_then(Value::as_str);
    if word != Some(NOT_THE_OWNERS_SIDE) {
        return Err(format!(
            "ONEIRON_DOOR {} is not a seats-side door (expected {NOT_THE_OWNERS_SIDE})",
            door.display()
        ));
    }
    Ok(())
}

fn resolve_codex_dir(
    binding: &ValidatedBinding,
    explicit: Option<&Path>,
) -> Result<PathBuf, String> {
    if let Some(dir) = explicit {
        return Ok(dir.to_path_buf());
    }
    let workspace = if binding.binding_dir.file_name().and_then(|n| n.to_str()) == Some(".oneiron")
    {
        binding
            .binding_dir
            .parent()
            .ok_or_else(|| "binding .oneiron directory has no workspace parent".to_string())?
    } else {
        binding.binding_dir.as_path()
    };
    Ok(workspace.join(".codex"))
}

fn emit_hooks(binding: &ValidatedBinding, codex_dir: &Path) -> Result<PathBuf, String> {
    let exe = fs::canonicalize(
        std::env::current_exe().map_err(|e| format!("cannot locate company_codex binary: {e}"))?,
    )
    .map_err(|e| format!("cannot canonicalize company_codex binary: {e}"))?;
    ensure_output_dir(codex_dir)?;
    let hooks_path = codex_dir.join("hooks.json");
    let (mut root, existing_mode) = read_existing_hooks(&hooks_path)?;
    merge_hooks_config(&mut root, &exe, &binding.binding_path)?;
    let mut rendered = serde_json::to_string_pretty(&root)
        .map_err(|e| format!("cannot serialize hooks.json: {e}"))?;
    rendered.push('\n');
    atomic_write_file(
        &hooks_path,
        rendered.as_bytes(),
        existing_mode.unwrap_or(0o600),
    )?;
    Ok(hooks_path)
}

fn ensure_output_dir(dir: &Path) -> Result<(), String> {
    match fs::symlink_metadata(dir) {
        Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => Ok(()),
        Ok(_) => Err(format!(
            "codex directory {} is a symlink or not a directory",
            dir.display()
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::create_dir_all(dir)
            .map_err(|err| format!("cannot create codex directory {}: {err}", dir.display())),
        Err(e) => Err(format!(
            "cannot inspect codex directory {}: {e}",
            dir.display()
        )),
    }
}

fn read_existing_hooks(path: &Path) -> Result<(Value, Option<u32>), String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok((json!({}), None)),
        Err(e) => Err(format!("cannot inspect {}: {e}", path.display())),
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(format!(
                    "{} must be a regular file (not a symlink)",
                    path.display()
                ));
            }
            let mode = meta.mode() & 0o777;
            let text = fs::read_to_string(path)
                .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            let val: Value = serde_json::from_str(&text)
                .map_err(|e| format!("existing {} is not valid JSON: {e}", path.display()))?;
            if !val.is_object() {
                return Err(format!("existing {} must be a JSON object", path.display()));
            }
            Ok((val, Some(mode)))
        }
    }
}

fn merge_hooks_config(root: &mut Value, exe: &Path, binding: &Path) -> Result<(), String> {
    let root_obj = root
        .as_object_mut()
        .ok_or_else(|| "hooks.json root must be a JSON object".to_string())?;
    let hooks_val = root_obj.entry("hooks").or_insert_with(|| json!({}));
    let hooks_obj = hooks_val
        .as_object_mut()
        .ok_or_else(|| "hooks.json 'hooks' field must be an object".to_string())?;
    for event in HOOK_EVENTS {
        let cmd = format_hook_command(exe, event, binding)?;
        let entry = hooks_obj.entry(event.as_str()).or_insert_with(|| json!([]));
        let groups = entry
            .as_array_mut()
            .ok_or_else(|| format!("hooks.json 'hooks.{}' must be an array", event.as_str()))?;
        strip_managed_hooks(groups, event);
        groups.push(json!({
            "hooks": [{
                "type": "command",
                "command": cmd,
                "timeout": HOOK_TIMEOUT_SECS
            }]
        }));
    }
    Ok(())
}

fn format_hook_command(exe: &Path, event: HookEvent, binding: &Path) -> Result<String, String> {
    let exe_str = exe
        .to_str()
        .ok_or_else(|| "company_codex path is not valid UTF-8".to_string())?;
    let binding_str = binding
        .to_str()
        .ok_or_else(|| "binding path is not valid UTF-8".to_string())?;
    Ok(format!(
        "{} hook {} --binding {}",
        format_arg_token(exe_str)?,
        event.as_str(),
        format_arg_token(binding_str)?
    ))
}

fn format_arg_token(raw: &str) -> Result<String, String> {
    if raw.is_empty() || raw.bytes().any(|b| b == 0 || b == b'\n' || b == b'\r') {
        return Err("path contains forbidden control characters".into());
    }
    let plain = raw.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-' | b':' | b'+' | b'@')
    });
    if plain {
        return Ok(raw.to_string());
    }
    Ok(format!("'{}'", raw.replace('\'', "'\\''")))
}

fn strip_managed_hooks(groups: &mut Vec<Value>, event: HookEvent) {
    let needle = format!(" hook {} --binding ", event.as_str());
    let mut kept = Vec::with_capacity(groups.len());
    for mut group in groups.drain(..) {
        let Some(hooks) = group.get_mut("hooks").and_then(Value::as_array_mut) else {
            kept.push(group);
            continue;
        };
        hooks.retain(|h| !is_managed_hook(h, &needle));
        if !hooks.is_empty() {
            kept.push(group);
        }
    }
    *groups = kept;
}

fn is_managed_hook(entry: &Value, needle: &str) -> bool {
    if entry.get("type").and_then(Value::as_str) != Some("command") {
        return false;
    }
    let Some(cmd) = entry.get("command").and_then(Value::as_str) else {
        return false;
    };
    cmd.contains("company_codex") && cmd.contains(needle)
}

fn read_stdin() -> Result<String, String> {
    let mut buf = String::new();
    io::stdin()
        .read_to_string(&mut buf)
        .map_err(|e| format!("failed reading stdin: {e}"))?;
    Ok(buf)
}

fn parse_event_input(event: HookEvent, raw: &str) -> Result<EventInput, String> {
    let val: Value = serde_json::from_str(raw.trim())
        .map_err(|e| format!("hook stdin must be valid JSON: {e}"))?;
    let obj = val
        .as_object()
        .ok_or_else(|| "hook stdin must be a JSON object".to_string())?;
    if let Some(name) = obj.get("hook_event_name").and_then(Value::as_str)
        && name != event.as_str()
    {
        return Err(format!(
            "hook_event_name '{name}' does not match invoked event '{}'",
            event.as_str()
        ));
    }
    let sid_raw = obj
        .get("session_id")
        .and_then(Value::as_str)
        .ok_or_else(|| "hook event JSON missing string 'session_id'".to_string())?;
    let session_id = SessionId::parse(sid_raw)?;
    let opt_str = |k: &str| obj.get(k).and_then(Value::as_str).map(str::to_string);
    Ok(EventInput {
        session_id,
        prompt: opt_str("prompt"),
        transcript_path: opt_str("transcript_path").filter(|s| !s.trim().is_empty()),
        source: opt_str("source"),
        turn_id: opt_str("turn_id"),
    })
}

fn handle_hook(
    event: HookEvent,
    binding: &ValidatedBinding,
    input: &EventInput,
) -> Result<(), String> {
    match event {
        HookEvent::SessionStart => handle_session_start(binding, input),
        HookEvent::UserPromptSubmit => handle_user_prompt_submit(binding, input),
        HookEvent::Stop => handle_stop(binding, input),
        HookEvent::SessionEnd => handle_session_end(binding, input),
    }
}

fn state_dir_for(binding: &ValidatedBinding) -> PathBuf {
    binding.binding_dir.join(STATE_DIR_NAME)
}

fn ensure_private_state_dir(binding: &ValidatedBinding) -> Result<PathBuf, String> {
    let dir = state_dir_for(binding);
    match fs::symlink_metadata(&dir) {
        Ok(_) => {
            check_protected_dir(&dir, "session state directory")?;
            Ok(dir)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            DirBuilder::new()
                .mode(0o700)
                .create(&dir)
                .map_err(|err| format!("cannot create state dir {}: {err}", dir.display()))?;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))
                .map_err(|err| format!("cannot set 0700 on {}: {err}", dir.display()))?;
            check_protected_dir(&dir, "session state directory")?;
            Ok(dir)
        }
        Err(e) => Err(format!("cannot inspect state dir {}: {e}", dir.display())),
    }
}

fn state_file_for(binding: &ValidatedBinding, session: &SessionId) -> PathBuf {
    state_dir_for(binding).join(format!("{}.json", session.hex_name()))
}

fn load_session_state(
    binding: &ValidatedBinding,
    session: &SessionId,
) -> Result<Option<SessionState>, String> {
    let dir = state_dir_for(binding);
    match fs::symlink_metadata(&dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot inspect state dir {}: {e}", dir.display())),
        Ok(_) => {
            check_protected_dir(&dir, "session state directory")?;
        }
    }
    let file = state_file_for(binding, session);
    match fs::symlink_metadata(&file) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot inspect state file {}: {e}", file.display())),
        Ok(_) => {
            check_protected_file(&file, "session state file")?;
        }
    }
    let text = fs::read_to_string(&file)
        .map_err(|e| format!("cannot read state file {}: {e}", file.display()))?;
    let state: SessionState = serde_json::from_str(&text)
        .map_err(|e| format!("corrupt session state {}: {e}", file.display()))?;
    verify_state_matches_binding(&state, binding, session)?;
    Ok(Some(state))
}

fn verify_state_matches_binding(
    state: &SessionState,
    binding: &ValidatedBinding,
    session: &SessionId,
) -> Result<(), String> {
    if state.version != STATE_VERSION
        || state.session_id != session.as_str()
        || state.binding_fingerprint != binding.fingerprint
        || state.key_public != binding.key_public
        || state.room != binding.room
    {
        return Err("session state does not match protected binding identity".into());
    }
    Ok(())
}

fn new_session_state(
    binding: &ValidatedBinding,
    session: &SessionId,
    transcript_path: Option<String>,
) -> SessionState {
    SessionState {
        version: STATE_VERSION,
        session_id: session.as_str().to_string(),
        binding_fingerprint: binding.fingerprint.clone(),
        key_public: binding.key_public.clone(),
        room: binding.room.clone(),
        transcript_path,
        open_turn: None,
        closed_turns: Vec::new(),
        consumed_exchanges: 0,
    }
}

fn save_session_state(binding: &ValidatedBinding, state: &SessionState) -> Result<(), String> {
    let dir = ensure_private_state_dir(binding)?;
    let sid = SessionId::parse(&state.session_id)?;
    let file = dir.join(format!("{}.json", sid.hex_name()));
    let mut data = serde_json::to_string_pretty(state)
        .map_err(|e| format!("cannot encode session state: {e}"))?;
    data.push('\n');
    atomic_write_file(&file, data.as_bytes(), 0o600)
}

fn atomic_write_file(target: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("target {} has no parent directory", target.display()))?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let staged = parent.join(format!(".tmp.{}.{nanos}", std::process::id()));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(mode)
        .open(&staged)
        .map_err(|e| format!("cannot stage {}: {e}", target.display()))?;
    let result = file
        .write_all(bytes)
        .and_then(|()| file.set_permissions(fs::Permissions::from_mode(mode)))
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&staged, target));
    if let Err(e) = result {
        let _ = fs::remove_file(&staged);
        return Err(format!("cannot write {}: {e}", target.display()));
    }
    Ok(())
}

fn canonical_if_present(raw: &str) -> Result<String, String> {
    if raw.bytes().any(|b| b == 0 || b == b'\n' || b == b'\r') {
        return Err("transcript_path contains forbidden control characters".into());
    }
    let path = Path::new(raw);
    if let Ok(canon) = fs::canonicalize(path) {
        return Ok(canon.to_string_lossy().into_owned());
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name())
        && let Ok(canon_parent) = fs::canonicalize(parent)
    {
        return Ok(canon_parent.join(name).to_string_lossy().into_owned());
    }
    Ok(raw.to_string())
}

fn handle_session_start(binding: &ValidatedBinding, input: &EventInput) -> Result<(), String> {
    ensure_private_state_dir(binding)?;
    let incoming_tp = match input.transcript_path.as_deref() {
        Some(tp) => Some(canonical_if_present(tp)?),
        None => None,
    };
    let mut state = match load_session_state(binding, &input.session_id)? {
        Some(existing) => existing,
        None => new_session_state(binding, &input.session_id, incoming_tp.clone()),
    };
    bind_session_transcript(&mut state, incoming_tp)?;
    if input.source.as_deref() == Some("compact") {
        let out = run_oneiron(
            binding,
            &input.session_id,
            &["hook", "compact", "--session", input.session_id.as_str()],
            None,
        )?;
        if !out.stderr.trim().is_empty() {
            eprint!("{}", out.stderr);
        }
    }
    save_session_state(binding, &state)?;
    println!("{}", json!({"continue": true}));
    Ok(())
}

fn bind_session_transcript(
    state: &mut SessionState,
    incoming: Option<String>,
) -> Result<(), String> {
    let Some(tp) = incoming else {
        return Ok(());
    };
    match &state.transcript_path {
        Some(bound) if *bound != tp => {
            Err("SessionStart transcript_path conflicts with bound session transcript".into())
        }
        None => {
            state.transcript_path = Some(tp);
            Ok(())
        }
        Some(_) => Ok(()),
    }
}

fn handle_user_prompt_submit(binding: &ValidatedBinding, input: &EventInput) -> Result<(), String> {
    ensure_private_state_dir(binding)?;
    let mut state = match load_session_state(binding, &input.session_id)? {
        Some(existing) => existing,
        None => new_session_state(binding, &input.session_id, None),
    };
    if let Some(prev) = state.open_turn.take() {
        let log = session_log(&state, input.transcript_path.as_deref(), &input.session_id);
        close_turn_incomplete(
            binding,
            &input.session_id,
            &prev,
            "new prompt submitted before previous turn was closed",
            log.as_deref(),
        )?;
        state.closed_turns.push(prev.turn_id);
        save_session_state(binding, &state)?;
    }
    let prompt = input.prompt.clone().unwrap_or_default();
    // Where the rollout lies is marked with the opening, also before Codex has written it; whose it is is read when it
    // is handed over.
    let log = state.transcript_path.as_ref();
    let payload = json!({
        "hook_event_name": "UserPromptSubmit",
        "session_id": input.session_id.as_str(),
        "prompt": prompt,
        "session_log": log.or(input.transcript_path.as_ref()),
    })
    .to_string();
    let out = run_oneiron(
        binding,
        &input.session_id,
        &["hook", "start", "--session", input.session_id.as_str()],
        Some(&payload),
    )?;
    if !out.stderr.trim().is_empty() {
        eprint!("{}", out.stderr);
    }
    if !out.status_ok {
        return Err("oneiron hook start exited non-zero".into());
    }
    rebind_open_mark_harness(&binding.key_dir, &input.session_id);
    let turn_id = find_opened_turn_id(binding, &input.session_id, &state.closed_turns)?;
    state.open_turn = Some(OpenTurn {
        turn_id,
        prompt,
        codex_turn_id: input.turn_id.clone(),
    });
    save_session_state(binding, &state)?;
    let reply = json!({
        "continue": true,
        "hookSpecificOutput": {
            "hookEventName": "UserPromptSubmit",
            "additionalContext": out.stdout.trim_end_matches('\n'),
        }
    });
    println!("{reply}");
    Ok(())
}

fn handle_stop(binding: &ValidatedBinding, input: &EventInput) -> Result<(), String> {
    let Some(mut state) = load_session_state(binding, &input.session_id)? else {
        println!("{}", json!({"continue": true}));
        return Ok(());
    };
    let Some(open) = state.open_turn.clone() else {
        println!("{}", json!({"continue": true}));
        return Ok(());
    };
    match verify_transcript(
        &state,
        input.transcript_path.as_deref(),
        &input.session_id,
        &open,
    ) {
        TranscriptOutcome::Matched {
            said,
            exchange_count,
            bound_path,
        } => {
            complete_opened_turn(binding, &input.session_id, &open, &said, &bound_path)?;
            state.open_turn = None;
            state.consumed_exchanges = exchange_count;
            state.closed_turns.push(open.turn_id);
            if state.transcript_path.is_none() {
                state.transcript_path = Some(bound_path);
            }
            save_session_state(binding, &state)?;
        }
        TranscriptOutcome::Unconfirmed { reason, foreign } => {
            let kind = if foreign {
                "rejected foreign transcript"
            } else {
                "transcript not confirmed"
            };
            eprintln!("company_codex: {kind}: {reason}");
            let named = input.transcript_path.as_deref().filter(|_| !foreign);
            let log = session_log(&state, named, &input.session_id);
            close_turn_incomplete(binding, &input.session_id, &open, &reason, log.as_deref())?;
            state.open_turn = None;
            state.closed_turns.push(open.turn_id);
            save_session_state(binding, &state)?;
        }
    }
    println!("{}", json!({"continue": true}));
    Ok(())
}

fn handle_session_end(binding: &ValidatedBinding, input: &EventInput) -> Result<(), String> {
    let Some(mut state) = load_session_state(binding, &input.session_id)? else {
        println!("{}", json!({"continue": true}));
        return Ok(());
    };
    let log = session_log(&state, input.transcript_path.as_deref(), &input.session_id);
    if let Some(open) = state.open_turn.take() {
        close_turn_incomplete(
            binding,
            &input.session_id,
            &open,
            "session ended while turn was still open",
            log.as_deref(),
        )?;
        state.closed_turns.push(open.turn_id);
        save_session_state(binding, &state)?;
    } else if let Some(log) = &log {
        hand_over_log(binding, &input.session_id, log);
    }
    let file = state_file_for(binding, &input.session_id);
    if let Err(e) = fs::remove_file(&file)
        && e.kind() != io::ErrorKind::NotFound
    {
        return Err(format!(
            "cannot release session state {}: {e}",
            file.display()
        ));
    }
    println!("{}", json!({"continue": true}));
    Ok(())
}

/// The rollout of `session` for the vault's import, when what stands in it says it is this session's: the one bound to
/// the session, else the one its event names. Codex may still be writing its last line, which then says nothing.
fn session_log(
    state: &SessionState,
    event_path: Option<&str>,
    session: &SessionId,
) -> Option<String> {
    let chosen = state.transcript_path.as_deref().or(event_path)?;
    let canon = fs::canonicalize(chosen).ok().filter(|p| p.is_file())?;
    let text = fs::read(&canon).ok()?;
    let lines = text.split(|b| *b == b'\n');
    let records: Vec<Value> = lines
        .filter_map(|line| serde_json::from_slice(line).ok())
        .collect();
    verify_transcript_session(&records, session).ok()?;
    Some(canon.to_string_lossy().into_owned())
}

/// The session's last hook gives the seat the rollout as it stands, before the state that knows it is released: the
/// end of its last turn was before its last lines. A vault that does not take it holds nothing up; the seat marks it.
fn hand_over_log(binding: &ValidatedBinding, session: &SessionId, log: &str) {
    let payload = json!({"session_id": session.as_str(), "session_log": log}).to_string();
    let args = ["hook", "end", "--session", session.as_str()];
    match run_oneiron(binding, session, &args, Some(&payload)) {
        Ok(out) => eprint!("{}", out.stderr),
        Err(e) => eprintln!("company_codex: the session's log is not handed over: {e}"),
    }
}

fn run_oneiron(
    binding: &ValidatedBinding,
    session: &SessionId,
    args: &[&str],
    stdin_text: Option<&str>,
) -> Result<RunOutput, String> {
    let mut cmd = Command::new(&binding.program);
    cmd.env_clear();
    for (k, v) in binding.env_pairs(session) {
        cmd.env(k, v);
    }
    cmd.arg("--as").arg(&binding.key_dir).args(args);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd.stdin(if stdin_text.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    let mut child = cmd.spawn().map_err(|e| {
        format!(
            "failed spawning seat program {}: {e}",
            binding.program.display()
        )
    })?;
    if let Some(payload) = stdin_text
        && let Some(mut pipe) = child.stdin.take()
    {
        pipe.write_all(payload.as_bytes())
            .map_err(|e| format!("failed writing stdin to seat program: {e}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("failed waiting for seat program: {e}"))?;
    Ok(RunOutput {
        status_ok: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

fn call_seat_verb(
    binding: &ValidatedBinding,
    session: &SessionId,
    verb: &str,
    args_json: &str,
) -> Result<Value, String> {
    let out = run_oneiron(
        binding,
        session,
        &["call", verb, "--place", &binding.place, args_json],
        None,
    )?;
    if !out.status_ok {
        return Err(format!("{verb} failed: {}", out.stderr.trim()));
    }
    let reply: Value = serde_json::from_str(out.stdout.trim())
        .map_err(|e| format!("{verb} returned non-JSON output: {e}"))?;
    if reply.get("answer").and_then(Value::as_str) != Some("done") {
        return Err(format!("{verb} did not answer done: {reply}"));
    }
    Ok(reply)
}

fn find_opened_turn_id(
    binding: &ValidatedBinding,
    session: &SessionId,
    closed_turns: &[String],
) -> Result<String, String> {
    let args = json!({
        "room": binding.room,
        "after": null,
        "rows": 16,
        "order": "NewestFirst"
    })
    .to_string();
    let reply = call_seat_verb(binding, session, "talk.read.room", &args)?;
    let me = reply.pointer("/receipt/actor/id").and_then(Value::as_str);
    let took = doors_taken_in_mark(&binding.key_dir, session);
    let turns = reply
        .pointer("/output/turns")
        .and_then(Value::as_array)
        .ok_or_else(|| "talk.read.room returned no turns array".to_string())?;
    turns
        .iter()
        .find_map(|turn| matching_opened_turn_id(turn, me, session, &took, closed_turns))
        .ok_or_else(|| "hook start did not open a matching Incomplete turn in the room".into())
}

fn matching_opened_turn_id(
    turn: &Value,
    me: Option<&str>,
    session: &SessionId,
    took: &[String],
    closed_turns: &[String],
) -> Option<String> {
    let tid = turn.get("turn").and_then(Value::as_str)?;
    if closed_turns.iter().any(|c| c == tid) {
        return None;
    }
    if turn.get("end").and_then(Value::as_str) != Some("Incomplete") || turn_is_unkept(turn) {
        return None;
    }
    if me.is_some() && turn.pointer("/row/author").and_then(Value::as_str) != me {
        return None;
    }
    let whole = turn_whole_text(turn);
    if !whole.starts_with(OPENED) {
        return None;
    }
    let turn_session = session_line_in_opening(&whole)?;
    let matches = turn_session == session.as_str() || took.iter().any(|d| d == &turn_session);
    matches.then(|| tid.to_string())
}

fn turn_whole_text(turn: &Value) -> String {
    turn.get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| m.get("text").and_then(Value::as_str))
        .collect()
}

fn turn_is_unkept(turn: &Value) -> bool {
    turn.get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| m.get("text").and_then(Value::as_str))
        .any(closes)
}

fn session_line_in_opening(text: &str) -> Option<String> {
    text.lines()
        .skip(1)
        .find_map(|l| l.strip_prefix("session: "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn doors_taken_in_mark(key_dir: &Path, session: &SessionId) -> Vec<String> {
    let file = key_dir.join(OPEN_TURNS).join(session.hex_name());
    let Ok(text) = fs::read_to_string(file) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("took "))
        .map(str::to_string)
        .collect()
}

fn complete_opened_turn(
    binding: &ValidatedBinding,
    session: &SessionId,
    open: &OpenTurn,
    said: &str,
    log: &str,
) -> Result<(), String> {
    let payload = json!({
        "asked": open.prompt,
        "said": said,
        "session_id": session.as_str(),
        "session_log": log,
    })
    .to_string();
    let out = run_oneiron(
        binding,
        session,
        &["hook", "end", "--session", session.as_str()],
        Some(&payload),
    )?;
    if !out.stderr.trim().is_empty() {
        eprint!("{}", out.stderr);
    }
    if !out.status_ok {
        return Err("oneiron hook end exited non-zero".into());
    }
    let expected = format!("kept turn {} in room {}", open.turn_id, binding.room);
    if !out.stdout.lines().any(|l| l.trim() == expected) {
        return Err(format!(
            "hook end did not confirm exact opening {} (stdout: {})",
            open.turn_id,
            out.stdout.trim()
        ));
    }
    confirm_turn_end(binding, session, &open.turn_id, "Complete")
}

fn confirm_turn_end(
    binding: &ValidatedBinding,
    session: &SessionId,
    turn_id: &str,
    want: &str,
) -> Result<(), String> {
    let args = json!({"room": binding.room, "turn": turn_id}).to_string();
    let reply = call_seat_verb(binding, session, "talk.read.turn", &args)?;
    let end = reply
        .pointer("/output/turn/end")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if end != want {
        return Err(format!("turn {turn_id} is '{end}', expected '{want}'"));
    }
    Ok(())
}

fn close_turn_incomplete(
    binding: &ValidatedBinding,
    session: &SessionId,
    open: &OpenTurn,
    reason: &str,
    log: Option<&str>,
) -> Result<(), String> {
    let payload = json!({
        "asked": open.prompt,
        "unread": reason,
        "session_id": session.as_str(),
        "session_log": log,
    })
    .to_string();
    let out = run_oneiron(
        binding,
        session,
        &["hook", "end", "--session", session.as_str()],
        Some(&payload),
    )?;
    if !out.stderr.trim().is_empty() {
        eprint!("{}", out.stderr);
    }
    if !out.status_ok {
        return Err("oneiron hook end (Incomplete) exited non-zero".into());
    }
    let expected = format!(
        "turn {} in room {} is kept NOT Complete",
        open.turn_id, binding.room
    );
    if !out.stderr.contains(&expected) {
        return Err(format!(
            "hook end did not confirm Incomplete close of opening {}",
            open.turn_id
        ));
    }
    confirm_turn_end(binding, session, &open.turn_id, "Incomplete")
}

/// Updates `harness <pid/start>` in `sessions-open/<hex>` from this short-lived hook binary to
/// the live parent harness process so MCP servers in the same Codex session recognize the open turn.
fn rebind_open_mark_harness(key_dir: &Path, session: &SessionId) {
    let file = key_dir.join(OPEN_TURNS).join(session.hex_name());
    let Ok(text) = fs::read_to_string(&file) else {
        return;
    };
    let mine = process_lineage();
    let Some(self_id) = mine.first() else {
        return;
    };
    let Some(parent_harness) = mine.iter().skip(1).find(|p| !is_short_runner(p)) else {
        return;
    };
    let old_line = format!("harness {self_id}");
    let new_line = format!("harness {parent_harness}");
    if !text.lines().any(|l| l.trim() == old_line) {
        return;
    }
    let updated: String = text
        .lines()
        .map(|l| {
            if l.trim() == old_line {
                new_line.as_str()
            } else {
                l
            }
        })
        .map(|l| format!("{l}\n"))
        .collect();
    let _ = atomic_write_file(&file, updated.as_bytes(), 0o600);
}

fn process_lineage() -> Vec<String> {
    let mut out = Vec::new();
    let mut pid = std::process::id();
    while pid > 1 && out.len() < 32 {
        let Some((parent, started)) = proc_parent_and_start(pid) else {
            break;
        };
        out.push(format!("{pid}/{started}"));
        pid = parent;
    }
    out
}

#[cfg(target_os = "linux")]
fn proc_parent_and_start(pid: u32) -> Option<(u32, String)> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let after = stat.rfind(')').map(|i| &stat[i + 1..])?;
    let fields: Vec<&str> = after.split_whitespace().collect();
    let parent = fields.get(1)?.parse().ok()?;
    let started = fields.get(19)?.to_string();
    Some((parent, started))
}

#[cfg(target_os = "macos")]
fn proc_parent_and_start(pid: u32) -> Option<(u32, String)> {
    let pid = i32::try_from(pid).ok()?;
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let size = size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: the buffer is one proc_bsdinfo, read only on a full return.
    let read = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    if read != size {
        return None;
    }
    // SAFETY: proc_pidinfo filled the whole record.
    let info = unsafe { info.assume_init() };
    let started = format!("{}.{}", info.pbi_start_tvsec, info.pbi_start_tvusec);
    Some((info.pbi_ppid, started))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn proc_parent_and_start(_: u32) -> Option<(u32, String)> {
    None
}

#[cfg(target_os = "linux")]
fn is_short_runner(process: &str) -> bool {
    let Some((pid, _)) = process.split_once('/') else {
        return false;
    };
    let Ok(cmdline) = fs::read(format!("/proc/{pid}/cmdline")) else {
        return false;
    };
    let args: Vec<String> = cmdline
        .split(|b| *b == 0)
        .filter(|a| !a.is_empty())
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    let Some((first, rest)) = args.split_first() else {
        return false;
    };
    short_runner_argv0(first, rest)
}

#[cfg(target_os = "macos")]
fn is_short_runner(process: &str) -> bool {
    let Some((pid, _)) = process.split_once('/') else {
        return false;
    };
    let Ok(pid) = pid.parse::<i32>() else {
        return false;
    };
    let mut path = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: proc_pidpath has the full writable path buffer.
    let len = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
    if len <= 0 || len as usize > path.len() {
        return false;
    }
    let exe = String::from_utf8_lossy(&path[..len as usize]);
    macos_arguments(pid).is_some_and(|args| short_runner_argv0(&exe, &args))
}

/// Arguments after argv[0]. KERN_PROCARGS2 starts with argc and the padded executable
/// path. Stop at argc: the environment follows the arguments in the same buffer.
#[cfg(target_os = "macos")]
fn macos_arguments(pid: i32) -> Option<Vec<String>> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    // SAFETY: sysconf takes only the selector.
    let mut size = usize::try_from(unsafe { libc::sysconf(libc::_SC_ARG_MAX) }).ok()?;
    let mut buf = vec![0u8; size];
    // SAFETY: mib and the output buffer are live for their stated lengths.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as u32,
            buf.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 {
        return None;
    }
    let (argc, rest) = buf.get(..size)?.split_first_chunk::<4>()?;
    let argc = usize::try_from(i32::from_ne_bytes(*argc)).ok()?;
    let padding = &rest[rest.iter().position(|&b| b == 0)?..];
    let argv = &padding[padding.iter().position(|&b| b != 0)?..];
    let args = argv
        .split(|&b| b == 0)
        .take(argc)
        .skip(1)
        .filter(|a| !a.is_empty())
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    Some(args)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn is_short_runner(_: &str) -> bool {
    false
}

fn short_runner_argv0(argv0: &str, args: &[String]) -> bool {
    let name = argv0
        .rsplit('/')
        .next()
        .unwrap_or(argv0)
        .trim_start_matches('-');
    match name {
        "sh" | "bash" | "dash" | "zsh" | "ksh" | "mksh" | "ash" | "fish" => args
            .iter()
            .take_while(|a| a.starts_with('-'))
            .any(|a| !a.starts_with("--") && a.contains('c')),
        "timeout" | "env" | "nice" | "nohup" | "stdbuf" | "setsid" => true,
        _ => false,
    }
}

fn verify_transcript(
    state: &SessionState,
    event_path: Option<&str>,
    session: &SessionId,
    open: &OpenTurn,
) -> TranscriptOutcome {
    let chosen = match (event_path, state.transcript_path.as_deref()) {
        (Some(p), _) => p,
        (None, Some(bound)) => bound,
        (None, None) => {
            return unconfirmed("missing transcript_path in Stop event", false);
        }
    };
    let (canon, text) = match read_bound_transcript_file(chosen, state.transcript_path.as_deref()) {
        Ok(pair) => pair,
        Err(outcome) => return outcome,
    };
    verify_transcript_text(&text, session, open, state.consumed_exchanges, canon)
}

fn read_bound_transcript_file(
    chosen: &str,
    bound: Option<&str>,
) -> Result<(String, String), TranscriptOutcome> {
    if chosen.bytes().any(|b| b == 0 || b == b'\n' || b == b'\r') {
        return Err(unconfirmed(
            "transcript_path contains forbidden control characters",
            false,
        ));
    }
    let path = Path::new(chosen);
    let meta = fs::symlink_metadata(path).map_err(|e| {
        unconfirmed(
            &format!("transcript {chosen} could not be read: {e}"),
            false,
        )
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(unconfirmed(
            &format!("transcript {chosen} is not a regular file"),
            false,
        ));
    }
    let canon = fs::canonicalize(path)
        .map(|c| c.to_string_lossy().into_owned())
        .map_err(|e| {
            unconfirmed(
                &format!("transcript {chosen} could not be resolved: {e}"),
                false,
            )
        })?;
    if let Some(bound_path) = bound
        && bound_path != canon
    {
        return Err(unconfirmed(
            &format!(
                "transcript path {chosen} does not match bound session transcript {bound_path}"
            ),
            true,
        ));
    }
    let text = fs::read_to_string(path).map_err(|e| {
        unconfirmed(
            &format!("transcript {chosen} could not be read: {e}"),
            false,
        )
    })?;
    Ok((canon, text))
}

fn unconfirmed(reason: &str, foreign: bool) -> TranscriptOutcome {
    TranscriptOutcome::Unconfirmed {
        reason: reason.to_string(),
        foreign,
    }
}

fn verify_transcript_text(
    text: &str,
    session: &SessionId,
    open: &OpenTurn,
    consumed_exchanges: usize,
    bound_path: String,
) -> TranscriptOutcome {
    let records = match parse_jsonl_records(text) {
        Ok(r) if !r.is_empty() => r,
        Ok(_) => return unconfirmed("transcript is empty", false),
        Err(e) => return unconfirmed(&format!("transcript is malformed: {e}"), false),
    };
    if let Err(why) = verify_transcript_session(&records, session) {
        return unconfirmed(&why, true);
    }
    let exchanges = extract_exchanges(&records);
    if exchanges.len() <= consumed_exchanges {
        return unconfirmed("transcript holds no new exchange for this open turn", false);
    }
    let last = &exchanges[exchanges.len() - 1];
    let said = last.said_parts.join("\n").trim().to_string();
    if said.is_empty() {
        return unconfirmed(
            "transcript holds no assistant response for this open turn",
            false,
        );
    }
    if !open.prompt.trim().is_empty() && flat(&last.asked) != flat(&open.prompt) {
        return unconfirmed(
            "transcript prompt does not match the opened turn prompt",
            false,
        );
    }
    TranscriptOutcome::Matched {
        said,
        exchange_count: exchanges.len(),
        bound_path,
    }
}

fn parse_jsonl_records(text: &str) -> Result<Vec<Value>, String> {
    let mut records = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let val: Value = serde_json::from_str(line)
            .map_err(|e| format!("line {} is not valid JSON: {e}", idx + 1))?;
        if !val.is_object() {
            return Err(format!("line {} is not a JSON object", idx + 1));
        }
        records.push(val);
    }
    Ok(records)
}

fn verify_transcript_session(records: &[Value], expected: &SessionId) -> Result<(), String> {
    let header_meta = find_header_meta_session(records);
    let row_sessions: Vec<&str> = records.iter().filter_map(record_row_session).collect();
    if let Some(meta_id) = header_meta {
        if meta_id != expected.as_str() {
            return Err(format!(
                "transcript belongs to session '{meta_id}', not '{}'",
                expected.as_str()
            ));
        }
        return check_row_sessions(&row_sessions, expected);
    }
    if row_sessions.is_empty() {
        return Err("transcript carries no session identity".into());
    }
    check_row_sessions(&row_sessions, expected)
}

fn find_header_meta_session(records: &[Value]) -> Option<&str> {
    for (idx, record) in records.iter().enumerate() {
        if let Some(id) = record_meta_session(record, idx == 0) {
            return Some(id);
        }
        if extract_record_message(record).is_some() {
            break;
        }
    }
    None
}

fn record_meta_session(record: &Value, is_first: bool) -> Option<&str> {
    let kind = record.get("type").and_then(Value::as_str);
    if kind == Some("session_meta") {
        return record
            .pointer("/payload/id")
            .or_else(|| record.pointer("/payload/session_id"))
            .and_then(Value::as_str);
    }
    if is_first && kind.is_none() {
        return record
            .get("id")
            .or_else(|| record.get("session_id"))
            .and_then(Value::as_str);
    }
    None
}

fn record_row_session(record: &Value) -> Option<&str> {
    record
        .get("session_id")
        .or_else(|| record.get("sessionId"))
        .and_then(Value::as_str)
}

fn check_row_sessions(row_sessions: &[&str], expected: &SessionId) -> Result<(), String> {
    if let Some(&bad) = row_sessions.iter().find(|&&s| s != expected.as_str()) {
        return Err(format!(
            "transcript belongs to session '{bad}', not '{}'",
            expected.as_str()
        ));
    }
    Ok(())
}

fn extract_exchanges(records: &[Value]) -> Vec<Exchange> {
    let mut exchanges: Vec<Exchange> = Vec::new();
    for record in records {
        let Some((is_user, text)) = extract_record_message(record) else {
            continue;
        };
        if is_user {
            push_user_message(&mut exchanges, text);
        } else {
            push_assistant_message(&mut exchanges, text);
        }
    }
    exchanges
}

fn push_user_message(exchanges: &mut Vec<Exchange>, text: String) {
    if let Some(last) = exchanges.last_mut()
        && last.said_parts.is_empty()
    {
        if flat(&last.asked) == flat(&text) {
            return;
        }
        if last.asked.contains(&text) {
            last.asked = text;
            return;
        }
    }
    exchanges.push(Exchange {
        asked: text,
        said_parts: Vec::new(),
    });
}

fn push_assistant_message(exchanges: &mut Vec<Exchange>, text: String) {
    let current = match exchanges.last_mut() {
        Some(ex) => ex,
        None => {
            exchanges.push(Exchange {
                asked: String::new(),
                said_parts: Vec::new(),
            });
            exchanges.last_mut().expect("just pushed")
        }
    };
    if current.said_parts.last().map(String::as_str) == Some(text.as_str()) {
        return;
    }
    current.said_parts.push(text);
}

fn extract_record_message(record: &Value) -> Option<(bool, String)> {
    match record.get("type").and_then(Value::as_str) {
        Some("response_item") => extract_codex_message(record.get("payload")?),
        Some("event_msg") => extract_codex_event(record.get("payload")?),
        Some("message") => extract_codex_message(record),
        Some("user") => extract_claude_user(record).map(|t| (true, t)),
        Some("assistant") => extract_claude_assistant(record).map(|t| (false, t)),
        _ => None,
    }
}

fn extract_codex_message(payload: &Value) -> Option<(bool, String)> {
    if payload.get("type").and_then(Value::as_str) != Some("message") {
        return None;
    }
    let role = payload.get("role").and_then(Value::as_str)?;
    let raw = extract_content_text(payload.get("content")?)?;
    match role {
        "user" => clean_user_text(&raw).map(|t| (true, t)),
        "assistant" => {
            let trimmed = raw.trim();
            (!trimmed.is_empty()).then(|| (false, trimmed.to_string()))
        }
        _ => None,
    }
}

fn extract_codex_event(payload: &Value) -> Option<(bool, String)> {
    match payload.get("type").and_then(Value::as_str)? {
        "user_message" => {
            if payload
                .get("kind")
                .and_then(Value::as_str)
                .is_some_and(|k| k != "plain")
            {
                return None;
            }
            let text = payload.get("message").and_then(Value::as_str)?;
            clean_user_text(text).map(|t| (true, t))
        }
        "agent_message" => {
            let text = payload.get("message").and_then(Value::as_str)?.trim();
            (!text.is_empty()).then(|| (false, text.to_string()))
        }
        "item_completed" => {
            let item = payload.get("item")?;
            let raw = extract_content_text(item.get("content")?)?;
            match item.get("type").and_then(Value::as_str)? {
                "UserMessage" => clean_user_text(&raw).map(|t| (true, t)),
                "AgentMessage" => {
                    let trimmed = raw.trim();
                    (!trimmed.is_empty()).then(|| (false, trimmed.to_string()))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn extract_claude_user(record: &Value) -> Option<String> {
    let content = record.pointer("/message/content")?;
    let raw = match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => {
            if parts
                .iter()
                .any(|p| p.get("type").and_then(Value::as_str) == Some("tool_result"))
            {
                return None;
            }
            let texts: Vec<&str> = parts
                .iter()
                .filter(|p| p.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|p| p.get("text").and_then(Value::as_str))
                .collect();
            texts.join("\n")
        }
        _ => return None,
    };
    clean_user_text(&raw)
}

fn extract_claude_assistant(record: &Value) -> Option<String> {
    let content = record.pointer("/message/content")?;
    let text = extract_content_text(content)?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn extract_content_text(content: &Value) -> Option<String> {
    match content {
        Value::String(s) => (!s.trim().is_empty()).then(|| s.trim().to_string()),
        Value::Array(blocks) => {
            let texts: Vec<&str> = blocks
                .iter()
                .filter(|b| {
                    matches!(
                        b.get("type").and_then(Value::as_str),
                        Some("input_text" | "output_text" | "text" | "Text")
                    )
                })
                .filter_map(|b| b.get("text").and_then(Value::as_str))
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .collect();
            (!texts.is_empty()).then(|| texts.join("\n"))
        }
        _ => None,
    }
}

fn clean_user_text(raw: &str) -> Option<String> {
    let mut text = raw.trim();
    for header in WRAPPER_HEADERS {
        if let Some(wrapped) = text.strip_prefix(header) {
            text = wrapped
                .split_once(REQUEST_HEADER)
                .map_or("", |(_, req)| req.trim());
            return (!text.is_empty()).then(|| text.to_string());
        }
    }
    if text.starts_with(AGENTS_INSTRUCTIONS_HEADER) {
        return None;
    }
    while let Some(rest) = strip_context_block(text) {
        text = rest.trim_start();
    }
    let text = text.trim_end();
    (!text.is_empty()).then(|| text.to_string())
}

fn strip_context_block(text: &str) -> Option<&str> {
    let rest = text.strip_prefix('<')?;
    let tag = CONTEXT_TAGS.iter().find(|tag| {
        rest.strip_prefix(**tag)
            .is_some_and(|after| after.starts_with(['>', ' ', '\n']))
    })?;
    let close = format!("</{tag}>");
    let end = text.find(&close)?;
    Some(&text[end + close.len()..])
}

fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn company_codex_short_runner_classifier_handles_shell_and_non_shell_argv0() {
        let command = ["-lc".to_string(), "run".to_string()];
        for shell in ["-bash", "/bin/zsh", "sh"] {
            assert!(short_runner_argv0(shell, &command));
            assert!(!short_runner_argv0(shell, &[]));
            assert!(!short_runner_argv0(shell, &["script".into(), "-c".into()]));
        }
        for runner in ["codex", "oneiron"] {
            assert!(!short_runner_argv0(runner, &command));
        }
        assert!(short_runner_argv0("/usr/bin/env", &[]));
    }

    #[test]
    fn cli_parses_emit_and_hook_variants() {
        let parse = |line: &str| {
            parse_cli(
                &line
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
            )
        };
        let at = |path: &str| Some(PathBuf::from(path));
        for (line, action) in [
            (
                "emit",
                CliAction::Emit {
                    binding: None,
                    codex_dir: None,
                },
            ),
            (
                "emit --codex-dir /c --binding=/k",
                CliAction::Emit {
                    binding: at("/k"),
                    codex_dir: at("/c"),
                },
            ),
            (
                "hook UserPromptSubmit --binding /k",
                CliAction::Hook {
                    event: HookEvent::UserPromptSubmit,
                    binding: "/k".into(),
                },
            ),
        ] {
            assert_eq!(parse(line).unwrap(), action, "{line}");
        }
        for line in ["hook Stop", "hook Unknown --binding /k"] {
            assert!(parse(line).is_err(), "{line}");
        }
    }

    /// A binding is words and nothing a shell would run, on this machine alone, and holds no key.
    #[test]
    fn lexical_binding_parser_rejects_shell_evaluation() {
        let mut raw = RawBinding::default();
        let line =
            "ONEIRON_DOOR='/tmp/a.seat' ONEIRON_ROOM=01ab ONEIRON_PLACE='{\"world\":\"01\"}'";
        parse_lexical_assignments(line, &mut raw).unwrap();
        let read = [&raw.door, &raw.room, &raw.place].map(|value| value.as_deref().unwrap());
        assert_eq!(read, ["/tmp/a.seat", "01ab", "{\"world\":\"01\"}"]);
        for evil in [
            "$(id)",
            "`id`",
            "/tmp/a;rm -rf /",
            "\"$(whoami)\"",
            "/tmp/a|cat",
        ] {
            assert!(
                parse_lexical_assignments(
                    &format!("ONEIRON_DOOR={evil}"),
                    &mut RawBinding::default()
                )
                .is_err(),
                "{evil}"
            );
        }
        let env = json!({"ONEIRON_DOOR": "/a.seat"});
        for bad in [
            format!(
                "SEAT = {}",
                json!({"program": "/bin/oneiron", "host": "vault-a", "env": env})
            ),
            json!({"program": "/bin/oneiron", "raw_key": "deadbeef", "env": env}).to_string(),
            format!("{RECOVERY_KIT_HEAD}\n{}", "0".repeat(64)),
        ] {
            assert!(parse_binding_text(&bad).is_err(), "{bad}");
        }
    }

    /// The hooks are put beside a person's own, once, however often.
    #[test]
    fn merge_hooks_preserves_unrelated_config_and_is_idempotent() {
        let theirs = |command: &str| json!({"hooks": [{"type": "command", "command": command}]});
        let before = json!({"customSetting": {"keep": true}, "hooks": {"PreToolUse": [theirs("/usr/bin/audit")], "Stop": [theirs("/bin/stop")]}});
        let mut doc = before.clone();
        for _again in 0..2 {
            merge_hooks_config(
                &mut doc,
                Path::new("/opt/company_codex"),
                Path::new("/ws/kit.txt"),
            )
            .unwrap();
        }
        assert_eq!(doc["customSetting"], before["customSetting"]);
        for (event, own) in [("PreToolUse", 1), ("Stop", 1)] {
            assert_eq!(
                doc["hooks"][event].as_array().unwrap()[..own],
                before["hooks"][event].as_array().unwrap()[..]
            );
        }
        for event in HOOK_EVENTS.map(|event| event.as_str()) {
            let command = format!("/opt/company_codex hook {event} --binding /ws/kit.txt");
            assert_eq!(
                doc["hooks"][event].to_string().matches(&command).count(),
                1,
                "{event}"
            );
        }
    }

    /// What was said is read from the session's own transcript, after its header, past the exchanges known before.
    #[test]
    fn transcript_verification_matches_own_session_and_rejects_foreign() {
        let session = SessionId::parse("s-1").unwrap();
        let open = OpenTurn {
            turn_id: "t1".into(),
            prompt: "audit the ledger".into(),
            codex_turn_id: None,
        };
        let line =
            |kind: &str, payload: Value| format!("{}\n", json!({"type": kind, "payload": payload}));
        let message = |role: &str, text: &str| {
            line(
                "response_item",
                json!({"type": "message", "role": role, "content": [{"type": "text", "text": text}]}),
            )
        };
        let event =
            |kind: &str, text: &str| line("event_msg", json!({"type": kind, "message": text}));
        let header = line("session_meta", json!({"id": "s-1"}));
        let talk = [
            message(
                "user",
                "<environment_context>ok</environment_context>\naudit the ledger",
            ),
            event("user_message", "audit the ledger"),
            event("agent_message", "12 rows"),
            message("assistant", "12 rows"),
        ]
        .concat();
        let whole = format!("{header}{talk}");
        let verify =
            |text: &str, known| verify_transcript_text(text, &session, &open, known, "/t".into());
        let matched = TranscriptOutcome::Matched {
            said: "12 rows".into(),
            exchange_count: 1,
            bound_path: "/t".into(),
        };
        assert_eq!(verify(&whole, 0), matched);
        for (text, known, foreign) in [
            (whole.replace("s-1", "s-2"), 0, true),
            (format!("{talk}{header}"), 0, true),
            (whole.clone(), 1, false),
            (format!("{whole}{{\"broken\": "), 0, false),
        ] {
            assert!(
                matches!(verify(&text, known), TranscriptOutcome::Unconfirmed { foreign: told, .. } if told == foreign),
                "{text}"
            );
        }
    }

    /// An event says its session and its prompt; nothing else in it is heard.
    #[test]
    fn event_input_ignores_override_fields_and_rejects_mismatched_event() {
        let input = json!({"session_id": "s-42", "hook_event_name": "UserPromptSubmit", "prompt": "do work", "ONEIRON_DOOR": "/evil", "binding": "/evil"}).to_string();
        let parsed = parse_event_input(HookEvent::UserPromptSubmit, &input).unwrap();
        assert_eq!(
            (parsed.session_id.as_str(), parsed.prompt.as_deref()),
            ("s-42", Some("do work"))
        );
        assert!(parse_event_input(HookEvent::Stop, &input).is_err());
    }

    /// A rollout of `session` in `dir`, whose last line Codex is still writing.
    fn rollout(dir: &Path, name: &str, session: &str) -> String {
        let meta = json!({"type": "session_meta", "payload": {"id": session}});
        let path = dir.join(name);
        fs::write(&path, format!("{meta}\n{{\"type\":\"resp")).unwrap();
        let path = fs::canonicalize(path).unwrap();
        path.to_string_lossy().into_owned()
    }

    /// A binding in `dir` whose program keeps the words and the input of its run, and then fails.
    fn recording_binding(dir: &Path) -> ValidatedBinding {
        let program = dir.join("seat-program");
        let ran = dir.join("ran").display().to_string();
        let keeps = format!("#!/bin/sh\n{{ echo \"$*\"; cat; echo; }} >>'{ran}'\nexit 1\n");
        fs::write(&program, keeps).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
        ValidatedBinding {
            binding_path: dir.join("kit.txt"),
            binding_dir: dir.to_path_buf(),
            program,
            door: dir.join("a.seat"),
            key_dir: dir.join("key"),
            key_public: "a public key".into(),
            place: "{}".into(),
            room: "r1".into(),
            table: None,
            harness: DEFAULT_HARNESS.into(),
            model: None,
            fingerprint: "f1".into(),
        }
    }

    #[test]
    fn a_session_log_is_its_own_rollout_and_never_another_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let sid = SessionId::parse("codex-session-1").unwrap();
        let own = rollout(dir.path(), "own.jsonl", sid.as_str());
        let foreign = rollout(dir.path(), "foreign.jsonl", "codex-session-OTHER");
        let binding = recording_binding(dir.path());
        let log = |bound: Option<&str>, named: Option<&str>| {
            let state = new_session_state(&binding, &sid, bound.map(str::to_string));
            session_log(&state, named, &sid)
        };
        assert_eq!(log(None, Some(&own)), Some(own.clone()));
        assert_eq!(log(Some(&own), Some(&foreign)), Some(own.clone()));
        for other in [Some(&*foreign), Some("/no/such/rollout.jsonl"), None] {
            assert_eq!(log(None, other), None);
            assert_eq!(log(other, Some(&own)), other.is_none().then(|| own.clone()));
        }
    }

    /// The words of the recording program's one run, and what it was handed.
    fn ran(dir: &Path) -> (String, Value) {
        let ran = fs::read_to_string(dir.join("ran")).unwrap();
        let (words, handed) = ran.split_once('\n').unwrap();
        (words.to_string(), serde_json::from_str(handed).unwrap())
    }

    /// A prompt's opening says where its rollout lies, by the event when no session start named it, and also before
    /// Codex has written it.
    #[test]
    fn a_prompt_says_where_its_rollout_lies() {
        let dir = tempfile::tempdir().unwrap();
        let binding = recording_binding(dir.path());
        let log = dir.path().join("rollout-not-yet.jsonl");
        let event =
            json!({"session_id": "codex-session-1", "prompt": "count", "transcript_path": log});
        let input = parse_event_input(HookEvent::UserPromptSubmit, &event.to_string()).unwrap();
        assert!(handle_user_prompt_submit(&binding, &input).is_err());
        let (words, handed) = ran(dir.path());
        assert!(
            words.ends_with("hook start --session codex-session-1"),
            "{words}"
        );
        assert_eq!(handed["session_log"], json!(log));
    }

    /// The last hook hands the rollout over with nothing of a turn, while the state that names it still stands, and a
    /// seat that does not take it holds up neither the harness nor the release.
    #[test]
    fn session_end_hands_the_rollout_over_and_releases_the_state() {
        let dir = tempfile::tempdir().unwrap();
        let sid = SessionId::parse("codex-session-1").unwrap();
        let own = rollout(dir.path(), "own.jsonl", sid.as_str());
        let binding = recording_binding(dir.path());
        let state = new_session_state(&binding, &sid, Some(own.clone()));
        save_session_state(&binding, &state).unwrap();
        let event = json!({"session_id": sid.as_str(), "hook_event_name": "SessionEnd"});
        let input = parse_event_input(HookEvent::SessionEnd, &event.to_string()).unwrap();
        handle_session_end(&binding, &input).unwrap();
        let (words, handed) = ran(dir.path());
        assert!(
            words.ends_with("hook end --session codex-session-1"),
            "{words}"
        );
        assert_eq!(
            handed,
            json!({"session_id": sid.as_str(), "session_log": own})
        );
        assert!(load_session_state(&binding, &sid).unwrap().is_none());
    }
}
