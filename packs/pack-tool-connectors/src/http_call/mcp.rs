//! Stateless MCP Requests (2026-07-28) and the Events beta poll subset.
//! Only the caller knows an endpoint, owns credentials, or allocates request ids.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use serde_json::{Value, json};

const REVISION: &str = "2026-07-28";
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const EVENTS: &str = "io.modelcontextprotocol/events";

pub enum Operation<'a> {
    Discover {
        events: bool,
    },
    ListTools {
        cursor: Option<&'a str>,
    },
    Read {
        name: &'a str,
        arguments: &'a Value,
        input_schema: &'a Value,
        approved: &'a [String],
    },
    ListEvents {
        cursor: Option<&'a str>,
    },
    Poll {
        name: &'a str,
        arguments: &'a Value,
        cursor: Option<&'a str>,
        input_schema: &'a Value,
        approved: &'a [String],
    },
}

pub struct Post {
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Debug, PartialEq)]
pub enum Reply {
    Discovery {
        supported_versions: Vec<String>,
        capabilities: Value,
    },
    Conflict {
        supported_versions: Vec<String>,
    },
    Tools {
        tools: Vec<Value>,
        next_cursor: Option<String>,
    },
    Read {
        content: Vec<Value>,
        structured_content: Option<Value>,
        is_error: bool,
    },
    InputRequired {
        input_requests: Option<Value>,
        request_state: Option<String>,
    },
    Events {
        events: Vec<Value>,
        next_cursor: Option<String>,
    },
    Poll {
        events: Vec<Value>,
        cursor: Option<String>,
        truncated: bool,
        has_more: bool,
        next_poll_ms: u64,
    },
    UnsupportedVersion {
        requested: String,
        supported: Vec<String>,
    },
    RpcError {
        code: i64,
    },
}

// Validate against the local meta-schema, never compile a peer's schema or
// resolve its references. As in the pack's admission profile, support 2020-12.
fn schema(value: &Value) -> bool {
    value.is_object()
        && value
            .get("$schema")
            .is_none_or(|v| v == "https://json-schema.org/draft/2020-12/schema")
        && jsonschema::draft202012::meta::is_valid(value)
}

fn input_schema(value: &Value) -> bool {
    value["type"] == "object" && schema(value)
}

// Check the unprefixed name. Adding Mcp-Param- must never let a declaration
// through that the pack would not allow as a header in its own right.
fn allowed_name(name: &str) -> bool {
    const RESERVED: &[&str] = &[
        "accept",
        "accept-encoding",
        "expect",
        "upgrade",
        "trailer",
        "te",
        "keep-alive",
        "proxy-connection",
        "user-agent",
        "origin",
        "referer",
        "forwarded",
        "via",
        "proxy-authenticate",
        "www-authenticate",
        "authentication-info",
        "set-cookie",
        "api-key",
        "x-api-key",
        "x-auth-token",
        "x-access-token",
        "x-mcp-header",
        "idempotency-key",
        "x-idempotency-key",
        "last-event-id",
        "x-mcp-subscription-id",
    ];
    !super::HEADERS_NO_TOOL_CARRIES.contains(&name)
        && !RESERVED.contains(&name)
        && !name.starts_with("mcp-")
        && http::HeaderName::from_bytes(name.as_bytes()).is_ok()
        && http::HeaderName::from_bytes(format!("Mcp-Param-{name}").as_bytes()).is_ok()
}

struct Binding {
    parameter: String,
    alias: String,
    kind: Primitive,
}

enum Primitive {
    String,
    Boolean,
    Integer,
}

