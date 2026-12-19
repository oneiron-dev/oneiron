//! MCP `io.modelcontextprotocol/events` (`events/list` and `events/poll`) backed by live typed
//! reads at the server's configured place.
//!
//! Stateless per poll: replies stay private, no subscriber state is kept, and every poll checks
//! availability and Grants before running the real read verb as the proved seat.

use super::event_reads::{
    ASK_OPEN, AskCursor, AskRef, CursorState, DESCRIPTORS, DoorRead, EventDescriptor, EventKind,
    SnapshotProjection, ValidatedArgs, ask_cursor_for, ask_prefix_digest, cursor_bind,
    decode_cursor, descriptor, encode_cursor, format_moment, poll_interval_ms, project_asks,
    project_board, project_job, read_verb, validate_args, verb_available_and_granted,
};
use super::{
    CAPABILITIES_KEY, Group, Refusal, Replies, Request, Server, framed, framed_error, queries,
};
use crate::{head, kind};
use serde_json::{Map, Value, json};

const EVENTS_EXTENSION: &str = "io.modelcontextprotocol/events";
const EVENTS_LIST: &str = "events/list";
const EVENTS_POLL: &str = "events/poll";

const POLL_PARAM_KEYS: [&str; 6] = [
    "_meta",
    "name",
    "arguments",
    "cursor",
    "maxEvents",
    "maxAgeMs",
];

/// The events group: `events/list` and `events/poll`, both new in revision 2026-07-28, adding
/// `io.modelcontextprotocol/events: {}` to `capabilities.extensions`.
pub(super) const GROUP: Group = Group {
    methods: &[EVENTS_LIST, EVENTS_POLL],
    fresh: &[EVENTS_LIST, EVENTS_POLL],
    capabilities,
    answer,
};

/// Advertises `io.modelcontextprotocol/events: {}` in `capabilities.extensions`, preserving any
/// sibling extensions (such as `io.modelcontextprotocol/tasks`) already registered.
fn capabilities(all: &mut Map<String, Value>) {
    let extensions = all
        .entry("extensions")
        .or_insert_with(|| Value::Object(Map::new()));
    if let Some(map) = extensions.as_object_mut() {
        map.insert(EVENTS_EXTENSION.into(), json!({}));
    }
}

/// Serves `events/list` and `events/poll` only when the request declares the events add-on in
/// `params._meta["io.modelcontextprotocol/clientCapabilities"].extensions`.
fn answer(server: &Server, replies: &Replies, request: &Request) -> Result<Value, Refusal> {
    if !declares_events(request.params) {
        return Err(Refusal::Method(format!(
            "{} requires the {EVENTS_EXTENSION} add-on in clientCapabilities.extensions",
            request.method
        )));
    }
    match request.method {
        EVENTS_LIST => listed(server, request.params),
        EVENTS_POLL => polled(server, replies, request),
        other => Err(Refusal::Method(format!(
            "unsupported events method {other}"
        ))),
    }
}

fn declares_events(params: &Map<String, Value>) -> bool {
    params
        .get("_meta")
        .and_then(|meta| meta.get(CAPABILITIES_KEY))
        .and_then(|caps| caps.get("extensions"))
        .and_then(|ext| ext.get(EVENTS_EXTENSION))
        .is_some_and(Value::is_object)
}

/// `events/list`: sorted by exact name, containing ONLY event types whose backing read verb is
/// installed, available on this host, and granted to the proved seat.
fn listed(server: &Server, params: &Map<String, Value>) -> Result<Value, Refusal> {
    for key in params.keys() {
        if key != "_meta" && key != "cursor" {
            return Err(Refusal::Params(format!(
                "{EVENTS_LIST} does not accept param {key:?}"
            )));
        }
    }
    if let Some(cursor) = params.get("cursor") {
        let shown = head(&cursor.to_string());
        return Err(Refusal::Params(format!(
            "{EVENTS_LIST} gives every event type on one page: the cursor {shown} names none"
        )));
    }
    let verbs = server.verbs().map_err(Refusal::of)?;
    let mut descriptors: Vec<&EventDescriptor> = DESCRIPTORS
        .iter()
        .filter(|desc| verb_available_and_granted(&verbs, desc.verb))
        .collect();
    descriptors.sort_by_key(|desc| desc.name);
    let mut events = Vec::with_capacity(descriptors.len());
    for desc in descriptors {
        events.push(checked_event_type(desc)?);
    }
    Ok(json!({"events": events}))
}

fn checked_event_type(desc: &EventDescriptor) -> Result<Value, Refusal> {
    let input_schema = (desc.input_schema)();
    let payload_schema = (desc.payload_schema)();
    let fault = queries::root_fault(&input_schema, "inputSchema", true)
        .or_else(|| queries::root_fault(&payload_schema, "payloadSchema", true));
    if let Some(why) = fault {
        return Err(Refusal::Internal(format!(
            "event type {} has an invalid JSON Schema 2020-12: {why}",
            desc.name
        )));
    }
    Ok(json!({
        "name": desc.name,
        "description": desc.description,
        "delivery": ["poll"],
        "inputSchema": input_schema,
        "payloadSchema": payload_schema,
    }))
}

struct PollParams<'a> {
    name: &'a str,
    arguments: Option<&'a Map<String, Value>>,
    cursor: Option<&'a str>,
    max_events: Option<u64>,
    max_age_ms: Option<u64>,
}

