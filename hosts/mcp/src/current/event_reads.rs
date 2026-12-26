//! Read descriptors, typed door reads, projections, timestamps, and versioned opaque cursors for
//! MCP `io.modelcontextprotocol/events` (`events/list` and `events/poll`).
//!
//! Every event type wraps one fixed read verb at the server's configured place as the proved seat.
//! Cursors bind `(reader scope, event name, canonical args)` under a versioned tag, never carry
//! body text, and are never trusted as authority.

use super::{Refusal, Server, scope};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::num::NonZeroU64;

/// The three named event types backed by live reads.
pub(super) const ASK_OPEN: &str = "ask.open";
pub(super) const BOARD_CHANGED: &str = "board.changed";
pub(super) const JOB_CHANGED: &str = "job.changed";

const VERB_READ_ASKS: &str = "talk.read.asks";
const VERB_TASKS_LIST: &str = "tasks.list";
const VERB_ORDER_BOUND: &str = "gpu.order.bound";
const VERB_SETTING_READ: &str = "setting.read";
const LEAD_DEFAULTS_KEY: &str = "talk.lead.defaults";
const SETTING_UNKNOWN_KEY: &str = "setting.unknown_key";

/// Fallback poll interval when `talk.lead.defaults` is uninstalled or lacks `mcp.poll_ms`.
pub(super) const DEFAULT_POLL_MS: u64 = 5_000;

/// Version tag of opaque poll cursors emitted and accepted by this server.
const CURSOR_VERSION: &str = "ev1";
const CURSOR_BIND_CTX: &str = "oneiron host-mcp 2026-07-28 event cursor bind v1";
const ASK_PREFIX_CTX: &str = "oneiron host-mcp 2026-07-28 ask.open prefix v1";
const BOARD_DIGEST_CTX: &str = "oneiron host-mcp 2026-07-28 board.changed digest v1";
const JOB_DIGEST_CTX: &str = "oneiron host-mcp 2026-07-28 job.changed digest v1";

/// Hex characters kept from BLAKE3 digests (128 bits).
const DIGEST_HEX: usize = 32;

/// Stored `Id` length in lowercase hex (1 rule byte + 32 digest bytes).
const ID_HEX_LEN: usize = 66;

/// A validated 66-character lowercase hex `Id` (`01` rule byte + 64 hex chars).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct IdHex(String);

impl IdHex {
    pub(super) fn parse(text: &str) -> Option<Self> {
        is_id_hex(text).then(|| Self(text.to_string()))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

/// Which read-backed event descriptor a poll targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EventKind {
    AskOpen,
    BoardChanged,
    JobChanged,
}

/// Static contract of one read-backed event type.
pub(super) struct EventDescriptor {
    pub name: &'static str,
    pub verb: &'static str,
    pub kind: EventKind,
    pub description: &'static str,
    pub input_schema: fn() -> Value,
    pub payload_schema: fn() -> Value,
}

/// Every named event type this server knows, sorted by exact name.
pub(super) const DESCRIPTORS: [EventDescriptor; 3] = [
    EventDescriptor {
        name: ASK_OPEN,
        verb: VERB_READ_ASKS,
        kind: EventKind::AskOpen,
        description: "Visible open asks addressed to this seat at the configured place (references only, no message bodies).",
        input_schema: ask_input_schema,
        payload_schema: ask_payload_schema,
    },
    EventDescriptor {
        name: BOARD_CHANGED,
        verb: VERB_TASKS_LIST,
        kind: EventKind::BoardChanged,
        description: "Refresh notice when the configured place's live task board page changes in visible task ids, order, states, assignment/holder, or readiness.",
        input_schema: board_input_schema,
        payload_schema: board_payload_schema,
    },
    EventDescriptor {
        name: JOB_CHANGED,
        verb: VERB_ORDER_BOUND,
        kind: EventKind::JobChanged,
        description: "Visible status changes for one placed GPU order belonging to this lead at the configured place.",
        input_schema: job_input_schema,
        payload_schema: job_payload_schema,
    },
];

/// Looks up one event descriptor by exact name.
pub(super) fn descriptor(name: &str) -> Option<&'static EventDescriptor> {
    DESCRIPTORS.iter().find(|desc| desc.name == name)
}

