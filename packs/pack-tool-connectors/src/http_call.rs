// PORTED FROM crates/oneiron-server/src/connector_call_host/http_api.rs @ fc850abbb26
//! One call of a tool translated from an API document, as values: the request its admitted [`HttpOperation`] and
//! the frozen arguments make, and what an answer comes to. The transport is the host's (`tools.exit`); nothing here
//! sends. The `Retry-After` rule is from the old `connector_call_host/sent.rs`.
//!
//! The call goes to the installed endpoint and nowhere else: the operation's path is appended under the endpoint's
//! own path, each path argument fills its place as one percent-encoded segment (a `{+name}` place takes a value
//! with `/` in it, each part between them one segment, and only a value its admitted pattern matches whole), and
//! the URL that results is checked to keep the endpoint's origin and path. The JSON body is the `body` member's
//! bytes as the frozen call encodes its arguments, never a re-serialization of a changed value. The operation's
//! repeat-safe header carries the act's key, so a send made again carries the same key.
//!
//! The reply is the tool's outside reply, read up to `reply_bytes`: a 2xx JSON object is its structured content,
//! the body's text its content, and a status outside 2xx an error naming it. A 5xx may have acted, so it is
//! ambiguous; a 429 keeps the provider's wait and is not sent again by the pack.

use std::collections::BTreeMap;

use serde_json::value::RawValue;
use serde_json::{Value, json};
use url::Url;

use crate::bounds::ParseBounds;
use crate::http_operation::{HttpMethod, HttpOperation};
use crate::translate::BODY_ARGUMENT;

pub mod mcp;

/// The request one call sends, before its headers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpCallRequest {
    pub method: HttpMethod,
    pub url: String,
    /// The JSON request body, when the operation takes one and the call gives it.
    pub body: Option<Vec<u8>>,
}

/// The request for `arguments` (the frozen call's JSON object) under `endpoint`. A refusal names the argument;
/// nothing has been sent. `bounds.pattern_bytes` bounds a reserved place's pattern.
pub fn http_call_request(
    endpoint: &str,
    operation: &HttpOperation,
    arguments: &[u8],
    bounds: &ParseBounds,
) -> Result<HttpCallRequest, String> {
    let base = Url::parse(endpoint).map_err(|_| "the installed endpoint is not a URL".to_owned())?;
    let members: BTreeMap<String, &RawValue> =
        serde_json::from_slice(arguments).map_err(|_| "the call's arguments are not a JSON object".to_owned())?;
    let value = |name: &str| -> Result<Option<Value>, String> {
        members
            .get(name)
            .map(|raw| serde_json::from_str::<Value>(raw.get()))
            .transpose()
            .map_err(|_| format!("argument {name} is not JSON"))
    };

    let mut path = String::new();
    let mut rest = operation.path.as_str();
    while let Some(open) = rest.find('{') {
        path.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let close = after.find('}').ok_or_else(|| "the admitted path has an unclosed `{`".to_owned())?;
        let place = &after[..close];
        let (name, reserved) = match place.strip_prefix('+') {
            Some(name) => (name, true),
            None => (place, false),
        };
        let text = match value(name)? {
            Some(argument) => scalar_text(&argument)
                .ok_or_else(|| format!("path argument {name} is not a string, number or boolean"))?,
            None => return Err(format!("path argument {name} is missing")),
        };
        let parts: Vec<&str> = if reserved {
            operation.check_reserved_value(name, &text, bounds.pattern_bytes)?;
            text.split('/').collect()
        } else {
            vec![text.as_str()]
        };
        for (index, part) in parts.iter().enumerate() {
            if part.is_empty() || *part == "." || *part == ".." {
                return Err(format!("path argument {name} is {text:?}, which is no path segment"));
            }
            if index > 0 {
                path.push('/');
            }
            path.push_str(&encode_segment(part));
        }
        rest = &after[close + 1..];
    }
    path.push_str(rest);

    let base_path = base.path().trim_end_matches('/');
    let mut url = base.clone();
    url.set_path(&format!("{base_path}{path}"));
    url.set_query(None);
    url.set_fragment(None);
    let mut pairs = Vec::new();
    for name in &operation.query {
        match value(name)? {
            None | Some(Value::Null) => {}
            Some(Value::Array(items)) => {
                for item in &items {
                    let text = scalar_text(item)
                        .ok_or_else(|| format!("query argument {name} holds a value that is not a scalar"))?;
                    pairs.push((name.as_str(), text));
                }
            }
            Some(argument) => {
                let text = scalar_text(&argument)
                    .ok_or_else(|| format!("query argument {name} is not a scalar or a list of scalars"))?;
                pairs.push((name.as_str(), text));
            }
        }
    }
    if !pairs.is_empty() {
        url.query_pairs_mut().extend_pairs(pairs);
    }
    if url.origin() != base.origin() || !url.path().starts_with(base_path) {
        return Err("the call's URL would leave the installed endpoint".to_owned());
    }

    let body = if operation.json_body { members.get(BODY_ARGUMENT).map(|raw| raw.get().as_bytes().to_vec()) } else { None };
    Ok(HttpCallRequest { method: operation.method, url: url.into(), body })
}

