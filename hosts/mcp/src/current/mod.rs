//! MCP `2026-07-28` is selected per message (row mcp-version-on-each-request).
//! A partial revision envelope or a new method also selects this path. Neither can fall
//! back to legacy dispatch. Check the frame and revision before capabilities and method,
//! so an unsupported revision gets -32022 before a seat, hook or door is touched.
//!
//! Client identity, capabilities and trace context confer no authority. Nothing in the
//! envelope persists between requests or is echoed. A form may return `input_required`
//! where ordinary replies default to `complete`.

mod arguments;
mod builder;
mod event_reads;
mod events;
mod form;
mod invoke;
mod queries;
mod tasks;

use super::{Failed, PROTOCOL_VERSIONS, Replies, Server, kind};
use serde_json::{Map, Value, json};

/// The revision a message declares in its own `_meta` to be answered here.
const REVISION: &str = "2026-07-28";

/// The keys of the envelope at their place in the schema, `params._meta`: the revision, the client's capabilities
/// and its identity.
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const CLIENT_KEY: &str = "io.modelcontextprotocol/clientInfo";

/// The W3C trace parent in `_meta`: accepted when it is one; never kept, passed on or echoed.
const TRACE_KEY: &str = "traceparent";

/// The key of the server's identity in a result's `_meta`.
const SERVER_KEY: &str = "io.modelcontextprotocol/serverInfo";

const SETTING_READ_VERB: &str = "setting.read";
const LEAD_DEFAULTS_KEY: &str = "talk.lead.defaults";

/// The context of the BLAKE3 key derivation that makes a page's scope ([`scope`]): no other digest is one.
const PAGE_SCOPE: &str = "oneiron host-mcp 2026-07-28 page scope v1";

/// How many hex digits of a page's scope its handle carries (128 bits).
const SCOPE_HEX: usize = 32;

/// `fresh` methods unambiguously select this revision, even without an envelope.
struct Group {
    methods: &'static [&'static str],
    fresh: &'static [&'static str],
    extension: Option<&'static str>,
    answer: fn(&Server, &Replies, &Request) -> Result<Value, Refusal>,
}

/// The groups that supply the methods for dispatch and the capabilities for `server/discover`.
const GROUPS: [Group; 4] = [queries::GROUP, invoke::GROUP, tasks::GROUP, events::GROUP];

/// A request whose frame and envelope were checked: its id, its method, its params as read, and the line it came on
/// (a call's arguments are read off it byte for byte).
struct Request<'a> {
    id: &'a Value,
    method: &'a str,
    params: &'a Map<String, Value>,
    line: &'a str,
}

impl Request<'_> {
    fn declares(&self, extension: &str) -> bool {
        self.params
            .get("_meta")
            .is_some_and(|meta| meta[CAPABILITIES_KEY]["extensions"][extension].is_object())
    }
}

/// A protocol error of this revision, by its table: the frame (-32600), the method (-32601), the params and the
/// envelope (-32602), the server's own failure (-32603), and a revision it does not speak (-32022, the one asked).
pub(super) enum Refusal {
    Request(String),
    Method(String),
    Params(String),
    Internal(String),
    Revision(String),
    Capability(&'static str),
}

impl Refusal {
    /// The refusal of a failure of the legacy server's one call path, by the code it gave.
    fn of((code, message): Failed) -> Refusal {
        match code {
            -32600 => Refusal::Request(message),
            -32601 => Refusal::Method(message),
            -32602 => Refusal::Params(message),
            _ => Refusal::Internal(message),
        }
    }

    /// The error object of the answer.
    fn error(self) -> Value {
        let (code, message) = match self {
            Refusal::Request(message) => (-32600, message),
            Refusal::Method(message) => (-32601, message),
            Refusal::Params(message) => (-32602, message),
            Refusal::Internal(message) => (-32603, message),
            Refusal::Revision(requested) => {
                let data = json!({"supported": supported(), "requested": requested});
                let message = "Unsupported protocol version";
                return json!({"code": -32022, "message": message, "data": data});
            }
            Refusal::Capability(add_on) => {
                let data = json!({"requiredCapabilities": {"extensions": {add_on: {}}}});
                let message = format!("Missing required client capability: {add_on}");
                return json!({"code": -32021, "message": message, "data": data});
            }
        };
        json!({"code": code, "message": message})
    }
}

/// The answer to `message` (read off `line`) when it is of this revision: `Some(None)` for a notification, which
/// nothing answers. `None`: a legacy message (no key of the envelope in `params._meta`, and no method new in this
/// revision), which the legacy server answers as before.
pub(super) fn answered(
    server: &Server,
    replies: &Replies,
    line: &str,
    message: &Value,
) -> Option<Option<String>> {
    current(message).then(|| answer(server, replies, line, message))
}

/// Whether `message` belongs to the July `2026-07-28` revision (never legacy).
pub(crate) fn is_current(message: &Value) -> bool {
    current(message)
}

/// Whether a notification (no `id`) is a valid July `2026-07-28` notification and not session
/// setup (`notifications/initialized`).
pub(crate) fn valid_http_notification(message: &Value) -> bool {
    if message.get("id").is_some() {
        return false;
    }
    if message.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return false;
    }
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        return false;
    };
    if method.is_empty() || method == "notifications/initialized" {
        return false;
    }
    let Some(params) = message.get("params").and_then(Value::as_object) else {
        return false;
    };
    enveloped(params).is_ok()
}