/// Whether `verb` is installed in force, executable on this host, read-only, and granted to the
/// proved caller according to `pack.list_verbs`.
pub(super) fn verb_available_and_granted(verbs: &[Value], verb: &str) -> bool {
    verbs.iter().any(|entry| {
        entry.get("name").and_then(Value::as_str) == Some(verb)
            && entry.get("granted") == Some(&Value::Bool(true))
            && entry.get("not_here").is_none_or(Value::is_null)
            && entry.get("writes") == Some(&Value::Bool(false))
    })
}

/// Validated, canonicalized arguments for one event type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ValidatedArgs {
    AskOpen,
    BoardChanged { after: Option<IdHex> },
    JobChanged { order: IdHex },
}

impl ValidatedArgs {
    /// Deterministic JSON representation bound into the cursor digest.
    pub(super) fn canonical(&self) -> String {
        match self {
            Self::AskOpen => "{}".into(),
            Self::BoardChanged { after: None } => "{}".into(),
            Self::BoardChanged { after: Some(id) } => json!({"after": id.as_str()}).to_string(),
            Self::JobChanged { order } => json!({"order": order.as_str()}).to_string(),
        }
    }

    /// Exact typed door arguments for the backing read verb.
    pub(super) fn door_args(&self) -> Value {
        match self {
            Self::AskOpen => Value::Null,
            Self::BoardChanged { after } => json!({
                "asked": null,
                "origin": null,
                "role": null,
                "live_only": true,
                "count": 0,
                "after": after.as_ref().map(IdHex::as_str),
            }),
            Self::JobChanged { order } => json!({"order": order.as_str()}),
        }
    }

    pub(super) fn after(&self) -> Option<&str> {
        match self {
            Self::BoardChanged { after } => after.as_ref().map(IdHex::as_str),
            _ => None,
        }
    }

    pub(super) fn order(&self) -> Option<&str> {
        match self {
            Self::JobChanged { order } => Some(order.as_str()),
            _ => None,
        }
    }
}

/// Strictly validates subscription `arguments` against the event descriptor's schema.
pub(super) fn validate_args(
    kind: EventKind,
    args: Option<&Map<String, Value>>,
) -> Result<ValidatedArgs, Refusal> {
    match kind {
        EventKind::AskOpen => validate_ask_args(args),
        EventKind::BoardChanged => validate_board_args(args),
        EventKind::JobChanged => validate_job_args(args),
    }
}

fn validate_ask_args(args: Option<&Map<String, Value>>) -> Result<ValidatedArgs, Refusal> {
    if let Some(map) = args
        && !map.is_empty()
    {
        return Err(Refusal::Params(format!(
            "{ASK_OPEN} takes no arguments; unexpected key(s)"
        )));
    }
    Ok(ValidatedArgs::AskOpen)
}

fn validate_board_args(args: Option<&Map<String, Value>>) -> Result<ValidatedArgs, Refusal> {
    let Some(map) = args else {
        return Ok(ValidatedArgs::BoardChanged { after: None });
    };
    for key in map.keys() {
        if key != "after" {
            return Err(Refusal::Params(format!(
                "{BOARD_CHANGED} does not accept argument {key:?}"
            )));
        }
    }
    let after = match map.get("after") {
        None | Some(Value::Null) => None,
        Some(Value::String(id)) => Some(IdHex::parse(id).ok_or_else(|| {
            Refusal::Params(format!(
                "{BOARD_CHANGED} argument \"after\" must be a 66-character lowercase hex id or null"
            ))
        })?),
        Some(_) => {
            return Err(Refusal::Params(format!(
                "{BOARD_CHANGED} argument \"after\" must be a 66-character lowercase hex id or null"
            )));
        }
    };
    Ok(ValidatedArgs::BoardChanged { after })
}