fn declarations(schema: &Value) -> Result<Vec<Binding>, String> {
    let mut names = BTreeSet::new();
    let mut bindings = Vec::new();
    // Reuse the pack's rejection of declarations outside direct root properties.
    // Unlike the legacy split, July allows neither boolean shorthand nor false.
    let declared = super::declared_header_arguments(schema)?;
    if let Some(properties) = schema["properties"].as_object() {
        if properties.values().any(|p| p["x-mcp-header"].is_boolean()) {
            return Err("x-mcp-header must be a name".into());
        }
    }
    for (parameter, alias) in declared {
        if !allowed_name(&alias) || !names.insert(alias.clone()) {
            return Err("reserved, invalid or duplicate MCP header name".into());
        }
        let kind = match schema["properties"][&parameter]["type"].as_str() {
            Some("string") => Primitive::String,
            Some("integer") => Primitive::Integer,
            Some("boolean") => Primitive::Boolean,
            _ => return Err("not a primitive MCP header parameter".into()),
        };
        bindings.push(Binding {
            parameter,
            alias,
            kind,
        });
    }
    Ok(bindings)
}

fn authorized(schema: &Value, approved: &[String]) -> Result<Vec<Binding>, String> {
    if !input_schema(schema) {
        return Err("expected an object schema (Draft 2020-12)".into());
    }
    let mut names = BTreeSet::new();
    for name in approved {
        if *name != name.to_ascii_lowercase() || !allowed_name(name) || !names.insert(name) {
            return Err("invalid or duplicate header approval".into());
        }
    }
    let bindings = declarations(schema)?;
    if bindings.iter().any(|b| !names.contains(&b.alias)) {
        return Err("unapproved MCP header".into());
    }
    Ok(bindings)
}

/// Screen every declaration, even when this particular call has no value for it.
pub fn screen_headers(input_schema: &Value, approved: &[String]) -> Result<(), String> {
    authorized(input_schema, approved).map(|_| ())
}

// Streamable HTTP Value Encoding: RFC 4648, padded, over the UTF-8 bytes.
fn header_text(text: &str) -> Result<String, String> {
    if text.chars().any(char::is_control) {
        return Err("control character in MCP header".into());
    }
    let sentinel = text.starts_with("=?base64?") && text.ends_with("?=");
    if text.is_ascii() && text.trim() == text && !sentinel {
        return Ok(text.to_owned());
    }
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::from("=?base64?");
    for chunk in text.as_bytes().chunks(3) {
        let mut bytes = [0; 4];
        bytes[1..=chunk.len()].copy_from_slice(chunk);
        let bits = u32::from_be_bytes(bytes) as usize;
        for i in 0..4 {
            let index = (bits >> (18 - i * 6)) & 63;
            encoded.push(if i > chunk.len() {
                '='
            } else {
                ALPHABET[index] as char
            });
        }
    }
    encoded.push_str("?=");
    Ok(encoded)
}

impl Primitive {
    fn encode(&self, value: &Value) -> Result<String, String> {
        const SAFE_INTEGER: u64 = (1 << 53) - 1;
        match (self, value) {
            (Self::String, Value::String(s)) => header_text(s),
            (Self::Boolean, Value::Bool(b)) => Ok(b.to_string()),
            (Self::Integer, Value::Number(n))
                if n.as_i64().is_some_and(|i| i.unsigned_abs() <= SAFE_INTEGER) =>
            {
                Ok(n.to_string())
            }
            _ => Err("wrong type or unsafe integer for MCP header".into()),
        }
    }
}

fn page(cursor: Option<&str>) -> Value {
    match cursor {
        Some(c) => json!({"cursor": c}),
        None => json!({}),
    }
}

impl Operation<'_> {
    fn capabilities(&self) -> Value {
        match self {
            Self::Discover { events: true } | Self::ListEvents { .. } | Self::Poll { .. } => {
                json!({"extensions": {(EVENTS): {}}})
            }
            Self::Read { .. } => json!({"elicitation": {"form": {}}}),
            _ => json!({}),
        }
    }

    fn parameters(&self) -> (&'static str, Value) {
        match self {
            Self::Discover { .. } => ("server/discover", json!({})),
            Self::ListTools { cursor } => ("tools/list", page(*cursor)),
            Self::ListEvents { cursor } => ("events/list", page(*cursor)),
            Self::Read {
                name, arguments, ..
            } => ("tools/call", json!({"name": name, "arguments": arguments})),
            Self::Poll {
                name,
                arguments,
                cursor,
                ..
            } => (
                "events/poll",
                json!({
                    "name": name, "arguments": arguments, "cursor": cursor
                }),
            ),
        }
    }

    fn bindings(&self) -> Result<Vec<Binding>, String> {
        match self {
            Self::Read {
                input_schema,
                approved,
                ..
            }
            | Self::Poll {
                input_schema,
                approved,
                ..
            } => authorized(input_schema, approved),
            _ => Ok(Vec::new()),
        }
    }
}

