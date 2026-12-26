//! Pure session adapter selection, identity resolution, delta selection (`ImportBody::session_delta`),
//! metadata extraction, and scan-clean span marker mapping. No Store or Gate calls.

use crate::forms::Format;
use crate::history::{self, HistoryFile};
use crate::ingest_error::{IngestError, IngestResult};
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::Id;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The five supported coding-agent harnesses.
pub const HARNESSES: [&str; 5] = ["claude-code", "codex", "cursor", "copilot", "antigravity"];

/// Resolved canonical session identity for `talk.session.ingest`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedSession {
    pub source: String,
    pub native_session: String,
    pub root: Option<String>,
    pub parent_session: Option<String>,
    pub parent_message_id: Option<String>,
    pub parent_spawn_id: Option<String>,
}

/// Gate-supplied metadata for one matched Secret span (zero plaintext bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IngressSpanInfo {
    pub reference: Id,
    pub offset: u64,
    pub raw_length: u64,
    pub decoded_length: u64,
    pub outer_decoded_length: Option<u64>,
    pub marker: String,
}

/// Collected `SealedSpan` fields ready for `talk.session.ingest`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectedSpan {
    pub reference: Id,
    pub offset: u64,
    pub length: u64,
    pub fields: Vec<(String, u64, u64)>,
}

/// Splits a raw `file_stem` (which may carry a helper path like `<parent>/subagents/<agent>` or
/// `<parent>/<agent>`) and optional explicit `parent` into a [`HistoryFile`] without dropping the
/// helper parent.
pub fn history_file_of(raw_stem: &str, explicit_parent: Option<&str>) -> HistoryFile {
    if let Some(parent) = explicit_parent.filter(|p| !p.is_empty()) {
        return HistoryFile {
            stem: raw_stem.to_owned(),
            parent: Some(parent.to_owned()),
        };
    }
    let normalized = raw_stem.replace('\\', "/");
    let parts: Vec<&str> = normalized.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() >= 3 && parts[parts.len() - 2] == "subagents" {
        return HistoryFile {
            stem: parts[parts.len() - 1].to_owned(),
            parent: Some(parts[parts.len() - 3].to_owned()),
        };
    }
    if parts.len() >= 2 {
        return HistoryFile {
            stem: parts[parts.len() - 1].to_owned(),
            parent: Some(parts[parts.len() - 2].to_owned()),
        };
    }
    HistoryFile {
        stem: raw_stem.to_owned(),
        parent: None,
    }
}

/// Maps a shipped agent [`Format`] to its canonical harness name (detecting Copilot vs Cursor for
/// [`Format::HookTranscript`]). Returns `None` for non-agent formats.
pub fn detect_format_harness(format: Format, text: &str) -> Option<&'static str> {
    match format {
        Format::ClaudeCodeLog => Some("claude-code"),
        Format::CodexRollout => Some("codex"),
        Format::AntigravityLog => Some("antigravity"),
        Format::HookTranscript => history::detect_hook_harness(text),
        _ => None,
    }
}

/// Parses a session log for any of the five registered harnesses (`claude-code`, `codex`,
/// `cursor`, `copilot`, `antigravity`) into ordered normalized message JSON objects with `parts`.
pub fn parse_session_messages(
    harness: &str,
    file: &HistoryFile,
    text: &str,
    recorded_at: u64,
) -> IngestResult<Vec<Value>> {
    parse_session_messages_with_reparsed(harness, file, text, recorded_at)
        .map(|(messages, _)| messages)
}

/// Parses a session log for any of the five registered harnesses (`claude-code`, `codex`,
/// `cursor`, `copilot`, `antigravity`) into ordered normalized message JSON objects alongside the
/// exact RFC 6901 pointer prefixes (e.g. `"/messages/0/parts/0/input"`) whose values were reparsed
/// from a depth-0 JSON-encoded string.
pub(crate) fn parse_session_messages_with_reparsed(
    harness: &str,
    file: &HistoryFile,
    text: &str,
    recorded_at: u64,
) -> IngestResult<(Vec<Value>, Vec<String>)> {
    match harness {
        "claude-code" | "codex" | "cursor" | "copilot" => {
            file.agent_messages_with_reparsed(harness, text, recorded_at)
        }
        "antigravity" => file
            .antigravity_messages(text, recorded_at)
            .map(|messages| (messages, Vec::new())),
        other => Err(IngestError::UnsupportedSchema {
            source_id: "import.session",
            expected: "claude-code, codex, cursor, copilot or antigravity",
            found: other.to_owned(),
        }),
    }
}