fn validate_job_args(args: Option<&Map<String, Value>>) -> Result<ValidatedArgs, Refusal> {
    let Some(map) = args else {
        return Err(Refusal::Params(format!(
            "{JOB_CHANGED} requires arguments.order"
        )));
    };
    for key in map.keys() {
        if key != "order" {
            return Err(Refusal::Params(format!(
                "{JOB_CHANGED} does not accept argument {key:?}"
            )));
        }
    }
    match map.get("order") {
        Some(Value::String(id)) => {
            let order = IdHex::parse(id).ok_or_else(|| {
                Refusal::Params(format!(
                    "{JOB_CHANGED} argument \"order\" must be a 66-character lowercase hex id"
                ))
            })?;
            Ok(ValidatedArgs::JobChanged { order })
        }
        Some(_) => Err(Refusal::Params(format!(
            "{JOB_CHANGED} argument \"order\" must be a 66-character lowercase hex id"
        ))),
        None => Err(Refusal::Params(format!(
            "{JOB_CHANGED} requires arguments.order"
        ))),
    }
}

/// One completed read answered by the door, with its output and receipt timestamp (Unix ms).
pub(super) struct DoorRead {
    pub output: Value,
    pub receipt_at: u64,
}

fn ask_door(server: &Server, verb: &str, args: Value) -> Result<Value, Refusal> {
    let place = server
        .place
        .as_ref()
        .map(|p| format!(",\"place\":{p}"))
        .unwrap_or_default();
    let request = format!("{{\"verb\":{}{place},\"args\":{args}}}", json!(verb));
    server
        .ask(&request)
        .map_err(|e| Refusal::Internal(format!("host.door: {e}")))
}

/// Runs one typed read verb at the server's configured place as the proved seat. A refusal,
/// held answer, or missing receipt/output is always an error — never an empty poll.
pub(super) fn read_verb(server: &Server, verb: &str, args: Value) -> Result<DoorRead, Refusal> {
    let mut answer = ask_door(server, verb, args)?;
    if let Some(error) = answer.get("error") {
        let msg = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("the door gave no answer");
        return Err(Refusal::Internal(format!("{verb} was refused: {msg}")));
    }
    if answer.pointer("/result/answer").and_then(Value::as_str) != Some("done") {
        return Err(Refusal::Internal(format!("{verb} did not complete")));
    }
    let receipt_at = answer
        .pointer("/result/receipt/at")
        .and_then(Value::as_u64)
        .ok_or_else(|| Refusal::Internal(format!("{verb} gave no receipt timestamp")))?;
    let output = answer
        .pointer_mut("/result/output")
        .map(Value::take)
        .ok_or_else(|| Refusal::Internal(format!("{verb} gave no output")))?;
    Ok(DoorRead { output, receipt_at })
}

/// Reads `nextPollMs` live from the installed `talk.lead.defaults` Setting (`mcp.poll_ms`),
/// honoring Owner overrides and falling back to [`DEFAULT_POLL_MS`] only when the key or field
/// is absent.
pub(super) fn poll_interval_ms(server: &Server) -> Result<u64, Refusal> {
    let answer = ask_door(server, VERB_SETTING_READ, json!(LEAD_DEFAULTS_KEY))?;
    if let Some(error) = answer.get("error") {
        if error.pointer("/data/word").and_then(Value::as_str) == Some(SETTING_UNKNOWN_KEY) {
            return Ok(DEFAULT_POLL_MS);
        }
        let msg = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("the door gave no answer");
        return Err(Refusal::Internal(format!(
            "{VERB_SETTING_READ} was refused: {msg}"
        )));
    }
    if answer.pointer("/result/answer").and_then(Value::as_str) != Some("done") {
        return Err(Refusal::Internal(format!(
            "{VERB_SETTING_READ} did not complete"
        )));
    }
    Ok(answer
        .pointer("/result/output/value/Map/mcp/Map/poll_ms/Int")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_POLL_MS))
}

/// Binding tag for an opaque cursor: domain-separated BLAKE3 over `(reader+place scope, event
/// name, canonical args)`.
pub(super) fn cursor_bind(server: &Server, name: &str, canonical_args: &str) -> String {
    let mut hasher = blake3::Hasher::new_derive_key(CURSOR_BIND_CTX);
    hash_part(&mut hasher, scope(server).as_bytes());
    hash_part(&mut hasher, name.as_bytes());
    hash_part(&mut hasher, canonical_args.as_bytes());
    hasher.finalize().to_hex()[..DIGEST_HEX].to_string()
}

