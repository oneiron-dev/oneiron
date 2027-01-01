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
    use super::*;
    use crate::{MORE_TOOL, OwnKey, START_MAP};
    use host_node::forms::Forms;

    use std::path::PathBuf;

    /// The envelope of revision 2026-07-28 that declares nothing more.
    const META: &str = concat!(
        r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","#,
        r#""io.modelcontextprotocol/clientCapabilities":{}}"#
    );

    fn server() -> Server {
        Server {
            door: PathBuf::from("/nonexistent/door"),
            key: None,
            folder: None,
            place: None,
            forms: Forms::walked(&[]),
        }
    }

    /// A request of this revision: `params` (the fields of the params, none or more) and the envelope.
    fn request(id: u64, method: &str, params: &str) -> String {
        let comma = if params.is_empty() { "" } else { "," };
        format!(
            r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{{{params}{comma}{META}}}}}"#
        )
    }

    /// A request with the envelope `meta` (the fields of `_meta`) and no other params.
    fn declaring(method: &str, meta: &str) -> String {
        format!(
            r#"{{"jsonrpc":"2.0","id":"m","method":"{method}","params":{{"_meta":{{{meta}}}}}}}"#
        )
    }

    fn answer(server: &Server, replies: &Replies, line: &str) -> Value {
        serde_json::from_str(
            &server
                .answer_within(replies, line)
                .expect("a request is answered"),
        )
        .unwrap()
    }

    /// A folder of this test's own under the system's temporary one, empty.
    fn folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("host-mcp-current-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// The cursor a page's first line names; `None` on the last page.
    fn cursor(text: &str) -> Option<String> {
        let head = text.split_once('\n').map_or(text, |(head, _)| head);
        let named = head.split_once(", cursor ")?.1.split_once(':')?.0;
        (named != "none").then(|| named.to_string())
    }

    /// A long text with quotes, backslashes and characters of more than one byte, as a start's map may hold.
    fn map_text() -> String {
        (0..60)
            .map(|n| format!("part {n}: \"read\" \\ é 日本 {}\n", "x".repeat(n % 7)))
            .collect()
    }

    #[test]
    fn stdio_preserves_ids_across_buffer_splits_and_request_revisions() {
        use std::io::BufReader;

        let server = server();
        let notification = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        for n in 0..5_000u64 {
            let id = format!("会話🦀\n\"\\{n}");
            let ping = json!({"jsonrpc":"2.0", "id":id, "method":"ping"});
            let current = request(n, "ping", "");
            // No reply to the notification or blank line. The final request may end at EOF.
            let input = format!("{current}\r\n\n{notification}\n{ping}");
            let mut bytes = Vec::new();
            let chunk = 1 + (n as usize % input.len());
            server.serve(BufReader::with_capacity(chunk, input.as_bytes()), &mut bytes).unwrap();
            let output = std::str::from_utf8(&bytes).unwrap();
            assert!(output.ends_with('\n'));
            let mut lines = output.lines().map(|line| serde_json::from_str::<Value>(line).unwrap());
            let first = lines.next().unwrap();
            assert_eq!(first["id"], n);
            assert_eq!(first["error"]["code"], -32601); // No ping in the current revision.
            assert_eq!(lines.next().unwrap(), json!({"jsonrpc":"2.0", "id":id, "result":{}}));
            assert!(lines.next().is_none());
        }
    }

    #[test]
    fn a_bad_line_reports_its_own_error_and_the_next_line_still_answers() {
        let input = "{\n[]\n{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"ping\"}\n";
        let mut output = Vec::new();
        server().serve(input.as_bytes(), &mut output).unwrap();
        let replies: Vec<Value> = std::str::from_utf8(&output).unwrap().lines()
            .map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(replies.len(), 3);
        assert_eq!(replies[0]["error"]["code"], -32700);
        assert_eq!(replies[1]["error"]["code"], -32600);
        assert_eq!(replies[2], json!({"jsonrpc":"2.0", "id":7, "result":{}}));
    }

    #[test]
    fn each_message_decides_its_own_revision_and_nothing_is_kept() {
        let (s, replies) = (server(), Replies::new(0));
        let ping = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
        let legacy = s.answer_within(&replies, ping).unwrap();
        assert_eq!(legacy, r#"{"id":1,"jsonrpc":"2.0","result":{}}"#);
        let found = answer(&s, &replies, &request(2, "server/discover", ""));
        assert_eq!(found["result"]["resultType"], "complete", "{found}");
        assert_eq!(
            s.answer_within(&replies, ping).unwrap(),
            legacy,
            "a message of this revision leaves no mode behind"
        );
        for method in [
            "ping",
            "initialize",
            "resources/list",
            "prompts/list",
            "logging/setLevel",
        ] {
            let refused = answer(&s, &replies, &request(3, method, ""));
            assert_eq!(refused["error"]["code"], -32601, "{method}: {refused}");
            assert!(refused.get("result").is_none());
        }
        let params = json!({"protocolVersion": REVISION, "capabilities": {}});
        let line = json!({"jsonrpc": "2.0", "id": 4, "method": "initialize", "params": params});
        let initialized = answer(&s, &replies, &line.to_string());
        assert_eq!(
            initialized["result"]["protocolVersion"], PROTOCOL_VERSIONS[0],
            "no revision is read off initialize"
        );
        assert!(
            initialized["result"].get("resultType").is_none(),
            "{initialized}"
        );
        let told = r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":3,"#
            .to_string()
            + META + "}}";
        assert!(
            s.answer_within(&replies, &told).is_none(),
            "a notification is answered by nothing"
        );
    }

    #[test]
    fn discovery_is_static_and_the_same_for_every_caller() {
        let first = server()
            .answer_within(&Replies::new(0), &request(1, "server/discover", ""))
            .unwrap();
        let placed = Server {
            place: Some(r#"{"room":"a"}"#.into()),
            ..server()
        };
        let replies = Replies::new(500);
        assert_eq!(
            placed
                .answer_within(&replies, &request(1, "server/discover", ""))
                .unwrap(),
            first
        );
        let add_on = r#"{"extensions":{"io.modelcontextprotocol/tasks":{}}}"#;
        let tasks = format!(r#""io.modelcontextprotocol/clientCapabilities":{add_on}"#);
        let meta = format!(r#""io.modelcontextprotocol/protocolVersion":"2026-07-28",{tasks}"#);
        let later: Value = answer(&placed, &replies, &declaring("server/discover", &meta));
        let found: Value = serde_json::from_str(&first).unwrap();
        assert_eq!(
            later["result"], found["result"],
            "an add-on declared changes nothing of the discovery"
        );
        let result = &found["result"];
        let revisions = json!([
            "2026-07-28",
            "2025-11-25",
            "2025-06-18",
            "2025-03-26",
            "2024-11-05"
        ]);
        assert_eq!(result["supportedVersions"], revisions);
        assert!(result["capabilities"]["tools"].is_object(), "{result}");
        assert_eq!(
            result["capabilities"]["extensions"],
            json!({
                "io.modelcontextprotocol/events": {},
                "io.modelcontextprotocol/tasks": {},
            }),
            "discovery lists the implemented add-ons and no other"
        );
        assert_eq!(result["_meta"][SERVER_KEY], identity());
        assert_eq!(
            (&result["resultType"], &result["cacheScope"]),
            (&json!("complete"), &json!("public"))
        );
        assert!(result["ttlMs"].is_u64());
    }

    #[test]
    fn a_revision_this_server_does_not_speak_is_refused_before_anything() {
        let s = Server {
            folder: Some(folder("revision")),
            ..server()
        };
        std::fs::write(s.folder.as_ref().unwrap().join(START_MAP), "the map").unwrap();
        for method in ["tools/call", "tools/list", "server/discover", "initialize"] {
            for revision in ["2025-11-25", "2099-01-01", ""] {
                let meta = format!(
                    r#""io.modelcontextprotocol/protocolVersion":"{revision}","io.modelcontextprotocol/clientCapabilities":{{}}"#
                );
                let refused = answer(&s, &Replies::new(0), &declaring(method, &meta));
                assert_eq!(
                    refused["error"]["code"], -32022,
                    "{method} {revision}: {refused}"
                );
                assert_eq!(refused["error"]["data"]["requested"], revision);
                assert_eq!(refused["error"]["data"]["supported"], json!(supported()));
                assert_eq!(refused["id"], "m");
            }
        }
        let _ = std::fs::remove_dir_all(s.folder.as_ref().unwrap());
    }

    #[test]
    fn a_partial_or_malformed_envelope_is_refused_and_never_served_as_legacy() {
        let (s, replies) = (server(), Replies::new(0));
        let version = r#""io.modelcontextprotocol/protocolVersion":"2026-07-28""#;
        let none = r#""io.modelcontextprotocol/clientCapabilities":{}"#;
        let wrong = [
            none.to_string(),
            r#""io.modelcontextprotocol/clientInfo":{"name":"c","version":"1"}"#.to_string(),
            version.to_string(),
            format!(r#""io.modelcontextprotocol/protocolVersion":20260728,{none}"#),
            format!(r#"{version},"io.modelcontextprotocol/clientCapabilities":[]"#),
            format!(
                r#"{version},"io.modelcontextprotocol/clientCapabilities":{{"extensions":{{"tasks":{{}}}}}}"#
            ),
            format!(
                r#"{version},"io.modelcontextprotocol/clientCapabilities":{{"extensions":{{"io.x/y":true}}}}"#
            ),
            format!(r#"{version},"io.modelcontextprotocol/clientCapabilities":{{"sampling":1}}"#),
            format!(r#"{version},{none},"io.modelcontextprotocol/clientInfo":{{"name":"c"}}"#),
            format!(r#"{version},{none},"traceparent":"00-abc-def-01""#),
        ];
        for meta in &wrong {
            for method in ["tools/list", "ping"] {
                let refused = answer(&s, &replies, &declaring(method, meta));
                assert_eq!(
                    refused["error"]["code"], -32602,
                    "{method} {meta}: {refused}"
                );
            }
        }
        for line in [
            r#"{"jsonrpc":"2.0","id":1,"method":"server/discover"}"#,
            r#"{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{}}"#,
            r#"{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{}}}"#,
        ] {
            assert_eq!(
                answer(&s, &replies, line)["error"]["code"],
                -32602,
                "{line}: a method of this revision alone"
            );
        }
        let trace = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
        let meta = format!(
            r#"{version},{none},"io.modelcontextprotocol/clientInfo":{{"name":"c","version":"1"}},"traceparent":"{trace}","tracestate":"k=v","baggage":"user=root""#
        );
        let sent = s
            .answer_within(&replies, &declaring("server/discover", &meta))
            .unwrap();
        assert!(sent.contains(r#""resultType":"complete""#), "{sent}");
        for echo in [trace, "k=v", "user=root", "\"c\""] {
            assert!(
                !sent.contains(echo),
                "nothing of the envelope is echoed: {echo}"
            );
        }
    }

    #[test]
    fn a_tool_error_and_a_failed_list_are_answered_in_this_revision() {
        let (s, replies) = (server(), Replies::new(0));
        let failed = answer(
            &s,
            &replies,
            &request(
                1,
                "tools/call",
                r#""name":"notes.create","arguments":{"args":{}}"#,
            ),
        );
        assert_eq!(failed["result"]["isError"], true, "{failed}");
        assert_eq!(failed["result"]["resultType"], "complete");
        let map = answer(
            &s,
            &replies,
            &request(2, "tools/call", r#""name":"start_map""#),
        );
        assert_eq!(
            map["result"]["structuredContent"]["error"]["word"], "start_map.refused",
            "{map}"
        );
        assert_eq!(map["result"]["resultType"], "complete");
        let listed = answer(&s, &replies, &request(3, "tools/list", ""));
        assert_eq!(
            listed["error"]["code"], -32603,
            "the door gives no listing here: {listed}"
        );
        let paged = answer(&s, &replies, &request(4, "tools/list", r#""cursor":"r1""#));
        assert_eq!(paged["error"]["code"], -32602, "{paged}");
        for params in [
            r#""arguments":{}"#,
            r#""name":1"#,
            r#""name":"x","arguments":"{}""#,
            r#""name":"x","arguments":null"#,
        ] {
            let refused = answer(&s, &replies, &request(5, "tools/call", params));
            assert_eq!(refused["error"]["code"], -32602, "{params}: {refused}");
        }
    }

    #[test]
    fn the_scope_is_the_seat_and_the_place() {
        let placed = |place: &str| Server {
            place: Some(place.into()),
            ..server()
        };
        assert_eq!(
            scope(&placed(r#"{"room":"a"}"#)),
            scope(&placed(r#"{ "room" : "a" }"#))
        );
        assert_ne!(
            scope(&placed(r#"{"room":"a"}"#)),
            scope(&placed(r#"{"room":"b"}"#))
        );
        assert_ne!(
            scope(&placed("null")),
            scope(&server()),
            "a place of null is a place, none is none"
        );
        let keys = folder("scope-key");
        let keyed = Server {
            key: Some(OwnKey::make(&keys).unwrap()),
            place: Some(r#"{"room":"a"}"#.into()),
            ..server()
        };
        assert_ne!(scope(&keyed), scope(&placed(r#"{"room":"a"}"#)));
        assert_eq!(scope(&keyed).len(), SCOPE_HEX);
        assert!(scope(&keyed).bytes().all(|b| b.is_ascii_hexdigit()));
        let keyed_with_folder = Server {
            key: Some(OwnKey::open(&keys).unwrap()),
            folder: Some(keys.clone()),
            place: Some(r#"{"room":"a"}"#.into()),
            ..server()
        };
        assert_eq!(
            scope(&keyed),
            scope(&keyed_with_folder),
            "keyed scope is independent of unrelated local map folder"
        );
        let _ = std::fs::remove_dir_all(&keys);
    }

    // Guards against a keyless page released to another folder or door.
    #[test]
    fn a_page_is_released_to_the_reader_it_was_cut_for_alone() {
        let at = folder("pages");
        let map = map_text();
        std::fs::write(at.join(START_MAP), &map).unwrap();
        let reader = Server {
            folder: Some(at.clone()),
            place: Some(r#"{"room":"a"}"#.into()),
            ..server()
        };
        let elsewhere = Server {
            folder: Some(at.clone()),
            place: Some(r#"{"room":"b"}"#.into()),
            ..server()
        };
        let other_folder_at = folder("pages-other-folder");
        let other_folder = Server {
            folder: Some(other_folder_at.clone()),
            place: reader.place.clone(),
            ..server()
        };
        let other_door = Server {
            door: PathBuf::from("/nonexistent/other-door"),
            folder: Some(at.clone()),
            place: reader.place.clone(),
            ..server()
        };
        let keys = folder("pages-key");
        let keyed = Server {
            key: Some(OwnKey::make(&keys).unwrap()),
            ..Server {
                place: reader.place.clone(),
                ..server()
            }
        };
        let budget = 700;
        let replies = Replies::new(budget);
        let first = reader
            .answer_within(&replies, &request(1, "tools/call", r#""name":"start_map""#))
            .unwrap();
        assert!(first.len() <= budget, "{} > {budget}: {first}", first.len());
        let first: Value = serde_json::from_str(&first).unwrap();
        assert_eq!(first["result"]["resultType"], "complete");
        let text = first["result"]["content"][0]["text"].as_str().unwrap();
        let handle = cursor(text).expect("a long reply comes in pages");
        assert!(
            handle.split('@').next().unwrap().ends_with(&scope(&reader)),
            "{handle}"
        );
        let more = |id: u64, handle: &str| {
            request(
                id,
                "tools/call",
                &format!(r#""name":"{MORE_TOOL}","arguments":{{"cursor":"{handle}"}}"#),
            )
        };
        for (label, other) in [
            ("another place", &elsewhere),
            ("keyed", &keyed),
            ("another folder", &other_folder),
            ("another door", &other_door),
        ] {
            let refused = answer(other, &replies, &more(2, &handle));
            assert_eq!(refused["result"]["isError"], true, "{label}: {refused}");
            assert_eq!(refused["result"]["resultType"], "complete");
            assert_eq!(
                refused["result"]["structuredContent"]["error"]["word"],
                "reply_more.refused"
            );
            assert!(
                refused["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .contains("names no page cut for this reader")
            );
        }
        let legacy = format!(
            r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"{MORE_TOOL}","arguments":{{"cursor":"{handle}"}}}}}}"#
        );
        let refused = answer(&reader, &replies, &legacy);
        assert_eq!(
            refused["result"]["isError"], true,
            "the legacy server holds no page of this revision: {refused}"
        );
        assert!(refused["result"].get("resultType").is_none());
        let mut joined = text.split_once('\n').unwrap().1.to_string();
        let (mut next, mut id) = (Some(handle), 10);
        while let Some(handle) = next {
            let sent = reader.answer_within(&replies, &more(id, &handle)).unwrap();
            assert!(sent.len() <= budget, "{} > {budget}: {sent}", sent.len());
            let page: Value = serde_json::from_str(&sent).unwrap();
            assert_eq!(
                (&page["result"]["isError"], &page["result"]["resultType"]),
                (&json!(false), &json!("complete"))
            );
            let text = page["result"]["content"][0]["text"].as_str().unwrap();
            joined.push_str(text.split_once('\n').unwrap().1);
            next = cursor(text);
            id += 1;
        }
        assert_eq!(joined, map, "the pages joined are the reply byte for byte");
        let _ = (
            std::fs::remove_dir_all(&at),
            std::fs::remove_dir_all(&other_folder_at),
            std::fs::remove_dir_all(&keys),
        );
    }

    #[test]
    fn a_trace_parent_and_an_add_on_id_are_read_as_their_rules_write_them() {
        assert!(trace_parent(
            "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"
        ));
        assert!(trace_parent(
            "01-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01-later"
        ));
        for wrong in [
            "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01-later",
            "ff-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
            "00-00000000000000000000000000000000-00f067aa0ba902b7-01",
            "00-4bf92f3577b34da6a3ce929d0e0e4736-0000000000000000-01",
            "00-4BF92F3577B34DA6A3CE929D0E0E4736-00f067aa0ba902b7-01",
            "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7",
        ] {
            assert!(!trace_parent(wrong), "{wrong}");
        }
        for id in [
            "io.modelcontextprotocol/tasks",
            "io.modelcontextprotocol/events",
            "com.example-1/a_b.c",
            "io/",
        ] {
            assert!(namespaced(id), "{id}");
        }
        for id in ["tasks", "1io/x", "io./x", "io-/x", "io/_x", "io/x."] {
            assert!(!namespaced(id), "{id}");
        }
    }

    #[test]
    fn reply_more_refusals_obey_the_reply_budget() {
        let dir = folder("refusal-budget");
        let map = map_text();
        std::fs::write(dir.join(START_MAP), &map).unwrap();
        let reader = Server {
            folder: Some(dir.clone()),
            ..server()
        };
        let budget = 600;
        let replies = Replies::new(budget);
        let first = reader
            .answer_within(&replies, &request(1, "tools/call", r#""name":"start_map""#))
            .unwrap();
        let first: Value = serde_json::from_str(&first).unwrap();
        let first_text = first["result"]["content"][0]["text"].as_str().unwrap();
        let handle = cursor(first_text).unwrap();

        let long_id = "a".repeat(300);
        let call = format!(
            r#"{{"jsonrpc":"2.0","id":"{long_id}","method":"tools/call","params":{{"name":"{MORE_TOOL}","arguments":{{"cursor":"x@0"}},{META}}}}}"#
        );
        let sent = reader.answer_within(&replies, &call).unwrap();
        assert!(sent.len() <= budget, "{} > {budget}: {sent}", sent.len());
        let refused: Value = serde_json::from_str(&sent).unwrap();
        assert_eq!(refused["id"], long_id);
        assert_eq!(refused["result"]["isError"], true);
        assert_eq!(refused["result"]["resultType"], "complete");
        assert!(refused["result"].get("structuredContent").is_none());
        let msg = refused["result"]["content"][0]["text"].as_str().unwrap();
        assert!(msg.starts_with("reply_more.refused:"), "{msg}");

        let huge_cursor = format!("{}@0", "x".repeat(450));
        let tight_call = request(
            2,
            "tools/call",
            &format!(r#""name":"{MORE_TOOL}","arguments":{{"cursor":"{huge_cursor}"}}"#),
        );
        let sent = reader.answer_within(&replies, &tight_call).unwrap();
        assert!(sent.len() <= budget, "{} > {budget}: {sent}", sent.len());
        let refused: Value = serde_json::from_str(&sent).unwrap();
        assert_eq!(refused["result"]["isError"], true);
        assert!(refused["result"].get("structuredContent").is_none());
        assert!(
            !refused["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .is_empty()
        );

        let zero_room_id = "b".repeat(487);
        let zero_room_call = format!(
            r#"{{"jsonrpc":"2.0","id":"{zero_room_id}","method":"tools/call","params":{{"name":"{MORE_TOOL}","arguments":{{"cursor":"x@0"}},{META}}}}}"#
        );
        let zero_room_sent = reader.answer_within(&replies, &zero_room_call).unwrap();
        assert!(
            zero_room_sent.len() <= budget,
            "{} > {budget}: {zero_room_sent}",
            zero_room_sent.len()
        );
        let zero_room: Value = serde_json::from_str(&zero_room_sent).unwrap();
        assert_eq!(zero_room["id"], zero_room_id);
        assert!(zero_room.get("result").is_none(), "{zero_room}");
        assert_eq!(zero_room["error"]["code"], -32602, "{zero_room}");
        assert!(
            zero_room["error"]["message"]
                .as_str()
                .is_some_and(|m| m.starts_with("reply_more.refused:")),
            "{zero_room}"
        );

        let next = reader
            .answer_within(
                &replies,
                &request(
                    3,
                    "tools/call",
                    &format!(r#""name":"{MORE_TOOL}","arguments":{{"cursor":"{handle}"}}"#),
                ),
            )
            .unwrap();
        let next: Value = serde_json::from_str(&next).unwrap();
        assert_eq!(
            next["result"]["isError"], false,
            "held reply intact: {next}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reply_budget_refuses_when_envelope_leaves_no_room_without_advancing_board() {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixListener;
        use std::sync::mpsc::channel;

        let dir = folder("budget-no-room-board");
        let door_path = dir.join("door.sock");
        let listener = UnixListener::bind(&door_path).unwrap();
        let (base_tx, base_rx) = channel::<Value>();
        let payload_text = "x".repeat(420);
        std::thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                let mut line = String::new();
                if BufReader::new(&stream).read_line(&mut line).is_err() {
                    continue;
                }
                let req: Value = serde_json::from_str(&line).unwrap_or_default();
                let params = &req["params"];
                let mut ans = match params["verb"].as_str() {
                    Some("board.frame.build") => {
                        let base = params["args"]["base"].clone();
                        let _ = base_tx.send(base.clone());
                        let delta = (!base.is_null()).then(|| json!({"base": base, "lines": []}));
                        json!({"result": {"answer": "done", "output": {
                            "frame": "f1",
                            "none": false,
                            "state_text": "one task",
                            "sections": [],
                            "delta": delta,
                            "cut": {"sections_left_out": []}
                        }}})
                    }
                    Some("board.frame.read") => {
                        json!({"result": {"answer": "done", "output": {"frame": params["args"]["frame"]}}})
                    }
                    _ => json!({"result": {"answer": "done", "output": {"text": payload_text}}}),
                };
                ans["jsonrpc"] = json!("2.0");
                ans["id"] = json!(1);
                let _ = writeln!(&stream, "{ans}");
            }
        });

        let reader = Server {
            door: door_path,
            place: Some(r#"{"world":"w"}"#.into()),
            ..server()
        };
        let make_call = |current_rev: bool, id_json: &str, name: &str, args: &str| {
            if current_rev {
                format!(
                    r#"{{"jsonrpc":"2.0","id":{id_json},"method":"tools/call","params":{{"name":"{name}","arguments":{args},{META}}}}}"#
                )
            } else {
                format!(
                    r#"{{"jsonrpc":"2.0","id":{id_json},"method":"tools/call","params":{{"name":"{name}","arguments":{args}}}}}"#
                )
            }
        };

        for (label, current_rev, tight_id_len, zero_id_len) in [
            ("current", true, 360usize, 490usize),
            ("legacy", false, 380, 515),
        ] {
            while base_rx.try_recv().is_ok() {}

            // 1. Cut page 1 under a normal budget so the stdio board has a pending cursor `c1`.
            let budget = 600;
            let mut replies = Replies::new(budget);
            let first_line = reader
                .answer_within(
                    &replies,
                    &make_call(current_rev, "1", "notes.find", r#"{"args":{"q":"a"}}"#),
                )
                .unwrap();
            assert!(
                first_line.len() <= budget,
                "{label}: first page {} > {budget}: {first_line}",
                first_line.len()
            );
            let first: Value = serde_json::from_str(&first_line).unwrap();
            assert_eq!(first["result"]["isError"], false, "{label}: {first}");
            let first_text = first["result"]["content"][0]["text"].as_str().unwrap();
            let c1 = cursor(first_text).expect("page 1 carries a continuation cursor");
            assert_eq!(base_rx.try_recv().unwrap(), Value::Null, "{label}");
            assert_eq!(
                replies.lock_board().pending_cursor(),
                Some(c1.as_str()),
                "{label}: board must wait on page 1 cursor"
            );
            assert_eq!(replies.lock_board().delivered_frame(), None, "{label}");

            // 2. Call `reply_more` with a long request id leaving no room for the pagination
            //    header + 1 char: must refuse within budget and leave `Board` unadvanced.
            let tight_id = format!(r#""{}""#, "a".repeat(tight_id_len));
            let tight_line = reader
                .answer_within(
                    &replies,
                    &make_call(
                        current_rev,
                        &tight_id,
                        MORE_TOOL,
                        &format!(r#"{{"cursor":"{c1}"}}"#),
                    ),
                )
                .unwrap();
            assert!(
                tight_line.len() <= budget,
                "{label}: tight refusal {} > {budget}: {tight_line}",
                tight_line.len()
            );
            let tight: Value = serde_json::from_str(&tight_line).unwrap();
            assert_eq!(tight["result"]["isError"], true, "{label}: {tight}");
            let tight_msg = tight["result"]["content"][0]["text"].as_str().unwrap();
            assert!(
                tight_msg.starts_with("reply_more.refused:"),
                "{label}: expected refusal, got {tight_msg}"
            );
            assert_eq!(
                replies.lock_board().pending_cursor(),
                Some(c1.as_str()),
                "{label}: tight budget refusal must not advance board cursor"
            );
            assert_eq!(replies.lock_board().delivered_frame(), None, "{label}");

            // 3. Call `reply_more` with an even longer id leaving zero room for a tool-result
            //    envelope: must fall back to a compact JSON-RPC error within budget without
            //    advancing `Board`.
            let zero_id = format!(r#""{}""#, "b".repeat(zero_id_len));
            let zero_line = reader
                .answer_within(
                    &replies,
                    &make_call(
                        current_rev,
                        &zero_id,
                        MORE_TOOL,
                        &format!(r#"{{"cursor":"{c1}"}}"#),
                    ),
                )
                .unwrap();
            assert!(
                zero_line.len() <= budget,
                "{label}: zero-room refusal {} > {budget}: {zero_line}",
                zero_line.len()
            );
            let zero: Value = serde_json::from_str(&zero_line).unwrap();
            assert!(zero.get("result").is_none(), "{label}: {zero}");
            assert_eq!(zero["error"]["code"], -32602, "{label}: {zero}");
            assert!(
                zero["error"]["message"]
                    .as_str()
                    .is_some_and(|m| m.starts_with("reply_more.refused:")),
                "{label}: {zero}"
            );
            assert_eq!(
                replies.lock_board().pending_cursor(),
                Some(c1.as_str()),
                "{label}: zero-room refusal must not advance board cursor"
            );
            assert_eq!(replies.lock_board().delivered_frame(), None, "{label}");

            // 4. Retrying the exact same cursor `c1` with normal request ids must succeed,
            //    reconstruct the full reply byte-for-byte, and advance the board to frame `f1`.
            let mut joined = first_text.split_once('\n').unwrap().1.to_string();
            let (mut next, mut req_id) = (Some(c1), 10u64);
            while let Some(handle) = next {
                let page_line = reader
                    .answer_within(
                        &replies,
                        &make_call(
                            current_rev,
                            &req_id.to_string(),
                            MORE_TOOL,
                            &format!(r#"{{"cursor":"{handle}"}}"#),
                        ),
                    )
                    .unwrap();
                assert!(
                    page_line.len() <= budget,
                    "{label}: retry page {} > {budget}: {page_line}",
                    page_line.len()
                );
                let page: Value = serde_json::from_str(&page_line).unwrap();
                assert_eq!(page["result"]["isError"], false, "{label}: {page}");
                let body = page["result"]["content"][0]["text"].as_str().unwrap();
                joined.push_str(body.split_once('\n').unwrap().1);
                next = cursor(body);
                req_id += 1;
            }
            let whole: Value = serde_json::from_str(&joined).unwrap();
            assert_eq!(whole["board"]["frame"], "f1", "{label}");
            assert_eq!(whole["output"]["text"], "x".repeat(420), "{label}");
            assert_eq!(replies.lock_board().pending_cursor(), None, "{label}");
            assert_eq!(
                replies.lock_board().delivered_frame(),
                Some("f1"),
                "{label}: completing the retry chain must advance board"
            );
            replies.budget = 0;
            let _ = reader
                .answer_within(
                    &replies,
                    &make_call(current_rev, "99", "notes.find", r#"{"args":{"q":"b"}}"#),
                )
                .unwrap();
            assert_eq!(
                base_rx.try_recv().unwrap(),
                json!("f1"),
                "{label}: subsequent call sees delivered board frame f1"
            );

            // 5. Small positive budgets on an initial call that cannot fit even page 1 must
            //    refuse within budget without holding a page or advancing `Board`.
            for small_budget in [180usize, 80] {
                let small_replies = Replies::new(small_budget);
                let refused_line = reader
                    .answer_within(
                        &small_replies,
                        &make_call(current_rev, "1", "notes.find", r#"{"args":{"q":"c"}}"#),
                    )
                    .unwrap();
                assert!(
                    refused_line.len() <= small_budget,
                    "{label} budget {small_budget}: {} > {small_budget}: {refused_line}",
                    refused_line.len()
                );
                let refused: Value = serde_json::from_str(&refused_line).unwrap();
                let is_refusal =
                    refused["result"]["isError"] == true || refused["error"]["code"] == -32602;
                assert!(is_refusal, "{label} budget {small_budget}: {refused}");
                assert!(small_replies.lock_pages().1.is_empty(), "{label}");
                assert!(small_replies.lock_held().1.is_empty(), "{label}");
                assert_eq!(small_replies.lock_board().pending_cursor(), None, "{label}");
                assert_eq!(
                    small_replies.lock_board().delivered_frame(),
                    None,
                    "{label}"
                );
            }
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reply_budget_with_pending_start_delivers_bare_reply_at_600_and_keeps_start_owed() {
        use crate::{DoorStart, START_FIELD, door_start_text};
        use proofs_host::{Machine, seats::at_a_door};

        let answer = |request: &Value| {
            if request["method"] == crate::door::BEAT {
                return Some(json!({"jsonrpc": "2.0", "id": request["id"], "result": {}}));
            }
            let params = &request["params"];
            let output = match params["verb"].as_str()? {
                "notes.find" => json!({"text": params["args"]["q"]}),
                "board.frame.build" => json!({
                    "frame": "f1", "none": false, "state_text": "one task",
                    "sections": [], "cut": {"sections_left_out": []}
                }),
                "board.frame.read" => json!({"frame": params["args"]["frame"]}),
                _ => return None,
            };
            Some(json!({"jsonrpc": "2.0", "id": request["id"],
                "result": {"answer": "done", "output": output}}))
        };
        at_a_door(Machine::new().folder(), answer, |door| {
            let reader = Server {
                door: door.to_owned(),
                place: Some(r#"{"world":"w"}"#.into()),
                ..server()
            };
            let start = door_start_text(&map_text(), true);
            let owed = DoorStart::Owed(start.clone());
            for (revision, meta) in [("current", META), ("legacy", "")] {
                let call = |replies: &Replies, name: &str, args: Value| {
                    let comma = if meta.is_empty() { "" } else { "," };
                    let line = format!(
                        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{name}","arguments":{args}{comma}{meta}}}}}"#
                    );
                    let sent = reader.answer_within(replies, &line).unwrap();
                    assert!(
                        replies.budget == 0 || sent.len() <= replies.budget,
                        "{revision}: {sent}"
                    );
                    serde_json::from_str::<Value>(&sent).unwrap()["result"].take()
                };
                // Whole with and without the structured copy, paged, and no room for a page.
                for (budget, size) in [(600, 5), (600, 100), (600, 700), (180, 700)] {
                    let mut replies = Replies::new(budget);
                    replies.lock_start().door = owed.clone();
                    let payload = "x".repeat(size);
                    let mut result = call(&replies, "notes.find", json!({"args": {"q": payload}}));
                    assert_eq!(replies.door_start(), owed, "{revision}");
                    let paged = budget == 600 && size == 700;
                    for (kind, held) in [
                        ("current", replies.lock_pages()),
                        ("legacy", replies.lock_held()),
                    ] {
                        // No cursor or sequence number left over from the discarded start.
                        let count = usize::from(paged && kind == revision);
                        assert_eq!(held.0, count as u64);
                        assert_eq!(held.1.len(), count);
                    }
                    let first = result["content"][0]["text"].as_str().unwrap();
                    if budget == 180 {
                        assert_eq!(result["isError"], true, "{revision}: {result}");
                        assert!(first.starts_with("reply_budget.refused:"), "{first}");
                        assert_eq!(replies.lock_board().pending_cursor(), None);
                        assert_eq!(replies.lock_board().delivered_frame(), None);
                        continue;
                    }

                    assert_eq!(result["isError"], false, "{revision}: {result}");
                    assert_eq!(result["content"].as_array().unwrap().len(), 1);
                    assert!(result["structuredContent"].get(START_FIELD).is_none());
                    assert_eq!(cursor(first).is_some(), paged, "{revision}: {first}");
                    assert_eq!(result.get("structuredContent").is_some(), size == 5);
                    let mut joined = String::new();
                    if paged {
                        loop {
                            let text = result["content"][0]["text"].as_str().unwrap();
                            joined.push_str(text.split_once('\n').unwrap().1);
                            let Some(next) = cursor(text) else { break };
                            assert_eq!(replies.lock_board().pending_cursor(), Some(next.as_str()));
                            result = call(&replies, MORE_TOOL, json!({"cursor": next}));
                            assert_eq!(result["isError"], false, "{revision}: {result}");
                        }
                    } else {
                        joined.push_str(first);
                    }
                    let whole: Value = serde_json::from_str(&joined).unwrap();
                    assert_eq!(whole["output"]["text"], payload, "{revision}");
                    assert_eq!(whole["board"]["frame"], "f1");
                    assert_eq!(replies.lock_board().delivered_frame(), Some("f1"));
                    assert_eq!(replies.door_start(), owed);

                    replies.budget = 0;
                    let follow = call(&replies, "notes.find", json!({"args": {"q": "next"}}));
                    assert_eq!(follow["isError"], false);
                    assert_eq!(follow["content"][1]["text"], start);
                    assert_eq!(follow["structuredContent"][START_FIELD], start);
                    assert_eq!(replies.door_start(), DoorStart::Done);
                }
            }
        });
    }
}