/// Build the `-32022` `UnsupportedProtocolVersionError` JSON-RPC frame advertising the revisions
/// served on this binding.
pub(crate) fn unsupported_version_error(id: &Value, requested: &str) -> String {
    framed_error(id, Refusal::Revision(requested.to_string()))
}

/// Look up the inputSchema of one read-backed event descriptor by exact name.
pub(crate) fn event_input_schema(name: &str) -> Option<Value> {
    event_reads::descriptor(name).map(|desc| (desc.input_schema)())
}

/// THE ONE DECISION A MESSAGE: this revision's when its `params._meta` holds a key of the envelope, or when it names
/// a method new in this revision; else legacy. Nothing else is read, and nothing is kept for the next message.
fn current(message: &Value) -> bool {
    let meta = message
        .get("params")
        .and_then(|params| params.get("_meta"))
        .and_then(Value::as_object);
    let keys = [VERSION_KEY, CAPABILITIES_KEY, CLIENT_KEY];
    let enveloped = meta.is_some_and(|meta| keys.iter().any(|key| meta.contains_key(*key)));
    enveloped
        || message
            .get("method")
            .and_then(Value::as_str)
            .is_some_and(fresh)
}

/// Whether `method` is new in this revision, so that no legacy message names it.
fn fresh(method: &str) -> bool {
    GROUPS.iter().any(|group| group.fresh.contains(&method))
}

/// The answer to a message of this revision: its result with the discriminator, or the refusal of its first fault.
/// `None` for a notification (no id), whatever it holds: nothing answers one.
fn answer(server: &Server, replies: &Replies, line: &str, message: &Value) -> Option<String> {
    let id = message.get("id")?;
    let answered = checked(message, line).and_then(|request| dispatched(server, replies, &request));
    Some(match answered {
        Ok(result) => framed(id, &result),
        Err(refusal) => framed_error(id, refusal),
    })
}

/// The line the client gets for `result`, the answer to the request `id`, as it is sent: what the budget counts.
pub(super) fn framed(id: &Value, result: &Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "result": complete(result.clone())}).to_string()
}

/// The line the client gets for a protocol error `refusal`, echoing `id` per JSON-RPC 2.0.
pub(super) fn framed_error(id: &Value, refusal: Refusal) -> String {
    json!({"jsonrpc": "2.0", "id": echoed(id), "error": refusal.error()}).to_string()
}

/// A result of this revision: its discriminator set (a result that has it keeps it where it stands).
fn complete(mut result: Value) -> Value {
    if let Some(fields) = result.as_object_mut() {
        fields
            .entry("resultType")
            .or_insert_with(|| json!("complete"));
    }
    result
}

/// The id an answer echoes: the request's when it is a text or an integer, else null (JSON-RPC 2.0).
fn echoed(id: &Value) -> Value {
    match id {
        Value::String(_) => id.clone(),
        Value::Number(n) if n.is_i64() || n.is_u64() => id.clone(),
        _ => Value::Null,
    }
}

/// The request `message` makes, its frame and then its envelope checked, or the refusal of the first fault.
fn checked<'a>(message: &'a Value, line: &'a str) -> Result<Request<'a>, Refusal> {
    if message.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err(Refusal::Request(format!(
            "a request of revision {REVISION} names jsonrpc \"2.0\""
        )));
    }
    let id = &message["id"];
    if echoed(id).is_null() {
        return Err(Refusal::Request(format!(
            "the id is {}: an id is a text or an integer",
            kind(id)
        )));
    }
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        return Err(Refusal::Request(
            "the message names no method: a request names one (as \"tools/call\")".into(),
        ));
    };
    let Some(params) = message.get("params").and_then(Value::as_object) else {
        return Err(Refusal::Params(format!(
            "{method} takes params: an object whose _meta declares {REVISION}"
        )));
    };
    enveloped(params)?;
    Ok(Request {
        id,
        method,
        params,
        line,
    })
}