/// Delivered prefix state for `ask.open`: either empty (count 0) or a non-empty high-water pair
/// with a strictly positive count and prefix digest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum AskCursor {
    Empty {
        digest: String,
    },
    At {
        at: u64,
        turn: IdHex,
        count: NonZeroU64,
        digest: String,
    },
}

/// Decoded position state carried inside a versioned opaque cursor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CursorState {
    Ask(AskCursor),
    Snapshot { generation: u64, digest: String },
}

/// Encodes a cursor bound to `bind`.
pub(super) fn encode_cursor(bind: &str, state: &CursorState) -> String {
    match state {
        CursorState::Ask(AskCursor::Empty { digest }) => {
            format!("{CURSOR_VERSION}.{bind}.a.0.{digest}")
        }
        CursorState::Ask(AskCursor::At {
            at,
            turn,
            count,
            digest,
        }) => format!(
            "{CURSOR_VERSION}.{bind}.a.{}.{at}.{}.{digest}",
            count.get(),
            turn.as_str()
        ),
        CursorState::Snapshot { generation, digest } => {
            format!("{CURSOR_VERSION}.{bind}.s.{generation}.{digest}")
        }
    }
}

/// Parses and verifies an opaque cursor against `expected_bind` and `kind`.
pub(super) fn decode_cursor(
    raw: &str,
    expected_bind: &str,
    kind: EventKind,
) -> Result<CursorState, Refusal> {
    let invalid = || Refusal::Params("events/poll: invalid or mismatched cursor".into());
    let parts: Vec<&str> = raw.split('.').collect();
    if parts.len() < 5 || parts[0] != CURSOR_VERSION {
        return Err(invalid());
    }
    if !is_lower_hex(parts[1], DIGEST_HEX) || !eq_bytes_ct(parts[1], expected_bind) {
        return Err(invalid());
    }
    match (kind, parts[2]) {
        (EventKind::AskOpen, "a") => decode_ask_cursor(&parts)
            .map(CursorState::Ask)
            .ok_or_else(invalid),
        (EventKind::BoardChanged | EventKind::JobChanged, "s") => {
            decode_snapshot_cursor(&parts).ok_or_else(invalid)
        }
        _ => Err(invalid()),
    }
}

fn decode_ask_cursor(parts: &[&str]) -> Option<AskCursor> {
    if parts.len() == 5 && parts[3] == "0" && is_lower_hex(parts[4], DIGEST_HEX) {
        return Some(AskCursor::Empty {
            digest: parts[4].to_string(),
        });
    }
    if parts.len() != 7 {
        return None;
    }
    let count = NonZeroU64::new(parts[3].parse::<u64>().ok()?)?;
    let at = parts[4].parse::<u64>().ok()?;
    let turn = IdHex::parse(parts[5])?;
    if !is_lower_hex(parts[6], DIGEST_HEX) {
        return None;
    }
    Some(AskCursor::At {
        at,
        turn,
        count,
        digest: parts[6].to_string(),
    })
}

fn decode_snapshot_cursor(parts: &[&str]) -> Option<CursorState> {
    if parts.len() != 5 {
        return None;
    }
    let generation = parts[3].parse::<u64>().ok()?;
    if !is_lower_hex(parts[4], DIGEST_HEX) {
        return None;
    }
    Some(CursorState::Snapshot {
        generation,
        digest: parts[4].to_string(),
    })
}

/// Projected open ask reference (no body text).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct AskRef {
    pub turn: IdHex,
    pub room: String,
    pub thread: Option<String>,
    pub asker: String,
    pub at: u64,
    pub messages: Vec<String>,
}

impl AskRef {
    /// Builds one MCP `EventOccurrence` for this ask ref (cursor lives at response level).
    pub(super) fn occurrence(&self) -> Value {
        json!({
            "eventId": format!("{ASK_OPEN}:{}", self.turn.as_str()),
            "name": ASK_OPEN,
            "timestamp": format_moment(self.at),
            "data": {
                "turn": self.turn.as_str(),
                "room": self.room,
                "thread": self.thread,
                "asker": self.asker,
                "messages": self.messages,
            },
        })
    }
}