fn parse_poll_params(params: &Map<String, Value>) -> Result<PollParams<'_>, Refusal> {
    for key in params.keys() {
        if !POLL_PARAM_KEYS.contains(&key.as_str()) {
            return Err(Refusal::Params(format!(
                "{EVENTS_POLL} does not accept param {key:?}"
            )));
        }
    }
    let name = match params.get("name") {
        Some(Value::String(name)) => name.as_str(),
        Some(other) => {
            return Err(Refusal::Params(format!(
                "params.name is {}: an event type name is a text",
                kind(other)
            )));
        }
        None => {
            return Err(Refusal::Params(
                "params.name is missing: events/poll names the event type".into(),
            ));
        }
    };
    let arguments = match params.get("arguments") {
        None => None,
        Some(Value::Object(map)) => Some(map),
        Some(other) => {
            return Err(Refusal::Params(format!(
                "params.arguments is {}: arguments must be an object",
                kind(other)
            )));
        }
    };
    let cursor = match params.get("cursor") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.as_str()),
        Some(other) => {
            return Err(Refusal::Params(format!(
                "params.cursor is {}: cursor must be a string or null",
                kind(other)
            )));
        }
    };
    let max_events = parse_min_u64(params.get("maxEvents"), "maxEvents", 1)?;
    let max_age_ms = parse_min_u64(params.get("maxAgeMs"), "maxAgeMs", 0)?;
    Ok(PollParams {
        name,
        arguments,
        cursor,
        max_events,
        max_age_ms,
    })
}

fn parse_min_u64(value: Option<&Value>, field: &str, min: u64) -> Result<Option<u64>, Refusal> {
    let Some(value) = value else {
        return Ok(None);
    };
    match value.as_u64() {
        Some(n) if n >= min => Ok(Some(n)),
        _ => Err(Refusal::Params(format!(
            "params.{field} must be an integer >= {min}"
        ))),
    }
}

/// `events/poll`: validates params and args, verifies availability and Grant via live
/// `pack.list_verbs`, validates the bound cursor, runs the real typed read at the configured
/// place as the proved seat, and formats occurrences within `maxEvents` and `replies.budget`.
fn polled(server: &Server, replies: &Replies, request: &Request) -> Result<Value, Refusal> {
    let poll = parse_poll_params(request.params)?;
    let desc = descriptor(poll.name)
        .ok_or_else(|| Refusal::Params(format!("unknown event type {}", head(poll.name))))?;
    let args = validate_args(desc.kind, poll.arguments)?;
    let verbs = server.verbs().map_err(Refusal::of)?;
    if !verb_available_and_granted(&verbs, desc.verb) {
        return Err(Refusal::Params(format!(
            "event type {} is not available or not granted for this seat at this place",
            desc.name
        )));
    }
    let bind = cursor_bind(server, desc.name, &args.canonical());
    let cursor = poll
        .cursor
        .map(|raw| decode_cursor(raw, &bind, desc.kind))
        .transpose()?;
    let read = read_verb(server, desc.verb, args.door_args())?;
    let next_poll_ms = poll_interval_ms(server)?;
    deliver(
        request.id,
        replies.budget,
        desc,
        &args,
        &bind,
        cursor,
        &read,
        poll.max_events,
        poll.max_age_ms,
        next_poll_ms,
    )
}