/// Resolves the canonical `(source, native_session, root, parent)` identity so batch folder walks
/// and live seat deliveries agree on the exact same session and conversation id.
pub fn resolve_identity(
    harness: &str,
    file: &HistoryFile,
    text: &str,
    messages: &[Value],
) -> ResolvedSession {
    let primary = messages
        .iter()
        .find(|m| {
            m["conversationId"]
                .as_str()
                .is_some_and(|cid| !cid.contains("/sidechain/") && !cid.contains("/sidechain:"))
        })
        .or_else(|| messages.first());

    let mut native_session = primary
        .and_then(|m| m["conversationId"].as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let mut parent_session = primary
        .and_then(|m| m["parent"].as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    // For a metadata-only or empty log (0 messages), still extract verified session ids where
    // the harness states them so batch and live converge.
    if native_session.is_none() && harness == "codex" {
        let (sid, pid) = codex_meta_ids(text);
        native_session = sid;
        if parent_session.is_none() {
            parent_session = pid;
        }
    }
    if native_session.is_none() && harness == "copilot" {
        if let Some(sid) = copilot_meta_session_id(text) {
            native_session = Some(format!("copilot:{sid}"));
        }
    }

    if parent_session.is_none() {
        parent_session = file
            .parent
            .as_deref()
            .filter(|p| !p.is_empty())
            .map(|p| match harness {
                "cursor" if !p.starts_with("cursor:") => format!("cursor:{p}"),
                "copilot" if !p.starts_with("copilot:") => format!("copilot:{p}"),
                _ => p.to_owned(),
            });
    }

    let native_session = native_session.unwrap_or_else(|| match harness {
        "cursor" => format!("cursor:{}", file.stem),
        "copilot" => format!("copilot:{}", file.stem),
        "claude-code" => match &parent_session {
            Some(parent) => format!("{parent}/{}", file.stem),
            None => file.stem.clone(),
        },
        _ => file.stem.clone(),
    });

    let mut parent_spawn_id = None;
    let mut parent_message_id = None;
    if parent_session.is_some() {
        for m in messages {
            if parent_spawn_id.is_none() {
                parent_spawn_id = m
                    .get("parentToolUseID")
                    .or_else(|| m.get("spawnId"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
            }
            if parent_message_id.is_none() {
                parent_message_id = m
                    .get("parentMessageId")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
            }
            if parent_spawn_id.is_some() && parent_message_id.is_some() {
                break;
            }
        }
    }

    let root = parent_session.clone();
    ResolvedSession {
        source: harness.to_owned(),
        native_session,
        root,
        parent_session,
        parent_message_id,
        parent_spawn_id,
    }
}

fn codex_meta_ids(text: &str) -> (Option<String>, Option<String>) {
    let mut session = None;
    let mut parent = None;
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if v["type"].as_str() == Some("session_meta") {
            let payload = &v["payload"];
            if session.is_none()
                && let Some(id) = payload["id"].as_str().filter(|s| !s.is_empty())
            {
                session = Some(id.to_owned());
            }
            if parent.is_none()
                && let Some(pid) = payload["parent_thread_id"]
                    .as_str()
                    .or_else(|| {
                        payload
                            .pointer("/source/subagent/thread_spawn/parent_thread_id")
                            .and_then(Value::as_str)
                    })
                    .filter(|s| !s.is_empty())
            {
                parent = Some(pid.to_owned());
            }
        }
    }
    (session, parent)
}

fn copilot_meta_session_id(text: &str) -> Option<String> {
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if v["type"].as_str() == Some("session.start")
            && let Some(id) = v
                .pointer("/data/sessionId")
                .or_else(|| v.pointer("/data/session_id"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
        {
            return Some(id.to_owned());
        }
    }
    None
}

/// Extracts deterministic source-level metadata (never `recordedAt`) so metadata-only changes
/// and secret matches inside session headers are retained without duplicating speech.
pub fn extract_session_metadata(harness: &str, text: &str, messages: &[Value]) -> Value {
    let mut meta = Map::new();
    match harness {
        "codex" => {
            for line in text.lines() {
                if let Ok(v) = serde_json::from_str::<Value>(line)
                    && v["type"].as_str() == Some("session_meta")
                    && let Some(payload) = v.get("payload")
                    && !payload.is_null()
                {
                    meta.insert("session_meta".into(), payload.clone());
                }
            }
        }
        "copilot" => {
            for line in text.lines() {
                if let Ok(v) = serde_json::from_str::<Value>(line)
                    && v["type"].as_str() == Some("session.start")
                    && let Some(data) = v.get("data")
                    && !data.is_null()
                {
                    meta.insert("session_start".into(), data.clone());
                }
            }
        }
        _ => {}
    }
    for key in ["cwd", "branch", "startedAt"] {
        if !meta.contains_key(key)
            && let Some(val) = messages
                .iter()
                .find_map(|m| m.get(key).filter(|v| !v.is_null()))
        {
            meta.insert(key.into(), val.clone());
        }
    }
    Value::Object(meta)
}

// ---- `ImportBody::session_delta` --------------------------------------------------------------

/// Production selection for resumed/growing sessions (`ImportBody::session_delta`).
///
/// Keys each message by `(platformSource, id)` resolving `aliases`, and compares `role`,
/// `speakerId`, `content`, and structured `parts` (including nested tool `input`/`output`,
/// `reasoning`, etc.) — never `conversationId`, `occurredAt`, or `recordedAt`.
/// Returns zero-based positions in `incoming` to land, in encounter order.
pub fn session_delta(known: &[Value], incoming: &[Value]) -> Vec<usize> {
    let mut current: BTreeMap<(String, String), EvidenceView<'_>> = BTreeMap::new();
    for msg in known {
        let src = platform_source(msg);
        let ev = EvidenceView::of(msg);
        for id in message_ids(msg) {
            current.insert((src.to_owned(), id.to_owned()), ev.clone());
        }
    }

    let mut to_land = Vec::new();
    for (idx, msg) in incoming.iter().enumerate() {
        let src = platform_source(msg);
        let ids = message_ids(msg);
        let ev = EvidenceView::of(msg);
        let matched = ids
            .iter()
            .find_map(|id| current.get(&(src.to_owned(), (*id).to_owned())));
        let unchanged = matched.is_some_and(|prior| prior == &ev);
        if !unchanged {
            to_land.push(idx);
        }
        for id in ids {
            current.insert((src.to_owned(), id.to_owned()), ev.clone());
        }
    }
    to_land
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EvidenceView<'a> {
    role: &'a str,
    speaker: Option<&'a str>,
    content: &'a str,
    parts: &'a [Value],
}

impl<'a> EvidenceView<'a> {
    fn of(msg: &'a Value) -> Self {
        Self {
            role: msg.get("role").and_then(Value::as_str).unwrap_or(""),
            speaker: msg.get("speakerId").and_then(Value::as_str),
            content: msg.get("content").and_then(Value::as_str).unwrap_or(""),
            parts: msg
                .get("parts")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]),
        }
    }
}

fn platform_source(msg: &Value) -> &str {
    msg.get("platformSource")
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn message_ids(msg: &Value) -> Vec<&str> {
    let mut ids = Vec::new();
    if let Some(primary) = msg.get("messageId").and_then(Value::as_str) {
        ids.push(primary);
    }
    if let Some(aliases) = msg.get("aliases").and_then(Value::as_array) {
        for alias in aliases.iter().filter_map(Value::as_str) {
            if !ids.contains(&alias) {
                ids.push(alias);
            }
        }
    }
    ids
}

/// Content-free hashes for one message's `(platformSource, id)` keys (primary + aliases), stored
/// in the persistent `import.session_ledger` without keeping any words of the material.
pub fn message_key_hashes(msg: &Value) -> (ContentHash, Vec<ContentHash>) {
    let src = platform_source(msg);
    let hash_one = |id: &str| {
        let mut buf = Vec::with_capacity(src.len() + 1 + id.len());
        buf.extend_from_slice(src.as_bytes());
        buf.push(0);
        buf.extend_from_slice(id.as_bytes());
        ContentHash::of(&buf)
    };
    let ids = message_ids(msg);
    let primary = ids.first().map_or_else(|| hash_one(""), |id| hash_one(id));
    let aliases = ids.iter().skip(1).map(|id| hash_one(id)).collect();
    (primary, aliases)
}

/// Deterministic content-free evidence digest of one message (comparing the exact same fields as
/// [`session_delta`] plus any `SealedSpan` references that touch this message, so equal-length
/// secret edits produce distinct digests).
pub fn message_evidence_hash(msg: &Value, msg_spans: &[(Id, String, u64, u64)]) -> ContentHash {
    let ev = EvidenceView::of(msg);
    let mut buf = Vec::new();
    let canonical = json!({
        "role": ev.role,
        "speakerId": ev.speaker,
        "content": ev.content,
        "parts": ev.parts,
    });
    write_canonical_json(&canonical, &mut buf);
    for (reference, ptr, off, len) in msg_spans {
        buf.push(0);
        buf.extend_from_slice(&reference.to_stored());
        buf.extend_from_slice(&(ptr.len() as u64).to_be_bytes());
        buf.extend_from_slice(ptr.as_bytes());
        buf.extend_from_slice(&off.to_be_bytes());
        buf.extend_from_slice(&len.to_be_bytes());
    }
    ContentHash::of(&buf)
}

/// Writes canonical JSON bytes (object keys sorted lexicographically) for deterministic hashing.
pub fn write_canonical_json(val: &Value, out: &mut Vec<u8>) {
    match val {
        Value::Null => out.extend_from_slice(b"null"),
        Value::Bool(true) => out.extend_from_slice(b"true"),
        Value::Bool(false) => out.extend_from_slice(b"false"),
        Value::Number(n) => out.extend_from_slice(n.to_string().as_bytes()),
        Value::String(s) => {
            out.extend_from_slice(serde_json::to_string(s).expect("string encodes").as_bytes())
        }
        Value::Array(items) => {
            out.push(b'[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write_canonical_json(item, out);
            }
            out.push(b']');
        }
        Value::Object(map) => {
            out.push(b'{');
            let sorted: BTreeMap<&str, &Value> = map.iter().map(|(k, v)| (k.as_str(), v)).collect();
            for (i, (k, v)) in sorted.into_iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                out.extend_from_slice(serde_json::to_string(k).expect("key encodes").as_bytes());
                out.push(b':');
                write_canonical_json(v, out);
            }
            out.push(b'}');
        }
    }
}

// ---- Span marker replacement & RFC 6901 field collection --------------------------------------

const MAX_JSON_PARSE_DEPTH: usize = 128;

/// Provenance rule deciding whether a string field holds depth-0 decoded bytes or already-reparsed
/// depth-1 bytes.
#[derive(Clone, Copy)]
enum FieldDepthMode<'a> {
    /// Exact structural provenance from [`parse_session_messages_with_reparsed`]: pointers at or
    /// beneath `reparsed` are already-reparsed depth-1 values (always `decoded_length`), while
    /// every other string came directly from a depth-0 JSON literal (`outer_decoded_length` when
    /// present).
    Structural { reparsed: &'a BTreeSet<&'a str> },
    /// Standalone call without parser provenance: treats a string as a depth-0 JSON-encoded
    /// document only when the entire string parses as a valid RFC 8259 JSON object or array and
    /// the marker lies strictly inside one of its RFC 8259 string tokens.
    StandaloneJsonDocument,
}

/// Walks `messages` and `metadata`, replacing every Gate-injected scan-clean marker with `*`
/// bytes of exact decoded length and collecting `(json_pointer, offset, length)` for each span.
pub fn replace_markers_and_collect_fields(
    messages: &mut [Value],
    metadata: &mut Value,
    ingress: &[IngressSpanInfo],
) -> Vec<CollectedSpan> {
    replace_markers_with_mode(
        messages,
        metadata,
        ingress,
        FieldDepthMode::StandaloneJsonDocument,
    )
}

/// Like [`replace_markers_and_collect_fields`], using exact structural provenance from
/// [`parse_session_messages_with_reparsed`] so reparsed depth-1 fields always mask with
/// `decoded_length` (even when they contain quotes or JSON-looking text) while depth-0 fields keep
/// `outer_decoded_length`.
pub(crate) fn replace_markers_and_collect_fields_with_reparsed(
    messages: &mut [Value],
    metadata: &mut Value,
    ingress: &[IngressSpanInfo],
    reparsed_prefixes: &[String],
) -> Vec<CollectedSpan> {
    let reparsed: BTreeSet<&str> = reparsed_prefixes.iter().map(String::as_str).collect();
    replace_markers_with_mode(
        messages,
        metadata,
        ingress,
        FieldDepthMode::Structural {
            reparsed: &reparsed,
        },
    )
}

fn replace_markers_with_mode(
    messages: &mut [Value],
    metadata: &mut Value,
    ingress: &[IngressSpanInfo],
    mode: FieldDepthMode<'_>,
) -> Vec<CollectedSpan> {
    let mut collected: Vec<CollectedSpan> = ingress
        .iter()
        .map(|s| CollectedSpan {
            reference: s.reference,
            offset: s.offset,
            length: s.raw_length,
            fields: Vec::new(),
        })
        .collect();
    if ingress.is_empty() {
        return collected;
    }

    for (i, msg) in messages.iter_mut().enumerate() {
        let base = format!("/messages/{i}");
        walk_value(msg, &base, mode, false, ingress, &mut collected);
    }
    walk_value(metadata, "/metadata", mode, false, ingress, &mut collected);
    collected
}

fn escape_pointer_token(token: &str) -> String {
    if !token.contains(['~', '/']) {
        return token.to_owned();
    }
    token.replace('~', "~0").replace('/', "~1")
}

fn walk_value(
    val: &mut Value,
    pointer: &str,
    mode: FieldDepthMode<'_>,
    in_reparsed: bool,
    ingress: &[IngressSpanInfo],
    collected: &mut [CollectedSpan],
) {
    let in_reparsed = in_reparsed
        || matches!(
            mode,
            FieldDepthMode::Structural { reparsed }
                if !reparsed.is_empty() && reparsed.contains(pointer)
        );
    match val {
        Value::String(s) => {
            replace_in_string(s, pointer, mode, in_reparsed, ingress, collected);
        }
        Value::Array(items) => {
            for (i, item) in items.iter_mut().enumerate() {
                let child = format!("{pointer}/{i}");
                walk_value(item, &child, mode, in_reparsed, ingress, collected);
            }
        }
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                let child = format!("{pointer}/{}", escape_pointer_token(k));
                walk_value(v, &child, mode, in_reparsed, ingress, collected);
            }
        }
        _ => {}
    }
}