/// Build one POST for a fresh caller-supplied id. No transport or session state.
pub fn request(
    id: &str,
    client_name: &str,
    client_version: &str,
    op: &Operation<'_>,
) -> Result<Post, String> {
    if id.is_empty() || client_name.is_empty() || client_version.is_empty() {
        return Err("missing request id or client identity".into());
    }
    let (method, mut params) = op.parameters();
    params["_meta"] = json!({
        (VERSION_KEY): REVISION,
        "io.modelcontextprotocol/clientInfo": {"name": client_name, "version": client_version},
        "io.modelcontextprotocol/clientCapabilities": op.capabilities()
    });
    let envelope = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
    let headers = routing_headers(&envelope, op.bindings()?)?;
    let body = serde_json::to_vec(&envelope).map_err(|e| e.to_string())?;
    Ok(Post {
        method: "POST".into(),
        headers,
        body,
    })
}

fn routing_headers(
    envelope: &Value,
    bindings: Vec<Binding>,
) -> Result<Vec<(String, String)>, String> {
    let params = &envelope["params"];
    let mut headers = vec![
        ("Content-Type".into(), "application/json".into()),
        (
            "Accept".into(),
            "application/json, text/event-stream".into(),
        ),
        (
            "MCP-Protocol-Version".into(),
            string(&params["_meta"][VERSION_KEY])?,
        ),
        ("Mcp-Method".into(), string(&envelope["method"])?),
    ];
    if let Some(name) = params.get("name") {
        let name = name
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("missing MCP name")?;
        if !params["arguments"].is_object() {
            return Err("MCP arguments must be an object".into());
        }
        headers.push(("Mcp-Name".into(), header_text(name)?));
    }
    for b in bindings {
        let value = &params["arguments"][&b.parameter];
        if !value.is_null() {
            headers.push((format!("Mcp-Param-{}", b.alias), b.kind.encode(value)?));
        }
    }
    Ok(headers)
}

fn string(value: &Value) -> Result<String, String> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "expected an MCP string".into())
}

fn strings(value: &Value) -> Result<Vec<String>, String> {
    value
        .as_array()
        .ok_or("expected an array of strings")?
        .iter()
        .map(string)
        .collect()
}

/// Decode exactly one July answer. Response headers are not evidence of a
/// protocol selection and cannot establish a session or a resume point.
pub fn decode(
    id: &str,
    op: &Operation<'_>,
    envelope: &Value,
    response_headers: &[(String, String)],
) -> Result<Reply, String> {
    let _ = response_headers;
    let fields = envelope.as_object().ok_or("not a JSON-RPC object")?;
    if id.is_empty() || envelope["id"] != id || envelope["jsonrpc"] != "2.0" || fields.len() != 3 {
        return Err("not a matching JSON-RPC reply".into());
    }
    if let Some(error) = fields.get("error") {
        return rpc_error(error);
    }
    let result = fields.get("result").ok_or("missing JSON-RPC result")?;
    if !result.get("_meta").is_none_or(result_meta) {
        return Err("invalid result metadata".into());
    }
    match (result["resultType"].as_str(), op) {
        (Some("complete"), Operation::Discover { .. }) => discovery(result),
        (Some("complete"), Operation::ListTools { .. }) => tools(result),
        (Some("complete"), Operation::Read { .. }) => read(result),
        (Some("complete"), Operation::ListEvents { .. }) => events(result),
        (Some("complete"), Operation::Poll { name, .. }) => poll(result, name),
        (Some("input_required"), Operation::Read { .. }) => input_required(result),
        _ => Err("missing or unexpected resultType for this operation".into()),
    }
}