#[allow(clippy::too_many_arguments)]
fn deliver(
    id: &Value,
    budget: usize,
    desc: &EventDescriptor,
    args: &ValidatedArgs,
    bind: &str,
    cursor: Option<CursorState>,
    read: &DoorRead,
    max_events: Option<u64>,
    max_age_ms: Option<u64>,
    next_poll_ms: u64,
) -> Result<Value, Refusal> {
    match desc.kind {
        EventKind::AskOpen => {
            let prev = match cursor {
                None => None,
                Some(CursorState::Ask(ask)) => Some(ask),
                Some(_) => {
                    return Err(Refusal::Params(
                        "events/poll: invalid or mismatched cursor".into(),
                    ));
                }
            };
            let asks = project_asks(&read.output)?;
            poll_asks(
                id,
                budget,
                bind,
                prev,
                &asks,
                read.receipt_at,
                max_events,
                max_age_ms,
                next_poll_ms,
            )
        }
        EventKind::BoardChanged => {
            let projection = project_board(&read.output, args.after())?;
            poll_snapshot(
                id,
                budget,
                desc.name,
                bind,
                cursor,
                projection,
                read.receipt_at,
                next_poll_ms,
            )
        }
        EventKind::JobChanged => {
            let order = args
                .order()
                .ok_or_else(|| Refusal::Internal("missing validated order id".into()))?;
            let projection = project_job(&read.output, order)?;
            poll_snapshot(
                id,
                budget,
                desc.name,
                bind,
                cursor,
                projection,
                read.receipt_at,
                next_poll_ms,
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn poll_asks(
    id: &Value,
    budget: usize,
    bind: &str,
    prev: Option<AskCursor>,
    asks: &[AskRef],
    receipt_at: u64,
    max_events: Option<u64>,
    max_age_ms: Option<u64>,
    next_poll_ms: u64,
) -> Result<Value, Refusal> {
    let (base_len, truncated) = ask_window(prev, asks, receipt_at, max_age_ms);
    let pending = &asks[base_len..];
    let cap = max_events
        .and_then(|n| usize::try_from(n).ok())
        .map_or(pending.len(), |n| pending.len().min(n));
    let build = |take: usize| {
        let delivered = &asks[..base_len + take];
        let next_cursor = encode_cursor(bind, &CursorState::Ask(ask_cursor_for(delivered)));
        let events: Vec<Value> = pending[..take].iter().map(AskRef::occurrence).collect();
        json!({
            "events": events,
            "cursor": next_cursor,
            "truncated": truncated,
            "hasMore": take < pending.len(),
            "nextPollMs": next_poll_ms,
        })
    };
    if cap == 0 {
        let result = build(0);
        return check_budget(id, budget, ASK_OPEN, result);
    }
    if budget == 0 {
        return Ok(build(cap));
    }
    fit_ask_batch(id, budget, cap, build)
}

/// Computes `(base_len, truncated)` for `ask.open`:
/// - `cursor == None`: starts at 0 and ignores `maxAgeMs`.
/// - `cursor == Some(prev)`: continues past the delivered prefix iff it still matches `(count,
///   digest)`; otherwise rebases onto the full visible set (0) so a late older ask is never
///   silently skipped. Applies `maxAgeMs` only on a non-null cursor, setting `truncated = true`
///   only when older pending asks were actually skipped.
fn ask_window(
    prev: Option<AskCursor>,
    asks: &[AskRef],
    receipt_at: u64,
    max_age_ms: Option<u64>,
) -> (usize, bool) {
    let Some(prev) = prev else {
        return (0, false);
    };
    let start = if prefix_agrees(&prev, asks) {
        prefix_len(&prev, asks)
    } else {
        0
    };
    let Some(max_age) = max_age_ms else {
        return (start, false);
    };
    let floor = receipt_at.saturating_sub(max_age);
    let skipped = asks[start..].partition_point(|ask| ask.at < floor);
    (start + skipped, skipped > 0)
}

fn prefix_len(prev: &AskCursor, asks: &[AskRef]) -> usize {
    match prev {
        AskCursor::Empty { .. } => 0,
        AskCursor::At { at, turn, .. } => {
            asks.partition_point(|ask| (ask.at, ask.turn.as_str()) <= (*at, turn.as_str()))
        }
    }
}

fn prefix_agrees(prev: &AskCursor, asks: &[AskRef]) -> bool {
    let len = prefix_len(prev, asks);
    let (expected_count, expected_digest) = match prev {
        AskCursor::Empty { digest } => (0, digest.as_str()),
        AskCursor::At { count, digest, .. } => (count.get(), digest.as_str()),
    };
    len as u64 == expected_count && ask_prefix_digest(&asks[..len]) == expected_digest
}

/// Finds the largest non-empty batch `1..=cap` whose framed JSON-RPC response fits within
/// `budget`. When even 1 event exceeds `budget`, refuses cleanly without advancing position.
fn fit_ask_batch(
    id: &Value,
    budget: usize,
    cap: usize,
    build: impl Fn(usize) -> Value,
) -> Result<Value, Refusal> {
    let first = build(1);
    let first_len = framed(id, &first).len();
    if first_len > budget {
        return Err(budget_refusal(id, budget, ASK_OPEN, first_len));
    }
    let mut lo = 1usize;
    let mut hi = cap;
    let mut best = first;
    while lo < hi {
        let mid = lo + (hi - lo + 1) / 2;
        let candidate = build(mid);
        if framed(id, &candidate).len() <= budget {
            lo = mid;
            best = candidate;
        } else {
            hi = mid - 1;
        }
    }
    Ok(best)
}

#[allow(clippy::too_many_arguments)]
fn poll_snapshot(
    id: &Value,
    budget: usize,
    name: &str,
    bind: &str,
    cursor: Option<CursorState>,
    projection: SnapshotProjection,
    receipt_at: u64,
    next_poll_ms: u64,
) -> Result<Value, Refusal> {
    let (changed, generation) = match cursor {
        None => (true, 0),
        Some(CursorState::Snapshot { generation, digest }) if digest == projection.digest => {
            (false, generation)
        }
        Some(CursorState::Snapshot { generation, .. }) => {
            let next = generation
                .checked_add(1)
                .ok_or_else(|| Refusal::Internal("snapshot generation overflow".into()))?;
            (true, next)
        }
        Some(_) => {
            return Err(Refusal::Params(
                "events/poll: invalid or mismatched cursor".into(),
            ));
        }
    };
    let next_cursor = encode_cursor(
        bind,
        &CursorState::Snapshot {
            generation,
            digest: projection.digest.clone(),
        },
    );
    let events = if changed {
        vec![json!({
            "eventId": format!("{name}:g{generation}:{}", projection.digest),
            "name": name,
            "timestamp": format_moment(receipt_at),
            "data": projection.data,
        })]
    } else {
        Vec::new()
    };
    let result = json!({
        "events": events,
        "cursor": next_cursor,
        "truncated": false,
        "hasMore": false,
        "nextPollMs": next_poll_ms,
    });
    check_budget(id, budget, name, result)
}

fn check_budget(id: &Value, budget: usize, name: &str, result: Value) -> Result<Value, Refusal> {
    if budget > 0 {
        let needed = framed(id, &result).len();
        if needed > budget {
            return Err(budget_refusal(id, budget, name, needed));
        }
    }
    Ok(result)
}

/// Builds an actionable JSON-RPC error whose framed line obeys `budget` when no whole occurrence
/// fits, leaving the caller's persisted cursor untouched.
fn budget_refusal(id: &Value, budget: usize, name: &str, needed: usize) -> Refusal {
    let full = format!(
        "events/poll: reply budget ({budget} bytes) cannot fit one {name} event ({needed} bytes); raise --reply-budget"
    );
    if framed_error(id, Refusal::Params(full.clone())).len() <= budget {
        return Refusal::Params(full);
    }
    let base = framed_error(id, Refusal::Params(String::new())).len();
    let room = budget.saturating_sub(base);
    Refusal::Params(full[..room.min(full.len())].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OwnKey;
    use host_node::forms::Forms;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread;

    const EVENTS_META: &str = concat!(
        r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","#,
        r#""io.modelcontextprotocol/clientCapabilities":{"extensions":{"io.modelcontextprotocol/events":{}}}}"#
    );

    const PLAIN_META: &str = concat!(
        r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","#,
        r#""io.modelcontextprotocol/clientCapabilities":{}}"#
    );

    fn id_hex(byte: u8) -> String {
        format!("01{}", format!("{byte:02x}").repeat(32))
    }

    fn req_with(meta: &str, id: u64, method: &str, params: &str) -> String {
        let comma = if params.is_empty() { "" } else { "," };
        format!(
            r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{{{params}{comma}{meta}}}}}"#
        )
    }

    fn events_req(id: u64, method: &str, params: &str) -> String {
        req_with(EVENTS_META, id, method, params)
    }

    fn plain_req(id: u64, method: &str, params: &str) -> String {
        req_with(PLAIN_META, id, method, params)
    }

    fn call_json(server: &Server, replies: &Replies, line: &str) -> Value {
        serde_json::from_str(&server.answer_within(replies, line).unwrap()).unwrap()
    }

    struct MockDoor {
        path: PathBuf,
        dir: PathBuf,
        calls: Arc<AtomicUsize>,
        handler: Arc<Mutex<Box<dyn Fn(&str, &Value) -> Value + Send>>>,
    }

    impl MockDoor {
        fn start(name: &str, handler: impl Fn(&str, &Value) -> Value + Send + 'static) -> MockDoor {
            let dir = std::env::temp_dir().join(format!(
                "host-mcp-events-{name}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("door");
            let listener = UnixListener::bind(&path).unwrap();
            let calls = Arc::new(AtomicUsize::new(0));
            let counted = calls.clone();
            let shared: Arc<Mutex<Box<dyn Fn(&str, &Value) -> Value + Send>>> =
                Arc::new(Mutex::new(Box::new(handler)));
            let serve = shared.clone();
            thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { return };
                    let mut line = String::new();
                    if BufReader::new(&stream).read_line(&mut line).is_err() {
                        continue;
                    }
                    let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                        continue;
                    };
                    if msg["method"] == "stop" {
                        let reply = json!({"jsonrpc": "2.0", "id": msg["id"], "result": {}});
                        let _ = writeln!(stream, "{reply}");
                        return;
                    }
                    let verb = msg["params"]["verb"].as_str().unwrap_or_default();
                    let args = &msg["params"]["args"];
                    if msg["method"] == "beat" {
                        let reply =
                            json!({"jsonrpc": "2.0", "id": msg["id"], "result": {"beat": true}});
                        let _ = writeln!(stream, "{reply}");
                        continue;
                    }
                    counted.fetch_add(1, Ordering::SeqCst);
                    let body = (serve.lock().unwrap())(verb, args);
                    let reply = if body.get("error").is_some() {
                        json!({"jsonrpc": "2.0", "id": msg["id"], "error": body["error"]})
                    } else {
                        json!({"jsonrpc": "2.0", "id": msg["id"], "result": body})
                    };
                    let _ = writeln!(stream, "{reply}");
                }
            });
            MockDoor {
                path,
                dir,
                calls,
                handler: shared,
            }
        }

        fn set_handler(&self, handler: impl Fn(&str, &Value) -> Value + Send + 'static) {
            *self.handler.lock().unwrap() = Box::new(handler);
        }

        fn server(&self, place: Option<&str>) -> Server {
            Server {
                door: self.path.clone(),
                key: None,
                folder: None,
                place: place.map(str::to_string),
                forms: Forms::walked(&[]),
            }
        }
    }

    impl Drop for MockDoor {
        fn drop(&mut self) {
            let _ = host_node::door::ask(&self.path, "stop", &json!({}));
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn done_out(output: Value, at: u64) -> Value {
        json!({"answer": "done", "output": output, "receipt": {"at": at}})
    }

    fn verb_entry(name: &str, granted: bool, not_here: Value, writes: bool) -> Value {
        json!({
            "name": name,
            "owner": "pack",
            "input": "pack.in",
            "output": "pack.out",
            "writes": writes,
            "power": name,
            "granted": granted,
            "not_here": not_here,
        })
    }

    fn setting_poll(ms: i64) -> Value {
        done_out(
            json!({
                "mark": "Risky",
                "source": "Default",
                "value": {"Map": {"mcp": {"Map": {"poll_ms": {"Int": ms}}}}}
            }),
            1_700_000_000_000,
        )
    }

    #[test]
    fn capabilities_preserves_existing_extensions() {
        let mut caps = Map::new();
        caps.insert(
            "extensions".into(),
            json!({"io.modelcontextprotocol/tasks": {}}),
        );
        capabilities(&mut caps);
        assert_eq!(
            caps["extensions"],
            json!({
                "io.modelcontextprotocol/tasks": {},
                "io.modelcontextprotocol/events": {}
            })
        );
    }

    #[test]
    fn format_moment_matches_known_utc_vectors() {
        assert_eq!(format_moment(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(format_moment(1_700_000_000_123), "2023-11-14T22:13:20.123Z");
        assert_eq!(format_moment(1_709_251_199_999), "2024-02-29T23:59:59.999Z");
    }

    #[test]
    fn undeclared_addon_refuses_events_without_calling_door() {
        let door = MockDoor::start("undeclared", |_, _| {
            panic!("door must never be touched without events add-on")
        });
        let server = door.server(Some(r#"{"world":"a"}"#));
        let replies = Replies::new(0);
        for (method, params) in [
            ("events/list", ""),
            ("events/poll", r#""name":"ask.open","arguments":{}"#),
        ] {
            let ans = call_json(&server, &replies, &plain_req(1, method, params));
            assert_eq!(ans["error"]["code"], -32601, "{method}: {ans}");
            assert!(ans.get("result").is_none());
        }
        for method in ["events/stream", "events/subscribe", "events/unsubscribe"] {
            let ans = call_json(&server, &replies, &events_req(2, method, ""));
            assert_eq!(ans["error"]["code"], -32601, "{method}: {ans}");
        }
        for raw in [
            r#"{"jsonrpc":"2.0","id":3,"method":"events/list"}"#,
            r#"{"jsonrpc":"2.0","id":4,"method":"events/poll","params":{"name":"ask.open"}}"#,
        ] {
            let ans = call_json(&server, &replies, raw);
            assert_eq!(ans["error"]["code"], -32602, "{raw}: {ans}");
        }
        assert_eq!(door.calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn events_list_filters_grants_availability_and_sorts() {
        let door = MockDoor::start("list-filter", |verb, _| match verb {
            "pack.list_verbs" => done_out(
                json!([
                    verb_entry("gpu.order.bound", true, Value::Null, false),
                    verb_entry("tasks.list", false, Value::Null, false),
                    verb_entry("talk.read.asks", true, json!({"in_force": "0.3.0"}), false),
                ]),
                1_700_000_000_000,
            ),
            other => panic!("unexpected verb {other}"),
        });
        let server = door.server(Some(r#"{"world":"a"}"#));
        let replies = Replies::new(0);
        let listed = call_json(&server, &replies, &events_req(1, "events/list", ""));
        assert_eq!(listed["result"]["resultType"], "complete");
        let events = listed["result"]["events"].as_array().unwrap();
        assert_eq!(events.len(), 1, "{listed}");
        assert_eq!(events[0]["name"], "job.changed");
        assert_eq!(events[0]["delivery"], json!(["poll"]));
        assert_eq!(events[0]["inputSchema"]["type"], "object");
        assert!(events[0]["payloadSchema"].is_object());

        door.set_handler(|verb, _| match verb {
            "pack.list_verbs" => done_out(
                json!([
                    verb_entry("gpu.order.bound", true, Value::Null, false),
                    verb_entry("talk.read.asks", true, Value::Null, false),
                    verb_entry("tasks.list", true, Value::Null, false),
                ]),
                1_700_000_000_000,
            ),
            other => panic!("unexpected verb {other}"),
        });
        let listed = call_json(&server, &replies, &events_req(2, "events/list", ""));
        let names: Vec<&str> = listed["result"]["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["ask.open", "board.changed", "job.changed"]);

        let bad_cursor = call_json(
            &server,
            &replies,
            &events_req(3, "events/list", r#""cursor":"x""#),
        );
        assert_eq!(bad_cursor["error"]["code"], -32602);
    }

    #[test]
    fn poll_rejects_arbitrary_params_unknown_names_and_door_refusals() {
        let door = MockDoor::start("reject-poll", |verb, _| match verb {
            "pack.list_verbs" => done_out(
                json!([
                    verb_entry("talk.read.asks", true, Value::Null, false),
                    verb_entry("tasks.list", true, Value::Null, false),
                    verb_entry("gpu.order.bound", true, Value::Null, false),
                ]),
                1_700_000_000_000,
            ),
            "talk.read.asks" => json!({
                "error": {"code": 1, "message": "grant.missing_power: denied"}
            }),
            "tasks.list" => json!({"answer": "held", "held": {"ask": "x"}, "receipt": {"at": 1}}),
            other => panic!("unexpected verb {other}"),
        });
        let server = door.server(Some(r#"{"world":"a"}"#));
        let replies = Replies::new(0);
        for bad in [
            r#""name":"ask.open","verb":"notes.create""#,
            r#""name":"ask.open","place":{"world":"other"}"#,
            r#""name":"ask.open","who":"someone""#,
            r#""name":"ask.open","table":"memory.entity""#,
            r#""name":"ask.open","filter":"true""#,
            r#""name":"ask.open","handler":"shell""#,
            r#""name":"notes.list","arguments":{}"#,
            r#""name":"ask.open","arguments":{"who":"alice"}"#,
            r#""name":"board.changed","arguments":{"asked":"0100"}"#,
            r#""name":"board.changed","arguments":{"after":"not-hex"}"#,
            r#""name":"job.changed","arguments":{}"#,
            r#""name":"job.changed","arguments":{"order":"not-hex"}"#,
            r#""name":"ask.open","maxEvents":0"#,
            r#""name":"ask.open","maxEvents":-1"#,
            r#""name":"ask.open","maxAgeMs":-5"#,
            r#""name":"ask.open","arguments":null"#,
        ] {
            let ans = call_json(&server, &replies, &events_req(1, "events/poll", bad));
            assert_eq!(ans["error"]["code"], -32602, "{bad}: {ans}");
        }
        // Door refusal and held answers must NEVER become empty successful polls.
        let refused = call_json(
            &server,
            &replies,
            &events_req(2, "events/poll", r#""name":"ask.open","arguments":{}"#),
        );
        assert!(refused.get("result").is_none() && refused["error"]["code"] == -32603);
        let held = call_json(
            &server,
            &replies,
            &events_req(3, "events/poll", r#""name":"board.changed","arguments":{}"#),
        );
        assert!(held.get("result").is_none() && held["error"]["code"] == -32603);
    }

    #[test]
    fn ask_open_rebases_on_late_or_answered_and_respects_budget_and_max_age() {
        let t1 = id_hex(0x11);
        let t2 = id_hex(0x22);
        let t0 = id_hex(0x05);
        let room = id_hex(0xaa);
        let asker = id_hex(0xbb);
        let m1 = id_hex(0xc1);
        let m2 = id_hex(0xc2);
        let m0 = id_hex(0xc0);
        let make_ask = |turn: &str, at: u64, msg: &str, secret: &str| {
            json!({
                "turn": turn,
                "room": room,
                "thread": null,
                "asker": asker,
                "at": at,
                "messages": [msg],
                "text": secret,
            })
        };
        let asks_state = Arc::new(Mutex::new(vec![
            make_ask(&t2, 2_000, &m2, "SECRET_BODY_TWO"),
            make_ask(&t1, 1_000, &m1, "SECRET_BODY_ONE"),
        ]));
        let state_ref = asks_state.clone();
        let door = MockDoor::start("asks-flow", move |verb, _| match verb {
            "pack.list_verbs" => done_out(
                json!([verb_entry("talk.read.asks", true, Value::Null, false)]),
                10_000,
            ),
            "talk.read.asks" => done_out(json!({"asks": *state_ref.lock().unwrap()}), 10_000),
            "setting.read" => setting_poll(7_500),
            other => panic!("unexpected verb {other}"),
        });
        let server = door.server(Some(r#"{"world":"a"}"#));
        let replies = Replies::new(0);

        // First poll with maxEvents: 1 yields oldest ask (t1), no body leaked.
        let p1 = call_json(
            &server,
            &replies,
            &events_req(
                1,
                "events/poll",
                r#""name":"ask.open","arguments":{},"cursor":null,"maxEvents":1"#,
            ),
        );
        let p1_text = p1.to_string();
        assert!(!p1_text.contains("SECRET_BODY"), "body leaked: {p1_text}");
        assert_eq!(p1["result"]["nextPollMs"], 7_500);
        assert_eq!(p1["result"]["hasMore"], true);
        assert_eq!(p1["result"]["truncated"], false);
        assert_eq!(p1["result"]["events"].as_array().unwrap().len(), 1);
        assert_eq!(p1["result"]["events"][0]["data"]["turn"], t1);
        assert_eq!(p1["result"]["events"][0]["timestamp"], format_moment(1_000));
        let c1 = p1["result"]["cursor"].as_str().unwrap().to_string();

        // Late older ask t0 (at=500) appears before watermark t1 (at=1000) -> rebase delivers t0!
        asks_state
            .lock()
            .unwrap()
            .push(make_ask(&t0, 500, &m0, "SECRET_BODY_ZERO"));
        let p2 = call_json(
            &server,
            &replies,
            &events_req(
                2,
                "events/poll",
                &format!(r#""name":"ask.open","arguments":{{}},"cursor":"{c1}""#),
            ),
        );
        let turns: Vec<&str> = p2["result"]["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["data"]["turn"].as_str().unwrap())
            .collect();
        assert_eq!(turns, vec![t0.as_str(), t1.as_str(), t2.as_str()]);
        assert_eq!(p2["result"]["hasMore"], false);
        assert_eq!(p2["result"]["truncated"], false);
        let c2 = p2["result"]["cursor"].as_str().unwrap().to_string();

        // Unchanged -> empty occurrences.
        let p3 = call_json(
            &server,
            &replies,
            &events_req(
                3,
                "events/poll",
                &format!(r#""name":"ask.open","arguments":{{}},"cursor":"{c2}""#),
            ),
        );
        assert_eq!(p3["result"]["events"], json!([]));
        assert_eq!(p3["result"]["hasMore"], false);

        // maxAgeMs on non-null cursor when rebase occurs skips asks older than floor and signals truncated.
        asks_state.lock().unwrap().remove(0); // remove t2 so prefix disagrees
        let p4 = call_json(
            &server,
            &replies,
            &events_req(
                4,
                "events/poll",
                &format!(r#""name":"ask.open","arguments":{{}},"cursor":"{c2}","maxAgeMs":9200"#),
            ),
        );
        // receipt_at = 10_000, floor = 800 -> t0 (500) skipped, t1 (1_000) kept!
        assert_eq!(p4["result"]["truncated"], true, "{p4}");
        let kept: Vec<&str> = p4["result"]["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["data"]["turn"].as_str().unwrap())
            .collect();
        assert_eq!(kept, vec![t1.as_str()]);

        // Tiny reply budget that cannot fit one ask -> actionable error within budget, position preserved.
        let tiny = Replies::new(220);
        let raw_err = server
            .answer_within(
                &tiny,
                &events_req(5, "events/poll", r#""name":"ask.open","arguments":{}"#),
            )
            .unwrap();
        assert!(raw_err.len() <= 220, "{} > 220: {raw_err}", raw_err.len());
        let parsed_err: Value = serde_json::from_str(&raw_err).unwrap();
        assert_eq!(parsed_err["error"]["code"], -32602, "{parsed_err}");

        // Foreign place or keyed reader cannot use cursor c2.
        let other_place = door.server(Some(r#"{"world":"b"}"#));
        let foreign = call_json(
            &other_place,
            &replies,
            &events_req(
                6,
                "events/poll",
                &format!(r#""name":"ask.open","arguments":{{}},"cursor":"{c2}""#),
            ),
        );
        assert_eq!(foreign["error"]["code"], -32602, "{foreign}");

        let key_dir_a = door.dir.join("key-a");
        let key_dir_b = door.dir.join("key-b");
        let keyed_a = Server {
            key: Some(OwnKey::make(&key_dir_a).unwrap()),
            ..door.server(Some(r#"{"world":"a"}"#))
        };
        let keyed_b = Server {
            key: Some(OwnKey::make(&key_dir_b).unwrap()),
            ..door.server(Some(r#"{"world":"a"}"#))
        };
        let bind_a = cursor_bind(&keyed_a, ASK_OPEN, "{}");
        let bind_b = cursor_bind(&keyed_b, ASK_OPEN, "{}");
        assert_ne!(bind_a, bind_b);
        assert!(decode_cursor(&c2, &bind_a, EventKind::AskOpen).is_err());
        let cursor_a = encode_cursor(
            &bind_a,
            &CursorState::Ask(AskCursor::Empty {
                digest: ask_prefix_digest(&[]),
            }),
        );
        assert!(decode_cursor(&cursor_a, &bind_b, EventKind::AskOpen).is_err());
        assert!(decode_cursor(&cursor_a, &bind_a, EventKind::AskOpen).is_ok());

        // Mid-sized budget fits 1 ask at a time (not truncated), advancing cursor per event across restarts.
        let one_line = server
            .answer_within(
                &replies,
                &events_req(
                    8,
                    "events/poll",
                    r#""name":"ask.open","arguments":{},"cursor":null,"maxEvents":1"#,
                ),
            )
            .unwrap();
        let mid_budget = one_line.len() + 20;
        let mid = Replies::new(mid_budget);
        let first_page_raw = server
            .answer_within(
                &mid,
                &events_req(9, "events/poll", r#""name":"ask.open","arguments":{}"#),
            )
            .unwrap();
        assert!(first_page_raw.len() <= mid_budget);
        let first_page: Value = serde_json::from_str(&first_page_raw).unwrap();
        assert_eq!(first_page["result"]["events"].as_array().unwrap().len(), 1);
        assert_eq!(first_page["result"]["hasMore"], true);
        assert_eq!(first_page["result"]["truncated"], false);
        let mid_c1 = first_page["result"]["cursor"].as_str().unwrap().to_string();
        // Fresh server instance (simulating restart) resumes at the second ask.
        let restarted = door.server(Some(r#"{"world":"a"}"#));
        let second_page_raw = restarted
            .answer_within(
                &Replies::new(mid_budget),
                &events_req(
                    10,
                    "events/poll",
                    &format!(r#""name":"ask.open","arguments":{{}},"cursor":"{mid_c1}""#),
                ),
            )
            .unwrap();
        assert!(second_page_raw.len() <= mid_budget);
        let second_page: Value = serde_json::from_str(&second_page_raw).unwrap();
        assert_eq!(second_page["result"]["events"].as_array().unwrap().len(), 1);
        assert_eq!(second_page["result"]["hasMore"], false);
        assert_eq!(second_page["result"]["truncated"], false);
        assert_eq!(second_page["result"]["events"][0]["data"]["turn"], t1);
    }

    #[test]
    fn board_and_job_snapshots_distinguish_return_to_earlier_state_and_strip_private_fields() {
        let task_id = id_hex(0x33);
        let order_id = id_hex(0x44);
        let board_state = Arc::new(Mutex::new((
            json!({"tasks": [], "more": false, "unreadable": 0, "next": null}),
            1_700_000_001_000u64,
        )));
        let job_state = Arc::new(Mutex::new((
            json!({
                "order": {
                    "order": order_id,
                    "row": {"workload": id_hex(0x99), "secret_field": "PRIVATE_WORKLOAD"},
                    "state": {"state": {"Placed": {"n": 1}}, "tries_by_cause": {}, "retry_not_before": null},
                    "cancelled": null,
                    "placements": [[1, {"machine": id_hex(0x88), "devices": ["gpu0"], "key": id_hex(0x77)}]],
                    "attempts": [],
                    "outputs": [[1, "report.md", {"bytes": 123}]]
                },
                "ticket": {"secret": "PRIVATE_TICKET"},
                "authorised_by": id_hex(0x66)
            }),
            1_700_000_002_000u64,
        )));
        let b_ref = board_state.clone();
        let j_ref = job_state.clone();
        let door = MockDoor::start("snap-flow", move |verb, _| match verb {
            "pack.list_verbs" => done_out(
                json!([
                    verb_entry("tasks.list", true, Value::Null, false),
                    verb_entry("gpu.order.bound", true, Value::Null, false),
                ]),
                1_700_000_000_000,
            ),
            "tasks.list" => {
                let (out, at) = b_ref.lock().unwrap().clone();
                done_out(out, at)
            }
            "gpu.order.bound" => {
                let (out, at) = j_ref.lock().unwrap().clone();
                done_out(out, at)
            }
            "setting.read" => json!({
                "error": {"code": 1, "message": "unknown", "data": {"word": "setting.unknown_key"}}
            }),
            other => panic!("unexpected verb {other}"),
        });
        let server = door.server(Some(r#"{"world":"a"}"#));
        let replies = Replies::new(0);

        // First poll on empty board -> 1 snapshot, fallback nextPollMs 5000.
        let b0 = call_json(
            &server,
            &replies,
            &events_req(1, "events/poll", r#""name":"board.changed","arguments":{}"#),
        );
        assert_eq!(b0["result"]["nextPollMs"], 5_000);
        assert_eq!(b0["result"]["events"].as_array().unwrap().len(), 1);
        assert_eq!(b0["result"]["events"][0]["data"]["count"], 0);
        let ev0 = b0["result"]["events"][0]["eventId"]
            .as_str()
            .unwrap()
            .to_string();
        let bc0 = b0["result"]["cursor"].as_str().unwrap().to_string();

        // Add one task -> change fires; changing ONLY `line` does NOT fire.
        *board_state.lock().unwrap() = (
            json!({
                "tasks": [[0, {"task": task_id, "line": "TITLE_ONE", "state": "Open", "assignee": null, "holder": null, "ready": true}]],
                "more": false, "unreadable": 0, "next": null
            }),
            1_700_000_003_000,
        );
        let b1 = call_json(
            &server,
            &replies,
            &events_req(
                2,
                "events/poll",
                &format!(r#""name":"board.changed","arguments":{{}},"cursor":"{bc0}""#),
            ),
        );
        assert!(!b1.to_string().contains("TITLE_ONE"));
        assert_eq!(b1["result"]["events"].as_array().unwrap().len(), 1);
        let ev1 = b1["result"]["events"][0]["eventId"]
            .as_str()
            .unwrap()
            .to_string();
        // Repeatable eventId if re-polled with bc0.
        let b1_retry = call_json(
            &server,
            &replies,
            &events_req(
                3,
                "events/poll",
                &format!(r#""name":"board.changed","arguments":{{}},"cursor":"{bc0}""#),
            ),
        );
        assert_eq!(b1_retry["result"]["events"][0]["eventId"], ev1);
        let bc1 = b1["result"]["cursor"].as_str().unwrap().to_string();

        // Edit only `line` -> unchanged!
        *board_state.lock().unwrap() = (
            json!({
                "tasks": [[0, {"task": task_id, "line": "TITLE_TWO", "state": "Open", "assignee": null, "holder": null, "ready": true}]],
                "more": false, "unreadable": 0, "next": null
            }),
            1_700_000_004_000,
        );
        let b_same = call_json(
            &server,
            &replies,
            &events_req(
                4,
                "events/poll",
                &format!(r#""name":"board.changed","arguments":{{}},"cursor":"{bc1}""#),
            ),
        );
        assert_eq!(b_same["result"]["events"], json!([]));

        // Return to empty board -> fires with NEW eventId (generation distinguishes A -> B -> A).
        *board_state.lock().unwrap() = (
            json!({"tasks": [], "more": false, "unreadable": 0, "next": null}),
            1_700_000_005_000,
        );
        let b2 = call_json(
            &server,
            &replies,
            &events_req(
                5,
                "events/poll",
                &format!(r#""name":"board.changed","arguments":{{}},"cursor":"{bc1}""#),
            ),
        );
        assert_eq!(b2["result"]["events"].as_array().unwrap().len(), 1);
        assert!(!b2.to_string().contains(&task_id), "no deleted id leaked");
        let ev2 = b2["result"]["events"][0]["eventId"]
            .as_str()
            .unwrap()
            .to_string();
        assert_ne!(
            ev2, ev0,
            "return to earlier state must have distinct eventId"
        );

        // job.changed: Placed with no attempt is `placed` (not `running`), no private fields leaked.
        let j0 = call_json(
            &server,
            &replies,
            &events_req(
                6,
                "events/poll",
                &format!(r#""name":"job.changed","arguments":{{"order":"{order_id}"}}"#),
            ),
        );
        let j0_text = j0.to_string();
        for forbidden in [
            "PRIVATE_WORKLOAD",
            "PRIVATE_TICKET",
            "report.md",
            "gpu0",
            &id_hex(0x88),
        ] {
            assert!(
                !j0_text.contains(forbidden),
                "leaked {forbidden}: {j0_text}"
            );
        }
        assert_eq!(j0["result"]["events"][0]["data"]["status"], "placed");
        let jc0 = j0["result"]["cursor"].as_str().unwrap().to_string();

        // Transition to Unconfirmed attempt -> fires with `unconfirmed`.
        job_state.lock().unwrap().0["order"]["attempts"] = json!([[1, {"phase": "Unconfirmed"}]]);
        job_state.lock().unwrap().1 = 1_700_000_006_000;
        let j1 = call_json(
            &server,
            &replies,
            &events_req(
                7,
                "events/poll",
                &format!(
                    r#""name":"job.changed","arguments":{{"order":"{order_id}"}},"cursor":"{jc0}""#
                ),
            ),
        );
        assert_eq!(j1["result"]["events"][0]["data"]["status"], "unconfirmed");
        assert_eq!(
            j1["result"]["events"][0]["timestamp"],
            format_moment(1_700_000_006_000)
        );
    }
}