/// The call's own headers: each header argument the frozen call separated out (`header_arguments`, name and
/// value), and the act's repeat-safe key in the operation's repeat-safe header. `None` when a value is no header,
/// an argument names `accept` (which the request sets itself) or the repeat-safe header, or that header has no key
/// to carry. Names come back lower-cased, as the old header map held them.
pub fn request_headers(
    header_arguments: &[(String, String)],
    operation: &HttpOperation,
    repeat_safe_key: Option<&str>,
) -> Option<Vec<(String, String)>> {
    let mut headers: BTreeMap<String, String> = BTreeMap::new();
    for (name, value) in header_arguments {
        if name == "accept" {
            return None;
        }
        let name = http::HeaderName::from_bytes(name.as_bytes()).ok()?;
        http::HeaderValue::from_str(value).ok()?;
        headers.insert(name.as_str().to_owned(), value.clone());
    }
    if let Some(header) = &operation.idempotency_header {
        let name = http::HeaderName::from_bytes(header.as_bytes()).ok()?;
        if headers.contains_key(name.as_str()) {
            return None;
        }
        let key = repeat_safe_key?;
        http::HeaderValue::from_str(key).ok()?;
        headers.insert(name.as_str().to_owned(), key.to_owned());
    }
    Some(headers.into_iter().collect())
}

/// Header names no tool carries: a credential's (the broker places the login) and those the host sets itself.
pub const HEADERS_NO_TOOL_CARRIES: [&str; 8] = ["authorization", "proxy-authorization", "cookie", "host", "content-type", "content-length", "transfer-encoding", "connection"];

/// The `x-mcp-header` declarations of a schema's root properties (the old tool call's `headers.rs`, FIX
/// 8810): each parameter with the header name it goes under, lower-cased: its own for `true`, the given one for a
/// string. `Err` names a declaration this pack does not read (any other value, or one in a branch, a
/// `patternProperties` or an `additionalProperties`): such a tool is kept out, not sent with a header lost.
pub fn declared_header_arguments(schema: &Value) -> Result<Vec<(String, String)>, String> {
    let mut declared = Vec::new();
    for (parameter, property) in schema.get("properties").and_then(Value::as_object).into_iter().flatten() {
        match property.get("x-mcp-header") {
            None | Some(Value::Bool(false)) => {}
            Some(Value::Bool(true)) => declared.push((parameter.clone(), parameter.to_ascii_lowercase())),
            Some(Value::String(name)) => declared.push((parameter.clone(), name.to_ascii_lowercase())),
            Some(_) => return Err(format!("parameter {parameter} declares its header with a value that is no name")),
        }
    }
    let text = schema.to_string();
    if text.matches("\"x-mcp-header\"").count() > declared.len() + schema.get("properties").and_then(Value::as_object).into_iter().flatten().filter(|(_, p)| p.get("x-mcp-header") == Some(&Value::Bool(false))).count() {
        return Err("a header is declared in a branch, a patternProperties or an additionalProperties, which this pack does not send".into());
    }
    Ok(declared)
}

/// A call's JSON arguments with its header arguments taken out: the object without them, and each header's name
/// and value (a string, number or boolean). A header value never travels in the body.
pub fn split_header_arguments(schema: &Value, arguments: &str) -> Result<(String, Vec<(String, String)>), String> {
    let mut object: serde_json::Map<String, Value> = serde_json::from_str(arguments).map_err(|_| "the call's arguments are not a JSON object".to_owned())?;
    let mut headers = Vec::new();
    for (parameter, header) in declared_header_arguments(schema)? {
        if let Some(value) = object.remove(&parameter) {
            headers.push((header, scalar_text(&value).ok_or_else(|| format!("header argument {parameter} is not a string, number or boolean"))?));
        }
    }
    Ok((Value::Object(object).to_string(), headers))
}