/// Projects `talk.read.asks` output into visible ask references sorted by `(at, turn)`. Never
/// reads or retains message body `text`.
pub(super) fn project_asks(output: &Value) -> Result<Vec<AskRef>, Refusal> {
    let invalid = || Refusal::Internal(format!("{VERB_READ_ASKS}: unreadable open asks output"));
    let list = output
        .get("asks")
        .and_then(Value::as_array)
        .ok_or_else(invalid)?;
    let mut asks = Vec::with_capacity(list.len());
    for entry in list {
        asks.push(parse_ask(entry).ok_or_else(invalid)?);
    }
    asks.sort_by(|a, b| (a.at, a.turn.as_str()).cmp(&(b.at, b.turn.as_str())));
    Ok(asks)
}

fn parse_ask(entry: &Value) -> Option<AskRef> {
    let turn = IdHex::parse(entry.get("turn")?.as_str()?)?;
    let room = entry.get("room")?.as_str()?.to_string();
    let thread = opt_str(entry.get("thread"))?;
    let asker = entry.get("asker")?.as_str()?.to_string();
    let at = entry.get("at")?.as_u64()?;
    let messages = entry
        .get("messages")?
        .as_array()?
        .iter()
        .map(|m| m.as_str().map(str::to_string))
        .collect::<Option<Vec<_>>>()?;
    Some(AskRef {
        turn,
        room,
        thread,
        asker,
        at,
        messages,
    })
}

/// Builds the [`AskCursor`] representing the delivered prefix `delivered`.
pub(super) fn ask_cursor_for(delivered: &[AskRef]) -> AskCursor {
    let digest = ask_prefix_digest(delivered);
    match delivered.last().map(|last| {
        let count = NonZeroU64::new(delivered.len() as u64).expect("nonempty prefix");
        (last, count)
    }) {
        Some((last, count)) => AskCursor::At {
            at: last.at,
            turn: last.turn.clone(),
            count,
            digest,
        },
        None => AskCursor::Empty { digest },
    }
}

/// Digest of a delivered `(at, turn)` ask prefix, used to detect late, erased, or answered asks.
pub(super) fn ask_prefix_digest(asks: &[AskRef]) -> String {
    let mut hasher = blake3::Hasher::new_derive_key(ASK_PREFIX_CTX);
    hasher.update(&(asks.len() as u64).to_le_bytes());
    for ask in asks {
        hasher.update(&ask.at.to_le_bytes());
        hash_part(&mut hasher, ask.turn.as_str().as_bytes());
    }
    hasher.finalize().to_hex()[..DIGEST_HEX].to_string()
}

/// Projected snapshot payload and comparison digest for `board.changed` or `job.changed`.
pub(super) struct SnapshotProjection {
    pub digest: String,
    pub data: Value,
}

/// Projects one `tasks.list` page into its comparison digest (ONLY ordered visible task ids,
/// states, assignment/holder, and readiness) and minimal page refresh notice.
pub(super) fn project_board(
    output: &Value,
    after: Option<&str>,
) -> Result<SnapshotProjection, Refusal> {
    let invalid = || Refusal::Internal(format!("{VERB_TASKS_LIST}: unreadable task list output"));
    let tasks = output
        .get("tasks")
        .and_then(Value::as_array)
        .ok_or_else(invalid)?;
    let more = output
        .get("more")
        .and_then(Value::as_bool)
        .ok_or_else(invalid)?;
    let next = opt_str(output.get("next")).ok_or_else(invalid)?;
    let mut hasher = blake3::Hasher::new_derive_key(BOARD_DIGEST_CTX);
    hasher.update(&(tasks.len() as u64).to_le_bytes());
    for pair in tasks {
        hash_board_item(&mut hasher, pair).ok_or_else(invalid)?;
    }
    let digest = hasher.finalize().to_hex()[..DIGEST_HEX].to_string();
    let data = json!({
        "after": after,
        "count": tasks.len(),
        "more": more,
        "next": next,
        "digest": digest,
    });
    Ok(SnapshotProjection { digest, data })
}