fn parse_hex4(bytes: &[u8]) -> Option<u16> {
    if bytes.len() != 4 {
        return None;
    }
    let mut val = 0u16;
    for &b in bytes {
        let digit = match b {
            b'0'..=b'9' => (b - b'0') as u16,
            b'a'..=b'f' => (b - b'a' + 10) as u16,
            b'A'..=b'F' => (b - b'A' + 10) as u16,
            _ => return None,
        };
        val = (val << 4) | digit;
    }
    Some(val)
}

fn scan_json_string_end(bytes: &[u8], open_quote: usize) -> Option<usize> {
    if bytes.get(open_quote) != Some(&b'"') {
        return None;
    }
    let mut i = open_quote + 1;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            return Some(i);
        }
        if b < 0x20 {
            return None;
        }
        if b == b'\\' {
            if i + 1 >= bytes.len() {
                return None;
            }
            match bytes[i + 1] {
                b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => i += 2,
                b'u' => {
                    let u1 = parse_hex4(bytes.get(i + 2..i + 6)?)?;
                    if (0xD800..=0xDBFF).contains(&u1) {
                        if bytes.get(i + 6..i + 8) == Some(b"\\u")
                            && let Some(u2) = bytes.get(i + 8..i + 12).and_then(parse_hex4)
                            && (0xDC00..=0xDFFF).contains(&u2)
                        {
                            i += 12;
                        } else {
                            return None;
                        }
                    } else if (0xDC00..=0xDFFF).contains(&u1) {
                        return None;
                    } else {
                        i += 6;
                    }
                }
                _ => return None,
            }
            continue;
        }
        i += 1;
    }
    None
}