/// A tool's reply as the outside gave it: text blocks, the structured content, and whether it is an error.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolReply {
    pub content: Value,
    pub structured_content: Option<Value>,
    pub is_error: bool,
    /// The JSON-RPC error a tool server answered with, in place of a result.
    pub rpc_error: Option<Value>,
}

/// What one HTTP answer comes to.
#[derive(Debug, Clone, PartialEq)]
pub enum HttpAnswer {
    /// The request went and no answer the pack may read came back: it may have acted.
    Ambiguous(&'static str),
    /// Refused for rate before it acted (fix 11025): the send waits, `retry_after_secs` when the provider said.
    RateRefused { retry_after_secs: Option<u64> },
    /// The API answered.
    Replied(ToolReply),
}

/// What the API answered with `status`, its `Retry-After` header and the body the host read. `body_was_cut` says
/// the host stopped reading at `reply_bytes`; a body longer than that is no reply. `now_unix_secs` is the moment an
/// HTTP date in `Retry-After` is read against.
pub fn read_http_answer(
    status: u16,
    retry_after: Option<&str>,
    body: &[u8],
    body_was_cut: bool,
    now_unix_secs: u64,
    bounds: &ParseBounds,
) -> HttpAnswer {
    if (500..600).contains(&status) {
        // The API may have acted before it failed.
        return HttpAnswer::Ambiguous("connector_server_error");
    }
    if status == 429 {
        return HttpAnswer::RateRefused { retry_after_secs: retry_after.and_then(|v| retry_after_secs(v, now_unix_secs)) };
    }
    if body_was_cut || body.len() > bounds.reply_bytes {
        return HttpAnswer::Ambiguous("connector_reply_unreadable");
    }
    HttpAnswer::Replied(http_reply(status, body))
}

/// The reply as the tool's outside reply: the body's text as its content, a 2xx JSON object as its structured
/// content, and a status outside 2xx as an error whose first block names it.
pub fn http_reply(status: u16, bytes: &[u8]) -> ToolReply {
    let success = (200..300).contains(&status);
    let mut content = Vec::new();
    if !success {
        content.push(json!({"type": "text", "text": format!("HTTP {status}")}));
    }
    if !bytes.is_empty() {
        let text = match std::str::from_utf8(bytes) {
            Ok(text) => text.to_owned(),
            Err(_) => format!("({} bytes that are not text)", bytes.len()),
        };
        content.push(json!({"type": "text", "text": text}));
    }
    let structured_content =
        success.then(|| serde_json::from_slice::<Value>(bytes).ok()).flatten().filter(Value::is_object);
    ToolReply { content: Value::Array(content), structured_content, is_error: !success, rpc_error: None }
}

/// The seconds a `Retry-After` value asks for: delta-seconds, or an HTTP date less `now_unix_secs` (zero once it
/// is past); `None` when it does not read.
pub fn retry_after_secs(value: &str, now_unix_secs: u64) -> Option<u64> {
    let value = value.trim();
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(seconds);
    }
    let at = httpdate::parse_http_date(value).ok()?;
    let at = at.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(at.saturating_sub(now_unix_secs))
}

/// A string as itself, a number or a boolean as JSON writes it.
fn scalar_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