fn rpc_error(error: &Value) -> Result<Reply, String> {
    let code = error["code"].as_i64().ok_or("missing integer error code")?;
    if !error["message"].is_string() {
        return Err("missing error message".into());
    }
    if code == -32022 {
        let data = &error["data"];
        return Ok(Reply::UnsupportedVersion {
            requested: string(&data["requested"])?,
            supported: strings(&data["supported"])?,
        });
    }
    Ok(Reply::RpcError { code })
}

// Reject mixed answer shapes (including a task alongside a normal result).
// Do not search inside data, such as structuredContent, for protocol words.
fn result_fields(result: &Value, allowed: &[&str]) -> Result<(), String> {
    let fields = result.as_object().ok_or("expected an MCP result object")?;
    for key in fields.keys() {
        if !matches!(key.as_str(), "resultType" | "_meta") && !allowed.contains(&key.as_str()) {
            return Err("unexpected field for this MCP result".into());
        }
    }
    Ok(())
}

fn string_format(format: &str) -> jsonschema::Validator {
    jsonschema::draft202012::options()
        .should_validate_formats(true)
        .build(&json!({"type":"string", "format":format}))
        .expect("fixed wire string format")
}

static DATE_TIME: LazyLock<jsonschema::Validator> = LazyLock::new(|| string_format("date-time"));
static URI: LazyLock<jsonschema::Validator> = LazyLock::new(|| string_format("uri"));

fn metadata(item: &Value) -> bool {
    item.get("_meta").is_none_or(Value::is_object)
}

fn described(item: &Value) -> bool {
    item.get("title").is_none_or(Value::is_string)
        && item.get("description").is_none_or(Value::is_string)
}

fn icons(value: &Value) -> bool {
    value.as_array().is_some_and(|icons| {
        icons.iter().all(|icon| {
            URI.is_valid(&icon["src"])
                && icon.get("mimeType").is_none_or(Value::is_string)
                && icon
                    .get("theme")
                    .is_none_or(|t| t == "light" || t == "dark")
                && icon.get("sizes").is_none_or(string_list)
        })
    })
}

fn named(item: &Value) -> bool {
    item["name"].is_string() && described(item) && item.get("icons").is_none_or(icons)
}

fn result_meta(meta: &Value) -> bool {
    meta.is_object()
        && meta
            .get("io.modelcontextprotocol/serverInfo")
            .is_none_or(|info| {
                named(info)
                    && info["version"].is_string()
                    && info.get("websiteUrl").is_none_or(|u| URI.is_valid(u))
            })
}

fn cache_hints(result: &Value) -> Result<(), String> {
    if !matches!(result["cacheScope"].as_str(), Some("private" | "public"))
        || !result["ttlMs"].is_u64()
    {
        return Err("invalid or missing cache hints".into());
    }
    Ok(())
}

fn flags(value: &Value, keys: &[&str]) -> bool {
    value.is_object()
        && keys
            .iter()
            .all(|k| value.get(*k).is_none_or(Value::is_boolean))
}

fn settings(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|map| map.values().all(Value::is_object))
}

fn capabilities(caps: &Value) -> bool {
    caps.is_object()
        && caps.get("extensions").is_none_or(settings)
        && caps["extensions"]
            .get(EVENTS)
            .is_none_or(|s| flags(s, &["listChanged"]))
        && caps.get("experimental").is_none_or(settings)
        && caps.get("logging").is_none_or(Value::is_object)
        && caps.get("completions").is_none_or(Value::is_object)
        && caps
            .get("resources")
            .is_none_or(|s| flags(s, &["subscribe", "listChanged"]))
        && caps.get("tools").is_none_or(|s| flags(s, &["listChanged"]))
        && caps
            .get("prompts")
            .is_none_or(|s| flags(s, &["listChanged"]))
}