fn hash_board_item(hasher: &mut blake3::Hasher, pair: &Value) -> Option<()> {
    let task = pair.as_array()?.get(1)?.as_object()?;
    let id = task.get("task")?.as_str()?;
    let state = task.get("state")?.as_str()?;
    let assignee = opt_str(task.get("assignee"))?;
    let holder = opt_str(task.get("holder"))?;
    let ready = task.get("ready")?.as_bool()?;
    hash_part(hasher, id.as_bytes());
    hash_part(hasher, state.as_bytes());
    hash_opt_part(hasher, assignee.as_deref());
    hash_opt_part(hasher, holder.as_deref());
    hasher.update(&[u8::from(ready)]);
    Some(())
}

/// Projects `gpu.order.bound` output into ONLY the order id and visible status (including
/// blocked, unconfirmed, cancelling, and end cause), never treating placement as start and
/// never leaking private fields or claiming a report is ready.
pub(super) fn project_job(
    output: &Value,
    requested_order: &str,
) -> Result<SnapshotProjection, Refusal> {
    let invalid =
        || Refusal::Internal(format!("{VERB_ORDER_BOUND}: unreadable bound order output"));
    let order = output
        .get("order")
        .and_then(Value::as_object)
        .ok_or_else(invalid)?;
    if order.get("order").and_then(Value::as_str) != Some(requested_order) {
        return Err(invalid());
    }
    let state = order
        .get("state")
        .and_then(|s| s.get("state"))
        .ok_or_else(invalid)?;
    let attempts = order
        .get("attempts")
        .and_then(Value::as_array)
        .ok_or_else(invalid)?;
    let (status, blocked, end) = job_status(order, state, attempts).ok_or_else(invalid)?;
    let cancelling = order.get("cancelled").is_some_and(Value::is_object) && status != "cancelled";
    let digest = job_digest(
        requested_order,
        status,
        &blocked,
        cancelling,
        end.as_deref(),
    );
    let data = json!({
        "order": requested_order,
        "status": status,
        "blocked": blocked,
        "cancelling": cancelling,
        "end": end,
    });
    Ok(SnapshotProjection { digest, data })
}

fn job_status(
    order: &Map<String, Value>,
    state: &Value,
    attempts: &[Value],
) -> Option<(&'static str, Vec<String>, Option<String>)> {
    if let Some(word) = state.as_str() {
        return match word {
            "Done" => Some(("done", Vec::new(), last_end_cause(attempts))),
            "Cancelled" => Some(("cancelled", Vec::new(), cancel_why(order))),
            _ => None,
        };
    }
    let map = state.as_object()?;
    if let Some(open) = map.get("Open") {
        let words = blocker_words(open.get("blocked")?.as_array()?)?;
        let status = if words.is_empty() { "open" } else { "blocked" };
        return Some((status, words, None));
    }
    if let Some(placed) = map.get("Placed") {
        let n = placed.get("n")?.as_u64()?;
        return placed_status(n, attempts);
    }
    if let Some(given_up) = map.get("GivenUp") {
        let why = given_up.get("why")?.as_str()?.to_string();
        return Some(("given_up", Vec::new(), Some(why)));
    }
    None
}

fn placed_status(
    n: u64,
    attempts: &[Value],
) -> Option<(&'static str, Vec<String>, Option<String>)> {
    let attempt = attempts.iter().find_map(|pair| {
        let pair = pair.as_array()?;
        (pair.first()?.as_u64()? == n).then(|| pair.get(1))?
    });
    let Some(attempt) = attempt else {
        return Some(("placed", Vec::new(), None));
    };
    let status = match attempt.get("phase")?.as_str()? {
        "Asked" => "asked",
        "Running" => "running",
        "Stopping" => "stopping",
        "Unconfirmed" => "unconfirmed",
        "Ended" => {
            let cause = attempt
                .pointer("/end/cause")
                .and_then(Value::as_str)
                .map(str::to_string);
            return Some(("ended", Vec::new(), cause));
        }
        _ => return None,
    };
    Some((status, Vec::new(), None))
}

fn blocker_words(list: &[Value]) -> Option<Vec<String>> {
    let mut words = BTreeSet::new();
    for entry in list {
        words.insert(entry.get("word")?.as_str()?.to_string());
    }
    Some(words.into_iter().collect())
}