/// The envelope in `params._meta`, read from there each time and from nowhere else: the revision first (a text; any
/// other than [`REVISION`] is refused -32022), then the client's capabilities (required), its identity and the trace
/// parent (each optional).
fn enveloped(params: &Map<String, Value>) -> Result<(), Refusal> {
    let Some(meta) = params.get("_meta").and_then(Value::as_object) else {
        return Err(Refusal::Params(format!(
            "params._meta is no object: a request of {REVISION} declares it there"
        )));
    };
    match meta.get(VERSION_KEY) {
        Some(Value::String(revision)) if revision == REVISION => {}
        Some(Value::String(revision)) => return Err(Refusal::Revision(revision.clone())),
        Some(other) => {
            return Err(Refusal::Params(format!(
                "{VERSION_KEY} is {}: a revision is a text",
                kind(other)
            )));
        }
        None => {
            return Err(Refusal::Params(format!(
                "params._meta holds no {VERSION_KEY}: each request declares it"
            )));
        }
    }
    let fault = match meta.get(CAPABILITIES_KEY) {
        Some(capabilities) => capabilities_fault(capabilities),
        None => Some(format!(
            "params._meta holds no {CAPABILITIES_KEY}: each request declares them ({{}}: none)"
        )),
    };
    let fault = fault
        .or_else(|| meta.get(CLIENT_KEY).and_then(identity_fault))
        .or_else(|| meta.get(TRACE_KEY).and_then(trace_fault));
    fault.map_or(Ok(()), |why| Err(Refusal::Params(why)))
}

/// What makes `value` no client capabilities: not an object; add-ons (`extensions`) that are not each an object
/// under a namespaced id; another capability of the schema that is not an object.
fn capabilities_fault(value: &Value) -> Option<String> {
    let Some(fields) = value.as_object() else {
        return Some(format!(
            "{CAPABILITIES_KEY} is {}: the client's capabilities are an object",
            kind(value)
        ));
    };
    fields.iter().find_map(|(name, field)| match name.as_str() {
        "extensions" => add_ons_fault(field),
        "experimental" | "roots" | "sampling" | "elicitation" if !field.is_object() => {
            Some(format!(
                "the client capability {name} is {}: it is an object",
                kind(field)
            ))
        }
        _ => None,
    })
}

/// What makes `value` no add-ons of the client: each key a namespaced id, each value its settings, an object.
fn add_ons_fault(value: &Value) -> Option<String> {
    let Some(add_ons) = value.as_object() else {
        return Some(format!(
            "the client's extensions are {}: an object of each add-on's settings",
            kind(value)
        ));
    };
    add_ons.iter().find_map(|(id, settings)| {
        if !namespaced(id) {
            Some(format!(
                "the add-on {id:?} has no namespaced id (dotted labels, a slash, a name)"
            ))
        } else {
            (!settings.is_object()).then(|| {
                format!(
                    "the settings of the add-on {id} are {}: an object",
                    kind(settings)
                )
            })
        }
    })
}

/// Whether `id` is a `_meta` key with its prefix: dotted labels (each a letter first, a letter or a digit last,
/// letters, digits or hyphens between), a slash, a name (empty, or alphanumerics at both ends with letters, digits,
/// hyphens, underscores or dots between).
fn namespaced(id: &str) -> bool {
    let Some((prefix, name)) = id.split_once('/') else {
        return false;
    };
    prefix.split('.').all(label) && name_fits(name)
}

/// Whether `label` is one label of a prefix.
fn label(label: &str) -> bool {
    let bytes = label.as_bytes();
    bytes.first().is_some_and(u8::is_ascii_alphabetic)
        && bytes.last().is_some_and(u8::is_ascii_alphanumeric)
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
}

/// Whether `name` is the name of a `_meta` key.
fn name_fits(name: &str) -> bool {
    let bytes = name.as_bytes();
    let inner = |b: &u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.');
    let ends = bytes.first().is_some_and(u8::is_ascii_alphanumeric)
        && bytes.last().is_some_and(u8::is_ascii_alphanumeric);
    bytes.is_empty() || (ends && bytes.iter().all(inner))
}

/// What makes `value` no client identity: an object with a name and a version, each a text.
fn identity_fault(value: &Value) -> Option<String> {
    let texts = ["name", "version"]
        .iter()
        .all(|field| value.get(*field).is_some_and(Value::is_string));
    (!texts).then(|| {
        format!("{CLIENT_KEY} is the client's identity: an object with a name and a version, texts")
    })
}

/// What makes `value` no W3C trace parent ([`trace_parent`]).
fn trace_fault(value: &Value) -> Option<String> {
    let fits = value.as_str().is_some_and(trace_parent);
    (!fits)
        .then(|| format!("_meta.{TRACE_KEY} is no W3C trace parent (00-<32 hex>-<16 hex>-<2 hex>)"))
}

/// Unlike the legacy catalogue, these operations require an explicit local grant.
pub(super) fn granted_here(entry: &Value, name: &str) -> bool {
    entry.get("name").and_then(Value::as_str) == Some(name)
        && entry.get("granted") == Some(&Value::Bool(true))
        && entry.get("not_here").is_none_or(Value::is_null)
}

fn readable_here(verbs: &[Value], name: &str) -> bool {
    verbs
        .iter()
        .any(|entry| granted_here(entry, name) && entry.get("writes") == Some(&Value::Bool(false)))
}