fn discovery(result: &Value) -> Result<Reply, String> {
    result_fields(
        result,
        &[
            "supportedVersions",
            "capabilities",
            "instructions",
            "cacheScope",
            "ttlMs",
        ],
    )?;
    cache_hints(result)?;
    if !capabilities(&result["capabilities"])
        || !result.get("instructions").is_none_or(Value::is_string)
    {
        return Err("invalid discovery result".into());
    }
    let supported_versions = strings(&result["supportedVersions"])?;
    if supported_versions.iter().any(|s| s == REVISION) {
        Ok(Reply::Discovery {
            supported_versions,
            capabilities: result["capabilities"].clone(),
        })
    } else {
        Ok(Reply::Conflict { supported_versions })
    }
}

fn tool_annotations(value: &Value) -> bool {
    flags(
        value,
        &[
            "readOnlyHint",
            "destructiveHint",
            "idempotentHint",
            "openWorldHint",
        ],
    ) && value.get("title").is_none_or(Value::is_string)
}

fn tool(item: &Value) -> bool {
    named(item)
        && item.get("outputSchema").is_none_or(schema)
        && item.get("annotations").is_none_or(tool_annotations)
}

fn event_type(item: &Value) -> bool {
    item["name"].is_string()
        && item["description"].is_string()
        && item.get("title").is_none_or(Value::is_string)
        && schema(&item["payloadSchema"])
        && item["delivery"].as_array().is_some_and(|modes| {
            !modes.is_empty()
                && modes
                    .iter()
                    .all(|m| matches!(m.as_str(), Some("poll" | "push" | "webhook")))
        })
}

fn definitions(value: &Value, valid: fn(&Value) -> bool) -> Result<Vec<Value>, String> {
    let mut page = Vec::new();
    for item in value.as_array().ok_or("expected an MCP page")? {
        let input = &item["inputSchema"];
        if !metadata(item) || !input_schema(input) || !valid(item) {
            return Err("malformed MCP definition".into());
        }
        // The HTTP binding excludes just the definition with bad annotations.
        // Approval is local and checked separately before use, never inferred here.
        if declarations(input).is_ok() {
            page.push(item.clone());
        }
    }
    Ok(page)
}

fn tools(result: &Value) -> Result<Reply, String> {
    result_fields(result, &["tools", "nextCursor", "cacheScope", "ttlMs"])?;
    cache_hints(result)?;
    Ok(Reply::Tools {
        tools: definitions(&result["tools"], tool)?,
        next_cursor: result.get("nextCursor").map(string).transpose()?,
    })
}

fn events(result: &Value) -> Result<Reply, String> {
    result_fields(result, &["events", "nextCursor"])?;
    Ok(Reply::Events {
        events: definitions(&result["events"], event_type)?,
        next_cursor: result.get("nextCursor").map(string).transpose()?,
    })
}

fn occurrence(item: &Value, name: &str) -> bool {
    item["name"] == name
        && item["eventId"].is_string()
        && DATE_TIME.is_valid(&item["timestamp"])
        && item["data"].is_object()
        && (item["cursor"].is_null() || item["cursor"].is_string())
        && metadata(item)
}

fn poll(result: &Value, name: &str) -> Result<Reply, String> {
    result_fields(
        result,
        &["events", "cursor", "truncated", "hasMore", "nextPollMs"],
    )?;
    let events = result["events"].as_array().ok_or("missing poll events")?;
    if !events.iter().all(|e| occurrence(e, name)) {
        return Err("malformed or unrelated occurrence".into());
    }
    Ok(Reply::Poll {
        events: events.clone(),
        cursor: result
            .get("cursor")
            .filter(|v| !v.is_null())
            .map(string)
            .transpose()?,
        truncated: result["truncated"].as_bool().ok_or("invalid truncated")?,
        has_more: result["hasMore"].as_bool().ok_or("invalid hasMore")?,
        next_poll_ms: result["nextPollMs"].as_u64().ok_or("invalid nextPollMs")?,
    })
}

fn annotations(value: &Value) -> bool {
    value.is_object()
        && value.get("lastModified").is_none_or(Value::is_string)
        && value
            .get("priority")
            .is_none_or(|p| p.as_f64().is_some_and(|n| (0.0..=1.0).contains(&n)))
        && value.get("audience").is_none_or(|a| {
            a.as_array().is_some_and(|roles| {
                roles
                    .iter()
                    .all(|role| role == "assistant" || role == "user")
            })
        })
}