fn last_end_cause(attempts: &[Value]) -> Option<String> {
    attempts.iter().rev().find_map(|pair| {
        pair.as_array()?
            .get(1)?
            .pointer("/end/cause")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
}

fn cancel_why(order: &Map<String, Value>) -> Option<String> {
    order
        .get("cancelled")
        .and_then(|c| c.get("why"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn job_digest(
    order: &str,
    status: &str,
    blocked: &[String],
    cancelling: bool,
    end: Option<&str>,
) -> String {
    let mut hasher = blake3::Hasher::new_derive_key(JOB_DIGEST_CTX);
    hash_part(&mut hasher, order.as_bytes());
    hash_part(&mut hasher, status.as_bytes());
    hasher.update(&(blocked.len() as u64).to_le_bytes());
    for word in blocked {
        hash_part(&mut hasher, word.as_bytes());
    }
    hasher.update(&[u8::from(cancelling)]);
    hash_opt_part(&mut hasher, end);
    hasher.finalize().to_hex()[..DIGEST_HEX].to_string()
}

/// Formats a Unix millisecond `Moment` as ISO 8601 UTC (`YYYY-MM-DDTHH:MM:SS.sssZ`).
pub(super) fn format_moment(ms: u64) -> String {
    let secs = ms / 1_000;
    let millis = ms % 1_000;
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let sec = rem % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}.{millis:03}Z")
}

/// Howard Hinnant's `civil_from_days`: proleptic Gregorian `(year, month, day)` from Unix days.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i64::from(m <= 2), m, d)
}

fn opt_str(value: Option<&Value>) -> Option<Option<String>> {
    match value {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(text)) => Some(Some(text.clone())),
        Some(_) => None,
    }
}

fn is_id_hex(text: &str) -> bool {
    text.len() == ID_HEX_LEN && text.starts_with("01") && is_lower_hex(text, ID_HEX_LEN)
}

fn is_lower_hex(text: &str, width: usize) -> bool {
    text.len() == width && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn eq_bytes_ct(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.bytes().zip(b.bytes()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn hash_part(hasher: &mut blake3::Hasher, bytes: &[u8]) {
    hasher.update(&(bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
}

fn hash_opt_part(hasher: &mut blake3::Hasher, value: Option<&str>) {
    match value {
        Some(text) => {
            hasher.update(&[1]);
            hash_part(hasher, text.as_bytes());
        }
        None => {
            hasher.update(&[0]);
        }
    }
}

fn ask_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {},
        "additionalProperties": false
    })
}

fn ask_payload_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "turn": {"type": "string"},
            "room": {"type": "string"},
            "thread": {"type": ["string", "null"]},
            "asker": {"type": "string"},
            "messages": {"type": "array", "items": {"type": "string"}}
        },
        "required": ["turn", "room", "thread", "asker", "messages"],
        "additionalProperties": false
    })
}

fn board_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "after": {
                "type": ["string", "null"],
                "pattern": "^01[0-9a-f]{64}$",
                "description": "Optional task id cursor from a previous tasks.list page."
            }
        },
        "additionalProperties": false
    })
}

fn board_payload_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "after": {"type": ["string", "null"]},
            "count": {"type": "integer", "minimum": 0},
            "more": {"type": "boolean"},
            "next": {"type": ["string", "null"]},
            "digest": {"type": "string"}
        },
        "required": ["after", "count", "more", "next", "digest"],
        "additionalProperties": false
    })
}

fn job_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "order": {
                "type": "string",
                "pattern": "^01[0-9a-f]{64}$",
                "description": "Hex id of the lead's placed order to watch."
            }
        },
        "required": ["order"],
        "additionalProperties": false
    })
}

fn job_payload_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "order": {"type": "string"},
            "status": {
                "type": "string",
                "enum": [
                    "open",
                    "blocked",
                    "placed",
                    "asked",
                    "running",
                    "stopping",
                    "unconfirmed",
                    "ended",
                    "done",
                    "given_up",
                    "cancelled"
                ]
            },
            "blocked": {"type": "array", "items": {"type": "string"}},
            "cancelling": {"type": "boolean"},
            "end": {"type": ["string", "null"]}
        },
        "required": ["order", "status", "blocked", "cancelling", "end"],
        "additionalProperties": false
    })
}