/// Every byte but RFC 3986's unreserved ones percent-encoded, so a value is one segment whatever it holds (`/`,
/// `?`, `#`, `%`).
fn encode_segment(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn operation(method: HttpMethod, path: &str, query: &[&str], json_body: bool) -> HttpOperation {
        HttpOperation {
            method,
            path: path.to_owned(),
            query: query.iter().map(|name| (*name).to_owned()).collect(),
            idempotency_header: None,
            json_body,
            reserved_patterns: BTreeMap::new(),
        }
    }

    fn request(endpoint: &str, operation: &HttpOperation, arguments: &[u8]) -> Result<HttpCallRequest, String> {
        http_call_request(endpoint, operation, arguments, &ParseBounds::default())
    }

    #[test]
    fn a_path_argument_is_one_segment_under_the_endpoint() {
        let call = request(
            "http://127.0.0.1:9/api/",
            &operation(HttpMethod::Get, "/notes/{id}", &[], false),
            br#"{"id":"n 1/../x?y#z"}"#,
        )
        .unwrap();
        assert_eq!(
            call.url,
            "http://127.0.0.1:9/api/notes/n%201%2F..%2Fx%3Fy%23z"
        );
        assert!(call.body.is_none());
    }

    #[test]
    fn a_dot_segment_or_a_missing_path_argument_is_refused() {
        let get = operation(HttpMethod::Get, "/notes/{id}", &[], false);
        for arguments in [r#"{"id":".."}"#, r#"{"id":"."}"#, r#"{"id":""}"#, r#"{}"#, r#"[1]"#] {
            assert!(request("http://127.0.0.1:9/api", &get, arguments.as_bytes()).is_err(), "{arguments}");
        }
    }

    #[test]
    fn a_reserved_expansion_takes_slashes_and_keeps_each_part_one_segment() {
        let mut get = operation(HttpMethod::Get, "/v1/{+name}:read", &[], false);
        get.reserved_patterns.insert("name".to_owned(), "spaces/.*".to_owned());
        let call = request("https://chat.example.com/", &get, br#"{"name":"spaces/a b/messages/c?d"}"#).unwrap();
        assert_eq!(call.url, "https://chat.example.com/v1/spaces/a%20b/messages/c%3Fd:read");
        for name in [r#""spaces/../x""#, r#""spaces//x""#, r#""/spaces""#, r#""spaces/.""#] {
            let arguments = format!(r#"{{"name":{name}}}"#);
            assert!(request("https://chat.example.com/", &get, arguments.as_bytes()).is_err(), "{name}");
        }
    }

    /// Fix #7981 P1-1 at the call: a reserved value its admitted pattern does not match whole is refused.
    #[test]
    fn a_reserved_value_its_admitted_pattern_does_not_match_whole_is_refused() {
        let mut delete = operation(HttpMethod::Delete, "/notes/v1/{+name}", &[], false);
        let call = |operation: &HttpOperation, name: &str| {
            let arguments = json!({ "name": name }).to_string();
            request("https://notes.example.com/", operation, arguments.as_bytes())
        };
        assert!(call(&delete, "notes/n1/comments/c1").is_err(), "no admitted pattern takes nothing");
        delete.reserved_patterns.insert("name".to_owned(), "notes/[^/]+/comments/[^/]+".to_owned());
        assert_eq!(call(&delete, "notes/n1/comments/c1").unwrap().url, "https://notes.example.com/notes/v1/notes/n1/comments/c1");
        for name in ["notes/n1", "notes/n1/comments/c1/replies/r1", "x/notes/n1/comments/c1"] {
            assert!(call(&delete, name).is_err(), "{name}");
        }
    }

    #[test]
    fn query_arguments_go_in_order_and_the_body_is_its_own_bytes() {
        let call = request(
            "https://api.example.com",
            &operation(HttpMethod::Post, "/notes", &["tag", "limit", "skip"], true),
            br#"{"tag":["a b","c&d"],"limit":5,"skip":null,"body":{"z": 1,  "a":[true]}}"#,
        )
        .unwrap();
        assert_eq!(call.url, "https://api.example.com/notes?tag=a+b&tag=c%26d&limit=5");
        assert_eq!(call.body.as_deref(), Some(&br#"{"z": 1,  "a":[true]}"#[..]));
    }

    #[test]
    fn the_repeat_safe_header_carries_the_acts_key_and_no_argument_takes_it() {
        let mut post = operation(HttpMethod::Post, "/notes", &[], true);
        post.idempotency_header = Some("Idempotency-Key".to_owned());
        let trace = vec![("x-trace".to_owned(), "t1".to_owned())];
        assert_eq!(
            request_headers(&trace, &post, Some("act-0001")),
            Some(vec![("idempotency-key".to_owned(), "act-0001".to_owned()), ("x-trace".to_owned(), "t1".to_owned())])
        );
        assert_eq!(request_headers(&trace, &post, None), None);
        assert_eq!(request_headers(&[("idempotency-key".to_owned(), "mine".to_owned())], &post, Some("act-0001")), None);
        assert_eq!(request_headers(&[("accept".to_owned(), "*/*".to_owned())], &post, Some("act-0001")), None);
        assert_eq!(request_headers(&[("x-trace".to_owned(), "a\r\nb".to_owned())], &post, Some("act-0001")), None);
    }

    #[test]
    fn a_2xx_object_is_structured_content_and_a_4xx_is_an_error_naming_its_status() {
        let ok = http_reply(200, br#"{"id":"n1","text":"hi"}"#);
        assert!(!ok.is_error);
        assert_eq!(ok.structured_content, Some(json!({"id": "n1", "text": "hi"})));
        assert_eq!(ok.content[0]["text"], r#"{"id":"n1","text":"hi"}"#);
        let list = http_reply(200, br#"[1,2]"#);
        assert_eq!(list.structured_content, None);
        let missing = http_reply(404, br#"{"error":"no note"}"#);
        assert!(missing.is_error && missing.structured_content.is_none());
        assert_eq!(missing.content[0]["text"], "HTTP 404");
        assert_eq!(missing.content[1]["text"], r#"{"error":"no note"}"#);
        let empty = http_reply(204, b"");
        assert_eq!(empty.content, json!([]));
        assert!(!empty.is_error);
    }

    /// Fix 11025: a 429 keeps the provider's wait and is no reply; a 5xx or an unread body is ambiguous.
    #[test]
    fn a_rate_refusal_keeps_its_wait_and_a_server_error_is_ambiguous() {
        let bounds = ParseBounds::default();
        assert_eq!(read_http_answer(503, None, b"", false, 0, &bounds), HttpAnswer::Ambiguous("connector_server_error"));
        assert_eq!(read_http_answer(429, Some(" 30 "), b"", false, 0, &bounds), HttpAnswer::RateRefused { retry_after_secs: Some(30) });
        // Sun, 06 Nov 1994 08:49:37 GMT is 784111777.
        let date = Some("Sun, 06 Nov 1994 08:49:37 GMT");
        assert_eq!(read_http_answer(429, date, b"", false, 784_111_700, &bounds), HttpAnswer::RateRefused { retry_after_secs: Some(77) });
        assert_eq!(read_http_answer(429, date, b"", false, 784_111_800, &bounds), HttpAnswer::RateRefused { retry_after_secs: Some(0) });
        assert_eq!(read_http_answer(429, Some("soon"), b"", false, 0, &bounds), HttpAnswer::RateRefused { retry_after_secs: None });
        assert_eq!(read_http_answer(200, None, b"{}", true, 0, &bounds), HttpAnswer::Ambiguous("connector_reply_unreadable"));
        let small = ParseBounds { reply_bytes: 1, ..ParseBounds::default() };
        assert_eq!(read_http_answer(200, None, b"{}", false, 0, &small), HttpAnswer::Ambiguous("connector_reply_unreadable"));
        assert!(matches!(read_http_answer(200, None, b"{}", false, 0, &bounds), HttpAnswer::Replied(_)));
    }

    /// The header wire of the old `connector_call_host/http_api.rs` (the reading's line 9): a header argument comes
    /// out of the JSON body and travels as its declared header; a declaration this pack cannot send keeps the tool
    /// out; a credential's header is never a tool's.
    #[test]
    fn a_header_argument_leaves_the_body_and_travels_as_its_header_and_a_credentials_header_keeps_the_tool_out() {
        let schema = json!({"type": "object", "properties": {"trace": {"type": "string", "x-mcp-header": "X-Trace"}, "team": {"type": "string", "x-mcp-header": true}, "note": {"type": "string"}}});
        let (body, headers) = split_header_arguments(&schema, r#"{"trace":"t-1","team":"blue","note":"n"}"#).expect("splits");
        assert_eq!((body.as_str(), headers), (r#"{"note":"n"}"#, vec![("team".to_owned(), "blue".to_owned()), ("x-trace".to_owned(), "t-1".to_owned())]));
        assert!(split_header_arguments(&schema, r#"{"trace":{"a":1}}"#).is_err(), "an object is no header value");
        let in_a_branch = json!({"type": "object", "anyOf": [{"properties": {"t": {"type": "string", "x-mcp-header": true}}}]});
        assert!(declared_header_arguments(&in_a_branch).is_err(), "a header in a branch is not sent with a header lost");
        assert_eq!(crate::body::listing::header_finding(&["authorization".to_owned()]).as_deref(), Some(crate::screening::HEADER_NO_TOOL_CARRIES));
        assert_eq!(crate::body::listing::header_finding(&["x-trace".to_owned()]), None);
        assert!(!crate::screening::may_be_lifted(crate::screening::HEADER_NO_TOOL_CARRIES));
    }
}