struct JsonDocScanner<'a> {
    bytes: &'a [u8],
    pos: usize,
    strings: Vec<(usize, usize)>,
}

impl<'a> JsonDocScanner<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn eat_lit(&mut self, lit: &[u8]) -> Option<()> {
        let end = self.pos.checked_add(lit.len())?;
        if self.bytes.get(self.pos..end) == Some(lit) {
            self.pos = end;
            Some(())
        } else {
            None
        }
    }

    fn parse_value(&mut self, depth: usize) -> Option<()> {
        if depth >= MAX_JSON_PARSE_DEPTH {
            return None;
        }
        self.skip_ws();
        match self.peek()? {
            b'{' => self.parse_object(depth + 1),
            b'[' => self.parse_array(depth + 1),
            b'"' => self.parse_string(),
            b't' => self.eat_lit(b"true"),
            b'f' => self.eat_lit(b"false"),
            b'n' => self.eat_lit(b"null"),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => None,
        }
    }

    fn parse_string(&mut self) -> Option<()> {
        let open = self.pos;
        let close = scan_json_string_end(self.bytes, open)?;
        self.strings.push((open, close));
        self.pos = close + 1;
        Some(())
    }

    fn parse_number(&mut self) -> Option<()> {
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek()? {
            b'0' => self.pos += 1,
            b'1'..=b'9' => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return None,
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return None;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return None;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        Some(())
    }

    fn parse_array(&mut self, depth: usize) -> Option<()> {
        if depth >= MAX_JSON_PARSE_DEPTH {
            return None;
        }
        self.pos += 1;
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Some(());
        }
        loop {
            self.parse_value(depth)?;
            self.skip_ws();
            match self.peek()? {
                b',' => self.pos += 1,
                b']' => {
                    self.pos += 1;
                    return Some(());
                }
                _ => return None,
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Option<()> {
        if depth >= MAX_JSON_PARSE_DEPTH {
            return None;
        }
        self.pos += 1;
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Some(());
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return None;
            }
            self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return None;
            }
            self.pos += 1;
            self.parse_value(depth)?;
            self.skip_ws();
            match self.peek()? {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    return Some(());
                }
                _ => return None,
            }
        }
    }
}