/// Formats a Unix millisecond `Moment` as ISO 8601 UTC (`YYYY-MM-DDTHH:MM:SS.sssZ`).
fn format_moment(ms: u64) -> String {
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

fn is_lower_hex(text: &str, width: usize) -> bool {
    text.len() == width && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether `text` is a trace parent as W3C Trace Context writes one: a version, a trace id, a parent id and flags in
/// lowercase hex, joined by hyphens (2, 32, 16 and 2 digits), neither id all zeros, the version not `ff`; version
/// `00` ends there, a later one may go on.
fn trace_parent(text: &str) -> bool {
    let mut parts = text.split('-');
    let (Some(version), Some(trace), Some(parent), Some(flags)) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    is_lower_hex(version, 2)
        && version != "ff"
        && is_lower_hex(trace, 32)
        && trace.bytes().any(|b| b != b'0')
        && is_lower_hex(parent, 16)
        && parent.bytes().any(|b| b != b'0')
        && is_lower_hex(flags, 2)
        && (version != "00" || parts.next().is_none())
}

/// The answer of the group that names the request's method; a method no group names is -32601.
fn dispatched(server: &Server, replies: &Replies, request: &Request) -> Result<Value, Refusal> {
    match GROUPS
        .iter()
        .find(|group| group.methods.contains(&request.method))
    {
        Some(group) => (group.answer)(server, replies, request),
        None => {
            let methods: Vec<&str> = GROUPS
                .iter()
                .flat_map(|group| group.methods.iter().copied())
                .collect();
            let named = methods.join(", ");
            Err(Refusal::Method(format!(
                "no method {} in revision {REVISION}: it has {named}",
                request.method
            )))
        }
    }
}

fn capabilities() -> Value {
    let extensions: Map<String, Value> = GROUPS
        .iter()
        .filter_map(|group| group.extension)
        .map(|name| (name.to_owned(), json!({})))
        .collect();
    json!({"tools": {"listChanged": false}, "extensions": extensions})
}

/// Every revision this server speaks, newest first: this one, then the legacy ones `initialize` negotiates.
fn supported() -> Vec<&'static str> {
    std::iter::once(REVISION)
        .chain(PROTOCOL_VERSIONS.iter().copied())
        .collect()
}

/// The server's identity, the same for every caller.
fn identity() -> Value {
    json!({"name": "oneiron", "version": env!("CARGO_PKG_VERSION")})
}

/// THE SCOPE OF A PAGE: a domain-separated BLAKE3 digest of the server's trusted reader context, each part tagged
/// for presence and framed by its length: the seat that proves calls (its key's id; none without a key) and the
/// place it works at (its JSON as one text; none without one), plus — for keyless readers alone (`key` absent) — the
/// local map folder (canonical path; none without one) and the door path (canonical path). Keyed readers are
/// authenticated by key and place, so changing an unrelated local map folder does not break continuation. Never
/// client-supplied metadata. Its head ends every handle of a page cut for that reader, and a page is released to a
/// reader of the same scope alone.
pub(crate) fn scope(server: &Server) -> String {
    let seat = server.key.as_ref().map(|key| key.public().id().to_hex());
    let place = server.place.as_deref().map(canonical);
    let mut digest = blake3::Hasher::new_derive_key(PAGE_SCOPE);
    hash_part(&mut digest, seat.as_deref().map(str::as_bytes));
    hash_part(&mut digest, place.as_deref().map(str::as_bytes));
    if let Some(http) = crate::current_http_context() {
        hash_part(&mut digest, Some(http.issuer.as_bytes()));
        hash_part(&mut digest, Some(http.subject.as_bytes()));
        hash_part(&mut digest, Some(http.scope.as_bytes()));
    } else if seat.is_none() {
        let folder = server.folder.as_deref().map(path_bytes);
        let door = path_bytes(&server.door);
        hash_part(&mut digest, folder.as_deref());
        hash_part(&mut digest, Some(door.as_slice()));
    }
    digest.finalize().to_hex()[..SCOPE_HEX].to_string()
}

/// Feeds one optional part into `digest` with a presence tag (`0` absent, `1` present) and length framing.
fn hash_part(digest: &mut blake3::Hasher, part: Option<&[u8]>) {
    match part {
        Some(bytes) => {
            digest.update(&[1]);
            digest.update(&(bytes.len() as u64).to_le_bytes());
            digest.update(bytes);
        }
        None => {
            digest.update(&[0]);
        }
    }
}

/// Canonical path bytes when `path` resolves on disk, else the encoded bytes of `path`.
fn path_bytes(path: &std::path::Path) -> Vec<u8> {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    resolved.as_os_str().as_encoded_bytes().to_vec()
}

/// A place's JSON as one text, however it was spaced.
fn canonical(place: &str) -> String {
    serde_json::from_str::<Value>(place)
        .map_or_else(|_| place.to_string(), |place| place.to_string())
}

#[cfg(test)]
mod tests {
    use crate::door_tests::{
        Door,
        Wire::{Current, Legacy},
        board, current, current_line, cursor, pages, server, text,
    };
    use crate::{DoorStart, OwnKey, Replies, START_FIELD, START_MAP, Server, door_start_text};
    use proofs_host::Machine;
    use serde_json::{Value, json};

    const VERSION: &str = "io.modelcontextprotocol/protocolVersion";
    const CAPS: &str = "io.modelcontextprotocol/clientCapabilities";
    const CLIENT: &str = "io.modelcontextprotocol/clientInfo";
    const VERSIONS: [&str; 5] = [
        "2026-07-28",
        "2025-11-25",
        "2025-06-18",
        "2025-03-26",
        "2024-11-05",
    ];

    fn declaring(s: &Server, method: &str, meta: Value) -> Value {
        let request = json!({"jsonrpc":"2.0","id":"m","method":method,"params":{"_meta":meta}});
        let reply: Value = serde_json::from_str(&s.answer(&request.to_string()).unwrap()).unwrap();
        assert_eq!(reply["id"], "m");
        reply
    }

    #[test]
    fn stdio_preserves_ids_across_buffer_splits_and_request_revisions() {
        use std::io::BufReader;

        let server = server();
        let notification = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        for n in 0..5_000u64 {
            let id = format!("会話🦀\n\"\\{n}");
            let ping = json!({"jsonrpc":"2.0", "id":id, "method":"ping"});
            let current = json!({"jsonrpc":"2.0","id":n,"method":"ping","params":{"_meta":{VERSION:VERSIONS[0],CAPS:{}}}});
            // The malformed lines each need their own refusal. A notification and a blank
            // line produce no response, and the final request may end at EOF.
            let input = format!("{{\n[]\n{current}\r\n\n{notification}\n{ping}");
            let mut bytes = Vec::new();
            let chunk = 1 + (n as usize % input.len());
            let reader = BufReader::with_capacity(chunk, input.as_bytes());
            server.serve(reader, &mut bytes).unwrap();
            let output = std::str::from_utf8(&bytes).unwrap();
            assert!(output.ends_with('\n'));
            let replies: Vec<Value> = output
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            assert_eq!(replies.len(), 4);
            assert_eq!(replies[0]["error"]["code"], -32700);
            assert_eq!(replies[1]["error"]["code"], -32600);
            assert_eq!(replies[2]["id"], n);
            assert_eq!(replies[2]["error"]["code"], -32601);
            assert_eq!(replies[3], json!({"jsonrpc":"2.0", "id":id, "result":{}}));
        }
    }

    #[test]
    fn discovery_is_static_and_each_message_chooses_its_own_revision() {
        let mut s = server();
        let replies = Replies::new(500);
        let ping = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
        let legacy = r#"{"id":1,"jsonrpc":"2.0","result":{}}"#;
        let discover = current_line("server/discover", json!({}), json!({}));
        assert_eq!(s.answer_within(&replies, ping).unwrap(), legacy);
        let first = s.answer(&discover).unwrap();
        s.place = Some(r#"{"room":"a"}"#.into());
        assert_eq!(s.answer_within(&replies, &discover).unwrap(), first);
        assert_eq!(s.answer_within(&replies, ping).unwrap(), legacy);
        let addon = json!({"extensions":{"io.modelcontextprotocol/tasks":{}}});
        let found = current(&s, "server/discover", json!({}), addon);
        assert_eq!(serde_json::from_str::<Value>(&first).unwrap(), found);
        assert_eq!(
            found["result"],
            json!({
                "supportedVersions":VERSIONS,"resultType":"complete","ttlMs":3600000,"cacheScope":"public",
                "capabilities":{"tools":{"listChanged":false},"extensions":{
                    "io.modelcontextprotocol/events":{},"io.modelcontextprotocol/tasks":{}
                }},
                "_meta":{"io.modelcontextprotocol/serverInfo":{"name":"oneiron","version":env!("CARGO_PKG_VERSION")}}
            })
        );
        for method in [
            "ping",
            "initialize",
            "resources/list",
            "prompts/list",
            "logging/setLevel",
        ] {
            let refused = current(&s, method, json!({}), json!({}));
            assert_eq!(refused["error"]["code"], -32601, "{method}");
            assert!(refused.get("result").is_none());
        }
        let init = json!({"jsonrpc":"2.0","id":4,"method":"initialize","params":{"protocolVersion":VERSIONS[0],"capabilities":{}}});
        let initialized: Value =
            serde_json::from_str(&s.answer(&init.to_string()).unwrap()).unwrap();
        assert_eq!(initialized["result"]["protocolVersion"], VERSIONS[1]);
        assert!(initialized["result"].get("resultType").is_none());
        let cancel = json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":3,"_meta":{VERSION:VERSIONS[0],CAPS:{}}}});
        assert!(s.answer_within(&replies, &cancel.to_string()).is_none());
    }

    #[test]
    fn unsupported_revisions_and_malformed_envelopes_never_fall_back_to_legacy() {
        let folder = Machine::new();
        let door = Door::new(json!([]), Value::Null);
        let s = Server {
            door: door.path(),
            ..reader(&folder)
        };
        for method in ["tools/call", "tools/list", "server/discover", "initialize"] {
            for version in ["2025-11-25", "2099-01-01", ""] {
                let reply = declaring(&s, method, json!({VERSION:version,CAPS:{}}));
                assert_eq!(reply["error"]["code"], -32022);
                assert_eq!(
                    reply["error"]["data"],
                    json!({"requested":version,"supported":VERSIONS})
                );
            }
        }
        let v = VERSIONS[0];
        for meta in [
            json!({CAPS:{}}),
            json!({CLIENT:{"name":"c","version":"1"}}),
            json!({VERSION:v}),
            json!({VERSION:20260728,CAPS:{}}),
            json!({VERSION:v,CAPS:[]}),
            json!({VERSION:v,CAPS:{"extensions":{"tasks":{}}}}),
            json!({VERSION:v,CAPS:{"extensions":{"io.x/y":true}}}),
            json!({VERSION:v,CAPS:{"sampling":1}}),
            json!({VERSION:v,CAPS:{},CLIENT:{"name":"c"}}),
            json!({VERSION:v,CAPS:{},"traceparent":"00-abc-def-01"}),
        ] {
            for method in ["tools/list", "ping"] {
                assert_eq!(
                    declaring(&s, method, meta.clone())["error"]["code"],
                    -32602,
                    "{method}: {meta}"
                );
            }
        }
        let mut discover = json!({"jsonrpc":"2.0","id":1,"method":"server/discover"});
        for params in [None, Some(json!({})), Some(json!({"_meta":{}}))] {
            if let Some(params) = params {
                discover["params"] = params;
            }
            let reply: Value =
                serde_json::from_str(&s.answer(&discover.to_string()).unwrap()).unwrap();
            assert_eq!(reply["error"]["code"], -32602, "{discover}");
        }
        assert!(door.calls().is_empty());
        let listed = Current.ask(&s, &Replies::new(8000), 1, "tools/list", json!({}));
        let result = &listed["result"];
        assert_eq!(result["cacheScope"], "private");
        assert_eq!(result["ttlMs"], 0);
        let tools = result["tools"].as_array().unwrap();
        for name in ["reply_more", "start_map"] {
            let tool = tools.iter().find(|t| t["name"] == name).unwrap();
            assert_eq!(Server::tool_schema_fault(tool), None);
        }
    }

    #[test]
    fn discovery_validates_trace_and_extension_ids_without_echoing_client_metadata() {
        let s = server();
        let check = |trace: &str, extension: &str| {
            let meta = json!({
                VERSION:VERSIONS[0],CAPS:{"extensions":{extension:{}}},CLIENT:{"name":"c","version":"1"},
                "traceparent":trace,"tracestate":"k=v","baggage":"user=root"
            });
            let reply = declaring(&s, "server/discover", meta);
            if reply["result"]["resultType"] == "complete" {
                for hidden in [trace, "k=v", "user=root", "\"c\""] {
                    assert!(!reply.to_string().contains(hidden));
                }
                true
            } else {
                assert_eq!(reply["error"]["code"], -32602);
                false
            }
        };
        let trace = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
        let later = "01-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01-later";
        for id in [
            "io.modelcontextprotocol/tasks",
            "io.modelcontextprotocol/events",
            "com.example-1/a_b.c",
            "io/",
        ] {
            assert!(check(trace, id) && check(later, id), "{id}");
        }
        for id in ["tasks", "1io/x", "io./x", "io-/x", "io/_x", "io/x."] {
            assert!(!check(trace, id), "{id}");
        }
        for invalid in [
            "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01-later",
            "ff-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
            "00-00000000000000000000000000000000-00f067aa0ba902b7-01",
            "00-4bf92f3577b34da6a3ce929d0e0e4736-0000000000000000-01",
            "00-4BF92F3577B34DA6A3CE929D0E0E4736-00f067aa0ba902b7-01",
            "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7",
        ] {
            assert!(!check(invalid, "io.example/test"), "{invalid}");
        }
    }

    #[test]
    fn tool_and_listing_errors_keep_their_protocol_shapes() {
        let s = server();
        let call = |params| current(&s, "tools/call", params, json!({}));
        let missing = call(json!({"name":"notes.create","arguments":{"args":{}}}));
        assert_eq!(missing["result"]["isError"], true);
        assert_eq!(missing["result"]["resultType"], "complete");
        let map = call(json!({"name":"start_map"}));
        assert_eq!(
            map["result"]["structuredContent"]["error"]["word"],
            "start_map.refused"
        );
        assert_eq!(map["result"]["resultType"], "complete");
        for (params, code) in [(json!({}), -32603), (json!({"cursor":"r1"}), -32602)] {
            assert_eq!(
                current(&s, "tools/list", params, json!({}))["error"]["code"],
                code
            );
        }
        for params in [
            json!({"arguments":{}}),
            json!({"name":1}),
            json!({"name":"x","arguments":"{}"}),
            json!({"name":"x","arguments":null}),
        ] {
            assert_eq!(call(params)["error"]["code"], -32602);
        }
    }

    fn map_text() -> String {
        (0..60)
            .map(|n| format!("part {n}: \"read\" \\ é 日本 {}\n", "x".repeat(n % 7)))
            .collect()
    }

    fn reader(folder: &Machine) -> Server {
        std::fs::write(folder.folder().join(START_MAP), map_text()).unwrap();
        Server {
            folder: Some(folder.folder().to_owned()),
            place: Some(r#"{"room":"a"}"#.into()),
            ..server()
        }
    }

    #[test]
    fn a_page_is_released_to_the_reader_it_was_cut_for_alone() {
        let (home, other) = (Machine::new(), Machine::new());
        let mut s = reader(&home);
        let r = Replies::new(700);
        let first = Current.tool(&s, &r, 1, "start_map", json!({}));
        let handle = cursor(&first["result"]).unwrap();
        let args = json!({"cursor":handle});
        let scope = handle
            .split('@')
            .next()
            .unwrap()
            .rsplit('-')
            .next()
            .unwrap();
        assert_eq!(scope.len(), 32);
        assert!(scope.bytes().all(|b| b.is_ascii_hexdigit()));
        for stranger in [
            Server {
                place: Some(r#"{"room":"b"}"#.into()),
                ..reader(&home)
            },
            Server {
                key: Some(OwnKey::in_memory()),
                ..reader(&home)
            },
            reader(&other),
            Server {
                door: "/nonexistent/other-door".into(),
                ..reader(&home)
            },
        ] {
            let reply = Current.tool(&stranger, &r, 2, "reply_more", args.clone());
            let result = &reply["result"];
            assert_eq!(result["isError"], true);
            assert_eq!(
                result["structuredContent"]["error"]["word"],
                "reply_more.refused"
            );
            assert!(text(result).contains("names no page cut for this reader"));
        }
        assert_eq!(
            Legacy.tool(&s, &r, 3, "reply_more", args)["result"]["isError"],
            true
        );
        s.place = Some(r#"{ "room" : "a" }"#.into());
        let (joined, _) = pages(first["result"].clone(), |cursor| {
            Current.more(&s, &r, 4, cursor)["result"].take()
        });
        assert_eq!(joined, map_text());
    }

    #[test]
    fn a_keyed_reader_can_resume_after_moving_folders_but_null_and_absent_places_differ() {
        let home = Machine::new();
        let mut s = reader(&home);
        s.place = Some("null".into());
        s.key = Some(OwnKey::make(&home.keys()).unwrap());
        let r = Replies::new(700);
        let first = Current.tool(&s, &r, 1, "start_map", json!({}));
        let args = json!({"cursor":cursor(&first["result"]).unwrap()});
        s.key = Some(OwnKey::open(&home.keys()).unwrap());
        s.folder = None;
        s.place = None;
        let more = |s: &Server| {
            Current.tool(s, &r, 2, "reply_more", args.clone())["result"]["isError"].clone()
        };
        assert_eq!(more(&s), true);
        s.place = Some("null".into());
        assert_eq!(more(&s), false);
    }

    fn refused_more(rpc: &Value) {
        assert!(rpc.get("result").is_none());
        assert_eq!(rpc["error"]["code"], -32602);
        assert!(
            rpc["error"]["message"]
                .as_str()
                .unwrap()
                .starts_with("reply_more.refused:")
        );
    }

    #[test]
    fn a_malformed_cursor_refusal_still_fits_and_keeps_the_page() {
        let home = Machine::new();
        let s = reader(&home);
        let r = Replies::new(600);
        let first = Current.tool(&s, &r, 1, "start_map", json!({}));
        let more = |id, cursor: &str| Current.more(&s, &r, id, cursor);
        for (id, invalid) in [
            (json!("a".repeat(300)), "x@0"),
            (json!(2), &format!("{}@0", "x".repeat(450))),
        ] {
            let refusal = more(id, invalid);
            let result = &refusal["result"];
            assert_eq!(result["isError"], true);
            assert!(result.get("structuredContent").is_none());
            assert!(text(result).starts_with("reply_more.refused:"));
        }
        let rpc = more(json!("b".repeat(487)), "x@0");
        refused_more(&rpc);
        let next = more(json!(3), cursor(&first["result"]).unwrap());
        assert_eq!(next["result"]["isError"], false);
    }

    fn board_door() -> Door {
        Door::scripted(|p| {
            let output = match p["verb"].as_str().unwrap() {
                "board.frame.build" => board(&p["args"]["base"]),
                "board.frame.read" => json!({"frame":p["args"]["frame"]}),
                "notes.find" => json!({"text":p["args"]["q"]}),
                other => panic!("unexpected verb {other}"),
            };
            json!({"result":{"answer":"done","output":output}})
        })
    }

    fn find(wire: crate::door_tests::Wire, s: &Server, r: &Replies, payload: &str) -> Value {
        wire.tool(s, r, 1, "notes.find", json!({"args":{"q":payload}}))
    }

    #[test]
    fn reply_budget_refuses_when_envelope_leaves_no_room_without_advancing_board() {
        let door = board_door();
        let s = door.at(json!({"world":"w"}));
        let base = || {
            let frames = door.calls_to("board.frame.build");
            assert_eq!(frames.len(), 1);
            frames[0]["args"]["base"].clone()
        };
        for (wire, tight, zero) in [(Current, 360, 490), (Legacy, 380, 515)] {
            let mut r = Replies::new(600);
            let payload = "é".repeat(210);
            let first = find(wire, &s, &r, &payload);
            assert_eq!(base(), Value::Null);
            let handle = cursor(&first["result"]).unwrap();
            let more = |id, cursor: &str| wire.more(&s, &r, id, cursor);
            let pending = || {
                let stream = r.lock_board();
                assert_eq!(stream.pending_cursor(), Some(handle));
                assert_eq!(stream.delivered_frame(), None);
            };
            pending();
            let refused = more(json!("a".repeat(tight)), handle);
            assert_eq!(refused["result"]["isError"], true);
            assert!(text(&refused["result"]).starts_with("reply_more.refused:"));
            pending();
            let rpc = more(json!("b".repeat(zero)), handle);
            refused_more(&rpc);
            pending();
            let (joined, _) = pages(first["result"].clone(), |cursor| {
                more(json!(10), cursor)["result"].take()
            });
            let whole: Value = serde_json::from_str(&joined).unwrap();
            assert_eq!(whole["board"]["frame"], "f1");
            assert_eq!(
                whole["output"],
                json!({"text":payload,"chars":210,"bytes":420})
            );
            assert_eq!(r.lock_board().pending_cursor(), None);
            assert_eq!(r.lock_board().delivered_frame(), Some("f1"));
            r.budget = 0;
            wire.tool(&s, &r, 99, "notes.find", json!({"args":{"q":"b"}}));
            assert_eq!(base(), "f1");

            for budget in [180, 80] {
                let r = Replies::new(budget);
                let reply = find(wire, &s, &r, &payload);
                if budget == 180 {
                    assert_eq!(reply["result"]["isError"], true);
                    assert!(text(&reply["result"]).starts_with("reply_budget.refused:"));
                } else {
                    assert_eq!(reply["error"]["code"], -32602);
                }
                assert!(r.lock_pages().1.is_empty() && r.lock_held().1.is_empty());
                assert_eq!(r.lock_board().pending_cursor(), None);
                assert_eq!(r.lock_board().delivered_frame(), None);
                assert_eq!(base(), Value::Null);
            }
        }
    }

    #[test]
    fn a_pending_start_is_still_due_after_bare_whole_paged_or_refused_replies() {
        let door = board_door();
        let s = door.at(json!({"world":"w"}));
        let start = door_start_text(&map_text(), true);
        let owed = DoorStart::Owed(start.clone());
        for wire in [Current, Legacy] {
            for (budget, size) in [(600, 5), (600, 100), (600, 700), (180, 700)] {
                let mut r = Replies::new(budget);
                r.lock_start().door = owed.clone();
                let payload = "x".repeat(size);
                let result = find(wire, &s, &r, &payload)["result"].take();
                assert_eq!(r.door_start(), owed);
                let paged = budget == 600 && size == 700;
                for (kind, held) in [(Current, r.lock_pages()), (Legacy, r.lock_held())] {
                    let count = usize::from(paged && wire == kind);
                    assert_eq!(held.0, count as u64);
                    assert_eq!(held.1.len(), count);
                }
                if budget == 180 {
                    assert_eq!(result["isError"], true);
                    assert!(text(&result).starts_with("reply_budget.refused:"));
                    assert_eq!(r.lock_board().pending_cursor(), None);
                    assert_eq!(r.lock_board().delivered_frame(), None);
                    continue;
                }
                assert_eq!(result["isError"], false);
                assert_eq!(result["content"].as_array().unwrap().len(), 1);
                assert!(result["structuredContent"].get(START_FIELD).is_none());
                assert_eq!(cursor(&result).is_some(), paged);
                assert_eq!(result.get("structuredContent").is_some(), size == 5);
                let joined = if paged {
                    pages(result, |next| {
                        assert_eq!(r.lock_board().pending_cursor(), Some(next));
                        wire.more(&s, &r, 2, next)["result"].take()
                    })
                    .0
                } else {
                    text(&result).to_owned()
                };
                let whole: Value = serde_json::from_str(&joined).unwrap();
                assert_eq!(
                    whole["output"],
                    json!({"text":payload,"chars":size,"bytes":size})
                );
                assert_eq!(whole["board"]["frame"], "f1");
                assert_eq!(r.lock_board().delivered_frame(), Some("f1"));
                assert_eq!(r.door_start(), owed);
                r.budget = 0;
                let next = find(wire, &s, &r, "next")["result"].take();
                assert_eq!(next["isError"], false);
                assert_eq!(next["content"][1]["text"], start);
                assert_eq!(next["structuredContent"][START_FIELD], start);
                assert_eq!(r.door_start(), DoorStart::Done);
            }
        }
    }
}