fn byte_string(value: &Value) -> bool {
    static BASE64: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$")
            .expect("base64 syntax")
    });
    value.as_str().is_some_and(|s| BASE64.is_match(s))
}

fn resource(value: &Value) -> bool {
    URI.is_valid(&value["uri"])
        && metadata(value)
        && value.get("mimeType").is_none_or(Value::is_string)
}

fn content_block(block: &Value) -> bool {
    if !metadata(block) || !block.get("annotations").is_none_or(annotations) {
        return false;
    }
    match block["type"].as_str() {
        Some("text") => block["text"].is_string(),
        Some("image" | "audio") => byte_string(&block["data"]) && block["mimeType"].is_string(),
        Some("resource_link") => {
            named(block)
                && resource(block)
                && block.get("size").is_none_or(|n| n.is_i64() || n.is_u64())
        }
        Some("resource") => {
            let embedded = &block["resource"];
            resource(embedded) && (embedded["text"].is_string() || byte_string(&embedded["blob"]))
        }
        _ => false,
    }
}

fn read(result: &Value) -> Result<Reply, String> {
    result_fields(result, &["content", "structuredContent", "isError"])?;
    let content = result["content"].as_array().ok_or("missing tool content")?;
    if !content.iter().all(content_block) {
        return Err("malformed content block".into());
    }
    let is_error = match result.get("isError") {
        None => false,
        Some(value) => value.as_bool().ok_or("invalid isError")?,
    };
    Ok(Reply::Read {
        content: content.clone(),
        structured_content: result.get("structuredContent").cloned(),
        is_error,
    })
}

fn choices(items: &Value) -> bool {
    items.as_array().is_some_and(|a| {
        a.iter()
            .all(|v| v["const"].is_string() && v["title"].is_string())
    })
}

fn string_list(value: &Value) -> bool {
    value
        .as_array()
        .is_some_and(|a| a.iter().all(Value::is_string))
}

// Elicitation is a smaller language than a tool schema. An array is only
// allowed as a multi-select, not as a way to request nested forms.
fn form_field(field: &Value) -> bool {
    if !described(field) {
        return false;
    }
    let default = field.get("default");
    match field["type"].as_str() {
        Some("string") => {
            default.is_none_or(Value::is_string)
                && field.get("enum").is_none_or(string_list)
                && field.get("enumNames").is_none_or(string_list)
                && field.get("oneOf").is_none_or(choices)
                && field.get("format").is_none_or(|f| {
                    matches!(f.as_str(), Some("date" | "date-time" | "email" | "uri"))
                })
        }
        Some("boolean") => default.is_none_or(Value::is_boolean),
        Some("number" | "integer") => default.is_none_or(Value::is_number),
        Some("array") => {
            let items = &field["items"];
            default.is_none_or(string_list)
                && (choices(&items["anyOf"])
                    || (items["type"] == "string" && string_list(&items["enum"])))
        }
        _ => false,
    }
}

fn form_request(request: &Value) -> bool {
    let params = &request["params"];
    let schema = &params["requestedSchema"];
    request["method"] == "elicitation/create"
        && request.as_object().is_some_and(|fields| fields.len() == 2)
        && params.get("mode").is_none_or(|mode| mode == "form")
        && params["message"].is_string()
        && input_schema(schema)
        && schema["properties"]
            .as_object()
            .is_some_and(|fields| fields.values().all(form_field))
}

fn input_required(result: &Value) -> Result<Reply, String> {
    result_fields(result, &["inputRequests", "requestState"])?;
    let inputs = result.get("inputRequests");
    let request_state = result.get("requestState").map(string).transpose()?;
    if let Some(requests) = inputs {
        let map = requests
            .as_object()
            .ok_or("expected an input request map")?;
        if !map.values().all(form_request) {
            return Err("invalid or unadvertised input request".into());
        }
    } else if request_state.is_none() {
        return Err("missing input requests and request state".into());
    }
    Ok(Reply::InputRequired {
        input_requests: inputs.cloned(),
        request_state,
    })
}