/// Strictly parses `s` as a complete RFC 8259 JSON object or array (rejecting arbitrary text
/// containing quotes, bare quoted strings, or trailing garbage) and returns the
/// `(open_quote, close_quote)` byte offsets of every RFC 8259 string token in the document.
fn parse_json_document_string_spans(s: &str) -> Option<Vec<(usize, usize)>> {
    let bytes = s.as_bytes();
    let mut p = JsonDocScanner {
        bytes,
        pos: 0,
        strings: Vec::new(),
    };
    p.skip_ws();
    match p.peek()? {
        b'{' => p.parse_object(0)?,
        b'[' => p.parse_array(0)?,
        _ => return None,
    }
    p.skip_ws();
    (p.pos == bytes.len()).then_some(p.strings)
}

fn replace_in_string(
    s: &mut String,
    pointer: &str,
    mode: FieldDepthMode<'_>,
    in_reparsed: bool,
    ingress: &[IngressSpanInfo],
    collected: &mut [CollectedSpan],
) {
    // Fast path: markers always start with `~os~`.
    if !s.contains("~os~") {
        return;
    }
    // Find every occurrence of any marker in `s`, replace left-to-right so every recorded byte
    // offset reflects the final masked string.
    let mut out = String::with_capacity(s.len());
    let mut recorded: Vec<(usize, u64, u64)> = Vec::new();
    let mut cached_json_spans: Option<Option<Vec<(usize, usize)>>> = None;
    let mut pos = 0usize;
    while pos < s.len() {
        let rest = &s[pos..];
        let next = ingress
            .iter()
            .enumerate()
            .filter_map(|(idx, span)| rest.find(&span.marker).map(|rel| (rel, idx)))
            .min_by_key(|(rel, idx)| (*rel, *idx));
        let Some((rel, idx)) = next else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..rel]);
        let span = &ingress[idx];
        let marker_start = pos + rel;
        let marker_end = marker_start + span.marker.len();
        let rep_len = match (mode, span.outer_decoded_length) {
            (FieldDepthMode::Structural { .. }, Some(outer_len)) if !in_reparsed => outer_len,
            (FieldDepthMode::StandaloneJsonDocument, Some(outer_len)) => {
                let spans =
                    cached_json_spans.get_or_insert_with(|| parse_json_document_string_spans(s));
                if spans.as_deref().is_some_and(|spans| {
                    spans
                        .iter()
                        .any(|&(open, close)| marker_start > open && marker_end <= close)
                }) {
                    outer_len
                } else {
                    span.decoded_length
                }
            }
            _ => span.decoded_length,
        };
        let mask_start = out.len() as u64;
        for _ in 0..rep_len {
            out.push('*');
        }
        recorded.push((idx, mask_start, rep_len));
        pos = marker_end;
    }
    *s = out;
    for (idx, offset, length) in recorded {
        collected[idx]
            .fields
            .push((pointer.to_owned(), offset, length));
    }
}
