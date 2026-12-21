//! The MCP HTTP protected-resource boundary (row `mcp-http-protected-resource`): serves static
//! protected-resource metadata on `GET` at the configured metadata URL and enforces per-request
//! admission on `POST` at the configured resource endpoint. No listen loop, login service, token
//! minting, or credential caching lives here.

mod access;

pub use access::{Access, Resource, Seat, Token};

use crate::Server;
use access::{Configured, Denied, bind_seat, trim_ows, verify_token};
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value, json};
use std::fmt;

/// One incoming HTTP request: method, origin-form target, wire-order headers, and text body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request<'a> {
    pub method: &'a str,
    pub target: &'a str,
    pub headers: &'a [(&'a str, &'a str)],
    pub body: &'a str,
}

/// One outgoing HTTP response: status code, wire headers, and text body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

/// Handle one HTTP request against the configured protected resource `host` at Unix time `now`
/// (seconds), using `access` for fresh local token introspection and issuer-qualified seat lookup.
pub fn handle(
    host: &Resource,
    request: Request<'_>,
    now: u64,
    access: &mut dyn Access,
) -> Response {
    let configured = match Configured::parse(host) {
        Ok(configured) => configured,
        Err(denied) => return denied_response(None, denied),
    };
    match route(&configured, request, now, access) {
        Ok(response) => response,
        Err(denied) => denied_response(Some(&configured), denied),
    }
}

fn route(
    host: &Configured<'_>,
    request: Request<'_>,
    now: u64,
    access: &mut dyn Access,
) -> Result<Response, Denied> {
    let headers = parse_headers(request.headers, request.body.len())?;
    let (path, query) = parse_target(request.target)?;
    if path == host.metadata.path && query.is_none() && request.method == "GET" {
        check_place(host, &host.metadata, &headers)?;
        if !request.body.is_empty() {
            return Err(Denied::BadRequest);
        }
        return Ok(metadata_response(host));
    }
    if path == host.endpoint.path {
        check_place(host, &host.endpoint, &headers)?;
        return route_endpoint(host, request, query, &headers, now, access);
    }
    if path == host.metadata.path {
        check_place(host, &host.metadata, &headers)?;
        return Err(if query.is_some() {
            Denied::NotFound
        } else {
            Denied::MethodNotAllowed("GET")
        });
    }
    if !host.host_matches(&host.endpoint, headers.host)
        && !host.host_matches(&host.metadata, headers.host)
    {
        return Err(Denied::BadRequest);
    }
    if !host.origin_allowed(headers.origin) {
        return Err(Denied::ForbiddenOrigin);
    }
    Err(Denied::NotFound)
}

fn check_place(
    host: &Configured<'_>,
    route: &access::CanonicalUrl,
    headers: &Headers<'_>,
) -> Result<(), Denied> {
    if !host.host_matches(route, headers.host) {
        return Err(Denied::BadRequest);
    }
    if !host.origin_allowed(headers.origin) {
        return Err(Denied::ForbiddenOrigin);
    }
    Ok(())
}

fn route_endpoint(
    host: &Configured<'_>,
    request: Request<'_>,
    query: Option<&str>,
    headers: &Headers<'_>,
    now: u64,
    access: &mut dyn Access,
) -> Result<Response, Denied> {
    if request.method != "POST" {
        return Err(Denied::MethodNotAllowed("POST"));
    }
    if query.is_some() {
        return Err(if headers.authorization.is_none() {
            Denied::Unauthorized {
                invalid_token: false,
            }
        } else {
            Denied::BadRequest
        });
    }
    let bad_media = headers
        .content_type
        .is_some_and(|ct| !is_json_content_type(ct));
    if bad_media {
        return Err(if headers.authorization.is_none() {
            Denied::Unauthorized {
                invalid_token: false,
            }
        } else {
            Denied::UnsupportedMediaType
        });
    }
    let bearer = headers.authorization.map(parse_bearer).transpose()?;
    match bearer {
        None => handle_anonymous(request.body),
        Some(token) => handle_authenticated(host, token, request.body, now, access),
    }
}

fn is_discover_request(value: &Value) -> bool {
    value.as_object().is_some_and(|obj| {
        obj.get("method").and_then(Value::as_str) == Some("server/discover")
            && obj.contains_key("id")
    })
}

fn is_current_envelope(value: &Value) -> bool {
    let meta = value
        .get("params")
        .and_then(|params| params.get("_meta"))
        .and_then(Value::as_object);
    let keys = [
        "io.modelcontextprotocol/protocolVersion",
        "io.modelcontextprotocol/clientCapabilities",
        "io.modelcontextprotocol/clientInfo",
    ];
    meta.is_some_and(|m| keys.iter().any(|k| m.contains_key(*k)))
}

fn handle_anonymous(body: &str) -> Result<Response, Denied> {
    let missing = Denied::Unauthorized {
        invalid_token: false,
    };
    let Ok(value) = parse_json_unique(body) else {
        return Err(missing);
    };
    if has_body_access_token(&value) || !is_discover_request(&value) {
        return Err(missing);
    }
    let answer = Server::answer_discover_static(body, &value).ok_or(missing)?;
    Ok(json_response(200, answer, false))
}

fn handle_authenticated(
    host: &Configured<'_>,
    bearer: &str,
    body: &str,
    now: u64,
    access: &mut dyn Access,
) -> Result<Response, Denied> {
    let parsed_json = parse_json_unique(body);
    if parsed_json.as_ref().is_ok_and(has_body_access_token) {
        return Err(Denied::BadRequest);
    }
    let token = verify_token(host, bearer, now, access)?;
    let value = match parsed_json {
        Ok(value) => value,
        Err(_) => {
            let err = json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": {"code": -32700, "message": "the body is no JSON"}
            });
            return Ok(json_response(400, err.to_string(), true));
        }
    };
    if is_discover_request(&value) {
        let answer = Server::answer_discover_static(body, &value).ok_or(Denied::BadRequest)?;
        return Ok(json_response(200, answer, true));
    }
    let seat = bind_seat(host, &token, access)?;
    seat.check_call(&value, !is_current_envelope(&value))?;
    Ok(match seat.answer(body, &value) {
        Some(answer) => json_response(200, answer, true),
        None => empty_response(202),
    })
}

struct Headers<'a> {
    host: &'a str,
    origin: Option<&'a str>,
    authorization: Option<&'a str>,
    content_type: Option<&'a str>,
}

fn parse_headers<'a>(raw: &[(&'a str, &'a str)], body_len: usize) -> Result<Headers<'a>, Denied> {
    let mut host = None;
    let mut origin = None;
    let mut authorization = None;
    let mut content_length = None;
    let mut content_type = None;
    let mut accept = Vec::new();
    for &(name, value) in raw {
        if !valid_header_name(name) || !valid_header_value(value) {
            return Err(Denied::BadRequest);
        }
        if name.eq_ignore_ascii_case("host") {
            take_once(&mut host, value)?;
        } else if name.eq_ignore_ascii_case("origin") {
            take_once(&mut origin, value)?;
        } else if name.eq_ignore_ascii_case("authorization") {
            take_once(&mut authorization, value)?;
        } else if name.eq_ignore_ascii_case("content-length") {
            take_once(&mut content_length, value)?;
        } else if name.eq_ignore_ascii_case("content-type") {
            take_once(&mut content_type, value)?;
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err(Denied::BadRequest);
        } else if name.eq_ignore_ascii_case("accept") {
            accept.push(value);
        }
    }
    let host = host.ok_or(Denied::BadRequest)?;
    if let Some(len) = content_length
        && parse_content_length(len) != Some(body_len)
    {
        return Err(Denied::BadRequest);
    }
    if !accept.is_empty() && !accepts_json(&accept) {
        return Err(Denied::NotAcceptable);
    }
    Ok(Headers {
        host,
        origin,
        authorization,
        content_type,
    })
}

fn take_once<'a>(slot: &mut Option<&'a str>, value: &'a str) -> Result<(), Denied> {
    if slot.replace(value).is_some() {
        return Err(Denied::BadRequest);
    }
    Ok(())
}

fn valid_header_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(is_tchar)
}

fn is_tchar(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

fn valid_header_value(value: &str) -> bool {
    value
        .bytes()
        .all(|b| b == b'\t' || (b >= 0x20 && b != 0x7f))
}

fn parse_content_length(raw: &str) -> Option<usize> {
    let trimmed = trim_ows(raw);
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    trimmed.parse::<usize>().ok()
}

fn parse_target(target: &str) -> Result<(&str, Option<&str>), Denied> {
    if !target.starts_with('/')
        || target.starts_with("//")
        || target
            .bytes()
            .any(|b| !b.is_ascii_graphic() || matches!(b, b'#' | b'\\'))
    {
        return Err(Denied::BadRequest);
    }
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (target, None),
    };
    if path.split('/').any(|seg| matches!(seg, "." | "..")) {
        return Err(Denied::BadRequest);
    }
    Ok((path, query))
}

fn parse_bearer(raw: &str) -> Result<&str, Denied> {
    let trimmed = trim_ows(raw);
    let missing = Denied::Unauthorized {
        invalid_token: false,
    };
    let Some((scheme, rest)) = trimmed.split_once(' ') else {
        return Err(missing);
    };
    if !scheme.eq_ignore_ascii_case("bearer") {
        return Err(missing);
    }
    let token = rest.trim_start_matches(' ');
    if token.is_empty() {
        return Err(missing);
    }
    if !token
        .bytes()
        .all(|b| b.is_ascii_graphic() && !matches!(b, b',' | b';' | b'"' | b'\\'))
    {
        return Err(Denied::BadRequest);
    }
    Ok(token)
}

fn is_json_content_type(raw: &str) -> bool {
    let mut parts = trim_ows(raw).split(';');
    let Some(media) = parts.next() else {
        return false;
    };
    if !trim_ows(media).eq_ignore_ascii_case("application/json") {
        return false;
    }
    for param in parts {
        let param = trim_ows(param);
        if param.is_empty() {
            continue;
        }
        let Some((name, value)) = param.split_once('=') else {
            return false;
        };
        let name = trim_ows(name);
        let value = trim_ows(value);
        if name.is_empty() || value.is_empty() {
            return false;
        }
        if name.eq_ignore_ascii_case("charset") {
            let unquoted = value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(value);
            if !unquoted.eq_ignore_ascii_case("utf-8") {
                return false;
            }
        }
    }
    true
}

fn accepts_json(values: &[&str]) -> bool {
    let mut exact: Option<f32> = None;
    let mut group: Option<f32> = None;
    let mut any: Option<f32> = None;
    for header in values {
        for item in header.split(',') {
            let mut parts = item.split(';');
            let Some(media) = parts.next().map(trim_ows) else {
                continue;
            };
            let Some(q) = parse_quality(parts) else {
                continue;
            };
            if media.eq_ignore_ascii_case("application/json") {
                exact = Some(exact.map_or(q, |prev| prev.max(q)));
            } else if media.eq_ignore_ascii_case("application/*") {
                group = Some(group.map_or(q, |prev| prev.max(q)));
            } else if media == "*/*" {
                any = Some(any.map_or(q, |prev| prev.max(q)));
            }
        }
    }
    exact.or(group).or(any).is_some_and(|q| q > 0.0)
}

fn parse_quality<'a>(params: impl Iterator<Item = &'a str>) -> Option<f32> {
    let mut q = 1.0_f32;
    for param in params {
        let param = trim_ows(param);
        if param.is_empty() {
            continue;
        }
        let (name, value) = param.split_once('=')?;
        if trim_ows(name).eq_ignore_ascii_case("q") {
            let parsed = trim_ows(value).parse::<f32>().ok()?;
            if !(0.0..=1.0).contains(&parsed) {
                return None;
            }
            q = parsed;
        }
    }
    Some(q)
}

fn has_body_access_token(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            fields.contains_key("access_token") || fields.values().any(has_body_access_token)
        }
        Value::Array(items) => items.iter().any(has_body_access_token),
        _ => false,
    }
}

fn metadata_response(host: &Configured<'_>) -> Response {
    let scopes: Vec<&str> = host.raw.scope.split_ascii_whitespace().collect();
    let body = json!({
        "resource": host.raw.endpoint,
        "authorization_servers": [host.raw.issuer],
        "bearer_methods_supported": ["header"],
        "scopes_supported": scopes,
    })
    .to_string();
    json_response(200, body, false)
}

fn denied_response(host: Option<&Configured<'_>>, denied: Denied) -> Response {
    let (status, code, challenge, allow) = match denied {
        Denied::BadRequest => (400, "invalid_request", None, None),
        Denied::Unauthorized {
            invalid_token: false,
        } => (
            401,
            "unauthorized",
            host.map(|h| {
                format!(
                    "Bearer resource_metadata=\"{}\", scope=\"{}\"",
                    h.raw.metadata_url, h.raw.scope
                )
            }),
            None,
        ),
        Denied::Unauthorized {
            invalid_token: true,
        } => (
            401,
            "invalid_token",
            host.map(|h| {
                format!(
                    "Bearer error=\"invalid_token\", resource_metadata=\"{}\", scope=\"{}\"",
                    h.raw.metadata_url, h.raw.scope
                )
            }),
            None,
        ),
        Denied::ForbiddenOrigin => (403, "forbidden_origin", None, None),
        Denied::InsufficientScope => (
            403,
            "insufficient_scope",
            host.map(|h| {
                format!(
                    "Bearer error=\"insufficient_scope\", scope=\"{}\", resource_metadata=\"{}\"",
                    h.raw.scope, h.raw.metadata_url
                )
            }),
            None,
        ),
        Denied::AccessDenied => (403, "access_denied", None, None),
        Denied::NotFound => (404, "not_found", None, None),
        Denied::MethodNotAllowed(allowed) => (405, "method_not_allowed", None, Some(allowed)),
        Denied::NotAcceptable => (406, "not_acceptable", None, None),
        Denied::UnsupportedMediaType => (415, "unsupported_media_type", None, None),
    };
    let body = json!({"error": code}).to_string();
    let mut headers = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("Content-Length".to_string(), body.len().to_string()),
        ("Cache-Control".to_string(), "no-store".to_string()),
    ];
    if let Some(value) = challenge {
        headers.push(("WWW-Authenticate".to_string(), value));
    }
    if let Some(value) = allow {
        headers.push(("Allow".to_string(), value.to_string()));
    }
    Response {
        status,
        headers,
        body,
    }
}

fn json_response(status: u16, body: String, no_store: bool) -> Response {
    let mut headers = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("Content-Length".to_string(), body.len().to_string()),
    ];
    if no_store {
        headers.push(("Cache-Control".to_string(), "no-store".to_string()));
    }
    Response {
        status,
        headers,
        body,
    }
}

fn empty_response(status: u16) -> Response {
    Response {
        status,
        headers: vec![
            ("Content-Length".to_string(), "0".to_string()),
            ("Cache-Control".to_string(), "no-store".to_string()),
        ],
        body: String::new(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum JsonError {
    DuplicateKey,
    Invalid,
}

/// Parse JSON while rejecting duplicate object keys at any nesting depth so no parser differential
/// can hide a method or field behind an earlier key of the same name. Never returns input bytes in
/// the error.
pub(crate) fn parse_json_unique(input: &str) -> Result<Value, JsonError> {
    serde_json::from_str::<UniqueJson>(input)
        .map(|wrapped| wrapped.0)
        .map_err(|e| {
            if e.to_string().contains("duplicate JSON object key") {
                JsonError::DuplicateKey
            } else {
                JsonError::Invalid
            }
        })
}

struct UniqueJson(Value);

impl<'de> Deserialize<'de> for UniqueJson {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(UniqueVisitor).map(UniqueJson)
    }
}

struct UniqueVisitor;

impl<'de> Visitor<'de> for UniqueVisitor {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("any valid JSON value without duplicate object keys")
    }

    fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
        Ok(Value::Bool(v))
    }

    fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
        Ok(Value::Number(v.into()))
    }

    fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
        Ok(Value::Number(v.into()))
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Value, E> {
        Number::from_f64(v)
            .map(Value::Number)
            .ok_or_else(|| de::Error::custom("non-finite JSON number"))
    }

    fn visit_str<E>(self, v: &str) -> Result<Value, E> {
        Ok(Value::String(v.to_string()))
    }

    fn visit_string<E>(self, v: String) -> Result<Value, E> {
        Ok(Value::String(v))
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element::<UniqueJson>()? {
            items.push(item.0);
        }
        Ok(Value::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut fields = Map::new();
        while let Some((key, value)) = map.next_entry::<String, UniqueJson>()? {
            if fields.insert(key, value.0).is_some() {
                return Err(de::Error::custom("duplicate JSON object key"));
            }
        }
        Ok(Value::Object(fields))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Replies, Server};
    use host_door_client::OwnKey;
    use host_node::forms::Forms;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const NOW: u64 = 1_750_000_000;

    fn resource() -> Resource {
        Resource {
            endpoint: "https://mcp.example.test/mcp".into(),
            metadata_url: "https://mcp.example.test/.well-known/oauth-protected-resource".into(),
            origins: vec!["https://client.example.test".into()],
            issuer: "https://issuer.example.test".into(),
            scope: "notes.read".into(),
        }
    }

    fn discover_body() -> String {
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "server/discover",
            "params": {
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {}
                }
            }
        })
        .to_string()
    }

    fn tools_list_body() -> String {
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {}
                }
            }
        })
        .to_string()
    }

    fn valid_token(host: &Resource) -> Token {
        Token {
            issuer: host.issuer.clone(),
            subject: "alice".into(),
            audience: host.endpoint.clone(),
            scopes: vec![host.scope.clone()],
            expires_at: NOW + 300,
            active: true,
            revoked: false,
        }
    }

    fn make_key(tag: &str) -> OwnKey {
        static N: AtomicUsize = AtomicUsize::new(0);
        let id = N.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "host-mcp-http-test-{tag}-{}-{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let key = OwnKey::make(&dir).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        key
    }

    struct SpyAccess {
        lookups: usize,
        seat_calls: usize,
        lookup_args: Vec<(String, String)>,
        seat_args: Vec<(String, String, String)>,
        token: Option<Token>,
        seat: Option<Seat>,
    }

    impl SpyAccess {
        fn empty() -> Self {
            Self {
                lookups: 0,
                seat_calls: 0,
                lookup_args: Vec::new(),
                seat_args: Vec::new(),
                token: None,
                seat: None,
            }
        }

        fn with_token_and_seat(token: Option<Token>, seat: Option<Seat>) -> Self {
            Self {
                lookups: 0,
                seat_calls: 0,
                lookup_args: Vec::new(),
                seat_args: Vec::new(),
                token,
                seat,
            }
        }
    }

    impl Access for SpyAccess {
        fn lookup(&mut self, issuer: &str, bearer: &str) -> Option<Token> {
            self.lookups += 1;
            self.lookup_args
                .push((issuer.to_string(), bearer.to_string()));
            self.token.clone()
        }

        fn seat(&mut self, issuer: &str, subject: &str, scope: &str) -> Option<&Seat> {
            self.seat_calls += 1;
            self.seat_args
                .push((issuer.to_string(), subject.to_string(), scope.to_string()));
            self.seat.as_ref()
        }
    }

    fn header<'a>(resp: &'a Response, name: &str) -> Option<&'a str> {
        resp.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn assert_no_bearer_leak(resp: &Response, bearer: &str) {
        assert!(
            !resp.body.contains(bearer),
            "bearer leaked in body: {}",
            resp.body
        );
        for (k, v) in &resp.headers {
            assert!(
                !k.contains(bearer) && !v.contains(bearer),
                "bearer leaked in header {k}: {v}"
            );
        }
    }

    #[test]
    fn metadata_is_static_and_never_uses_forwarded_headers_or_access() {
        let host = resource();
        let mut spy = SpyAccess::empty();
        let resp = handle(
            &host,
            Request {
                method: "GET",
                target: "/.well-known/oauth-protected-resource",
                headers: &[
                    ("Host", "mcp.example.test"),
                    ("X-Forwarded-Host", "evil.example.test"),
                    ("Accept", "application/json"),
                ],
                body: "",
            },
            NOW,
            &mut spy,
        );
        assert_eq!(resp.status, 200);
        assert_eq!((spy.lookups, spy.seat_calls), (0, 0));
        let body: Value = serde_json::from_str(&resp.body).unwrap();
        assert_eq!(body["resource"], host.endpoint);
        assert_eq!(body["authorization_servers"], json!([host.issuer]));
        assert_eq!(body["bearer_methods_supported"], json!(["header"]));
        assert!(!resp.body.contains("evil.example.test"));
    }

    #[test]
    fn anonymous_discover_works_without_access_and_rejects_other_methods() {
        let host = resource();
        let mut spy = SpyAccess::empty();
        let body = discover_body();
        let ok = handle(
            &host,
            Request {
                method: "POST",
                target: "/mcp",
                headers: &[
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("Accept", "application/json, text/event-stream"),
                ],
                body: &body,
            },
            NOW,
            &mut spy,
        );
        assert_eq!(ok.status, 200);
        assert_eq!((spy.lookups, spy.seat_calls), (0, 0));
        let parsed: Value = serde_json::from_str(&ok.body).unwrap();
        assert_eq!(parsed["result"]["resultType"], "complete");
        assert_eq!(parsed["result"]["cacheScope"], "public");
        assert!(parsed["result"]["supportedVersions"].is_array());

        let list = tools_list_body();
        let denied = handle(
            &host,
            Request {
                method: "POST",
                target: "/mcp",
                headers: &[
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                ],
                body: &list,
            },
            NOW,
            &mut spy,
        );
        assert_eq!(denied.status, 401);
        assert_eq!((spy.lookups, spy.seat_calls), (0, 0));
        let challenge = header(&denied, "WWW-Authenticate").unwrap();
        assert!(challenge.starts_with("Bearer "));
        assert!(challenge.contains(&format!("resource_metadata=\"{}\"", host.metadata_url)));
    }

    #[test]
    fn host_origin_ambiguous_headers_and_forbidden_credential_sources_fail_closed() {
        let host = resource();
        let list = tools_list_body();
        let secret = "opaque-secret-bearer-value-99";
        let auth = format!("Bearer {secret}");
        let mut spy = SpyAccess::with_token_and_seat(Some(valid_token(&host)), None);

        let cases: Vec<(&str, &str, Vec<(&str, &str)>, String)> = vec![
            (
                "wrong host even with matching X-Forwarded-Host",
                "/mcp",
                vec![
                    ("Host", "evil.example.test"),
                    ("X-Forwarded-Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("Authorization", &auth),
                ],
                list.clone(),
            ),
            (
                "duplicate host",
                "/mcp",
                vec![
                    ("Host", "mcp.example.test"),
                    ("host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("Authorization", &auth),
                ],
                list.clone(),
            ),
            (
                "wrong origin scheme",
                "/mcp",
                vec![
                    ("Host", "mcp.example.test"),
                    ("Origin", "http://client.example.test"),
                    ("Content-Type", "application/json"),
                    ("Authorization", &auth),
                ],
                list.clone(),
            ),
            (
                "wrong origin port",
                "/mcp",
                vec![
                    ("Host", "mcp.example.test"),
                    ("Origin", "https://client.example.test:8443"),
                    ("Content-Type", "application/json"),
                    ("Authorization", &auth),
                ],
                list.clone(),
            ),
            (
                "wildcard origin header",
                "/mcp",
                vec![
                    ("Host", "mcp.example.test"),
                    ("Origin", "*"),
                    ("Content-Type", "application/json"),
                    ("Authorization", &auth),
                ],
                list.clone(),
            ),
            (
                "duplicate authorization",
                "/mcp",
                vec![
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("Authorization", &auth),
                    ("authorization", &auth),
                ],
                list.clone(),
            ),
            (
                "multi-credential authorization",
                "/mcp",
                vec![
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("Authorization", "Bearer one, Bearer two"),
                ],
                list.clone(),
            ),
            (
                "cookie is not authentication",
                "/mcp",
                vec![
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("Cookie", "access_token=opaque-secret-bearer-value-99"),
                ],
                list.clone(),
            ),
            (
                "query access_token without header",
                "/mcp?access_token=opaque-secret-bearer-value-99",
                vec![
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                ],
                list.clone(),
            ),
            (
                "query access_token with header",
                "/mcp?access_token=opaque-secret-bearer-value-99",
                vec![
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("Authorization", &auth),
                ],
                list.clone(),
            ),
            (
                "body access_token without header",
                "/mcp",
                vec![
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                ],
                json!({
                    "access_token": secret,
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/list",
                    "params": {
                        "_meta": {
                            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                            "io.modelcontextprotocol/clientCapabilities": {}
                        }
                    }
                })
                .to_string(),
            ),
            (
                "body access_token with header",
                "/mcp",
                vec![
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("Authorization", &auth),
                ],
                json!({
                    "access_token": secret,
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/list",
                    "params": {
                        "_meta": {
                            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                            "io.modelcontextprotocol/clientCapabilities": {}
                        }
                    }
                })
                .to_string(),
            ),
            (
                "duplicate json key smuggling discover and tools/call",
                "/mcp",
                vec![
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                ],
                r#"{"jsonrpc":"2.0","id":1,"method":"server/discover","method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#.into(),
            ),
        ];

        for (label, target, headers, body) in cases {
            let resp = handle(
                &host,
                Request {
                    method: "POST",
                    target,
                    headers: &headers,
                    body: &body,
                },
                NOW,
                &mut spy,
            );
            assert!(
                (400..500).contains(&resp.status),
                "{label}: expected 4xx, got {} ({})",
                resp.status,
                resp.body
            );
            assert_no_bearer_leak(&resp, secret);
        }
        assert_eq!((spy.lookups, spy.seat_calls), (0, 0));

        let mut wildcard_host = resource();
        wildcard_host.origins = vec!["*".into()];
        let resp = handle(
            &wildcard_host,
            Request {
                method: "POST",
                target: "/mcp",
                headers: &[
                    ("Host", "mcp.example.test"),
                    ("Origin", "https://anything.example.test"),
                    ("Content-Type", "application/json"),
                    ("Authorization", &auth),
                ],
                body: &list,
            },
            NOW,
            &mut spy,
        );
        assert!((400..500).contains(&resp.status));
        assert_eq!((spy.lookups, spy.seat_calls), (0, 0));

        // Exact authority/origin port: explicit :443 does not match canonical https without port.
        let explicit_host = handle(
            &host,
            Request {
                method: "POST",
                target: "/mcp",
                headers: &[
                    ("Host", "mcp.example.test:443"),
                    ("Content-Type", "application/json"),
                ],
                body: &discover_body(),
            },
            NOW,
            &mut spy,
        );
        assert!((400..500).contains(&explicit_host.status));
        let explicit_origin = handle(
            &host,
            Request {
                method: "POST",
                target: "/mcp",
                headers: &[
                    ("Host", "mcp.example.test"),
                    ("Origin", "https://client.example.test:443"),
                    ("Content-Type", "application/json"),
                ],
                body: &discover_body(),
            },
            NOW,
            &mut spy,
        );
        assert_eq!(explicit_origin.status, 403);

        // Absent Content-Type on valid JSON discover succeeds, and a wildcard entry beside a
        // concrete origin never opens other origins.
        let mut mixed_host = resource();
        mixed_host.origins = vec!["https://client.example.test".into(), "*".into()];
        let ok_no_ct = handle(
            &mixed_host,
            Request {
                method: "POST",
                target: "/mcp",
                headers: &[
                    ("Host", "mcp.example.test"),
                    ("Origin", "https://client.example.test"),
                ],
                body: &discover_body(),
            },
            NOW,
            &mut spy,
        );
        assert_eq!(ok_no_ct.status, 200);
        let denied_wildcard = handle(
            &mixed_host,
            Request {
                method: "POST",
                target: "/mcp",
                headers: &[
                    ("Host", "mcp.example.test"),
                    ("Origin", "https://evil.example.test"),
                ],
                body: &discover_body(),
            },
            NOW,
            &mut spy,
        );
        assert_eq!(denied_wildcard.status, 403);
        assert_eq!((spy.lookups, spy.seat_calls), (0, 0));
    }

    #[test]
    fn token_and_seat_checks_reject_unverifiable_expired_mismatched_and_unkeyed() {
        let host = resource();
        let list = tools_list_body();
        let secret = "opaque-secret-token-77";
        let auth = format!("Bearer {secret}");
        let post = Request {
            method: "POST",
            target: "/mcp",
            headers: &[
                ("Host", "mcp.example.test"),
                ("Content-Type", "application/json"),
                ("Authorization", &auth),
            ],
            body: &list,
        };

        let mut bad_tokens: Vec<(&str, Option<Token>, u16)> = vec![
            ("unverifiable", None, 401),
            (
                "inactive",
                Some(Token {
                    active: false,
                    ..valid_token(&host)
                }),
                401,
            ),
            (
                "revoked",
                Some(Token {
                    revoked: true,
                    ..valid_token(&host)
                }),
                401,
            ),
            (
                "expired at boundary",
                Some(Token {
                    expires_at: NOW,
                    ..valid_token(&host)
                }),
                401,
            ),
            (
                "wrong issuer",
                Some(Token {
                    issuer: "https://other.example.test".into(),
                    ..valid_token(&host)
                }),
                401,
            ),
            (
                "wrong audience",
                Some(Token {
                    audience: "https://other.example.test/mcp".into(),
                    ..valid_token(&host)
                }),
                401,
            ),
            (
                "inadequate scope",
                Some(Token {
                    scopes: vec!["other.scope".into()],
                    ..valid_token(&host)
                }),
                403,
            ),
        ];

        for (label, token, expected) in bad_tokens.drain(..) {
            let mut spy = SpyAccess::with_token_and_seat(token, None);
            let resp = handle(&host, post, NOW, &mut spy);
            assert_eq!(resp.status, expected, "{label}: {}", resp.body);
            assert_eq!((spy.lookups, spy.seat_calls), (1, 0), "{label}");
            assert_no_bearer_leak(&resp, secret);
        }

        // Seat exists with matching metadata, but server.key is None -> must fail closed (never ask_raw).
        let unkeyed = Seat {
            issuer: host.issuer.clone(),
            subject: "alice".into(),
            scope: host.scope.clone(),
            server: Server {
                door: PathBuf::from("/nonexistent-door-never-touched"),
                key: None,
                folder: None,
                place: None,
                forms: Forms::walked(&[]),
            },
            replies: Replies::new(0),
        };
        let mut spy = SpyAccess::with_token_and_seat(Some(valid_token(&host)), Some(unkeyed));
        let resp = handle(&host, post, NOW, &mut spy);
        assert_eq!(resp.status, 403);
        assert_eq!((spy.lookups, spy.seat_calls), (1, 1));
        assert_no_bearer_leak(&resp, secret);

        // Seat has a key, but its subject disagrees with the verified token -> fail closed.
        let wrong_subject = Seat {
            issuer: host.issuer.clone(),
            subject: "bob".into(),
            scope: host.scope.clone(),
            server: Server {
                door: PathBuf::from("/nonexistent-door-never-touched"),
                key: Some(make_key("wrong-sub")),
                folder: None,
                place: None,
                forms: Forms::walked(&[]),
            },
            replies: Replies::new(0),
        };
        let mut spy = SpyAccess::with_token_and_seat(Some(valid_token(&host)), Some(wrong_subject));
        let resp = handle(&host, post, NOW, &mut spy);
        assert_eq!(resp.status, 403);
        assert_eq!((spy.lookups, spy.seat_calls), (1, 1));
        assert_no_bearer_leak(&resp, secret);

        // Seat has a key and matching identity, but no bound place -> fail closed.
        let unbound_place = Seat {
            issuer: host.issuer.clone(),
            subject: "alice".into(),
            scope: host.scope.clone(),
            server: Server {
                door: PathBuf::from("/nonexistent-door-never-touched"),
                key: Some(make_key("unbound-place")),
                folder: None,
                place: None,
                forms: Forms::walked(&[]),
            },
            replies: Replies::new(0),
        };
        let mut spy = SpyAccess::with_token_and_seat(Some(valid_token(&host)), Some(unbound_place));
        let resp = handle(&host, post, NOW, &mut spy);
        assert_eq!(resp.status, 403);
        assert_eq!((spy.lookups, spy.seat_calls), (1, 1));
        assert_no_bearer_leak(&resp, secret);

        // Client attempts to override seat's bound place in tools/call -> fail closed 403, 0 door calls.
        let bound_seat = Seat {
            issuer: host.issuer.clone(),
            subject: "alice".into(),
            scope: host.scope.clone(),
            server: Server {
                door: PathBuf::from("/nonexistent-door-never-touched"),
                key: Some(make_key("bound-place")),
                folder: None,
                place: Some(r#"{"world":"home"}"#.into()),
                forms: Forms::walked(&[]),
            },
            replies: Replies::new(0),
        };
        let place_cases = [
            (
                "current mismatched place",
                json!({
                    "jsonrpc": "2.0",
                    "id": 9,
                    "method": "tools/call",
                    "params": {
                        "_meta": {
                            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                            "io.modelcontextprotocol/clientCapabilities": {}
                        },
                        "name": "notes.find",
                        "arguments": {
                            "place": {"world": "other"},
                            "args": {"words": "x"}
                        }
                    }
                })
                .to_string(),
            ),
            (
                "current non-object place",
                json!({
                    "jsonrpc": "2.0",
                    "id": 10,
                    "method": "tools/call",
                    "params": {
                        "_meta": {
                            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                            "io.modelcontextprotocol/clientCapabilities": {}
                        },
                        "name": "notes.find",
                        "arguments": {
                            "place": "other",
                            "args": {"words": "x"}
                        }
                    }
                })
                .to_string(),
            ),
            (
                "legacy stringified mismatched place",
                json!({
                    "jsonrpc": "2.0",
                    "id": 11,
                    "method": "tools/call",
                    "params": {
                        "name": "notes.find",
                        "arguments": r#"{"place":{"world":"other"},"args":{"words":"x"}}"#
                    }
                })
                .to_string(),
            ),
        ];
        let mut spy = SpyAccess::with_token_and_seat(Some(valid_token(&host)), Some(bound_seat));
        for (label, call_body) in place_cases {
            let resp = handle(
                &host,
                Request {
                    method: "POST",
                    target: "/mcp",
                    headers: &[
                        ("Host", "mcp.example.test"),
                        ("Content-Type", "application/json"),
                        ("Authorization", &auth),
                    ],
                    body: &call_body,
                },
                NOW,
                &mut spy,
            );
            assert_eq!(resp.status, 403, "{label}: {}", resp.body);
            assert_no_bearer_leak(&resp, secret);
        }
    }

    #[test]
    fn qualified_restricted_seat_and_credential_confinement() {
        let host = resource();
        let list = tools_list_body();
        let secret = "opaque-confined-bearer-secret-42";
        let auth = format!("Bearer {secret}");
        let post = Request {
            method: "POST",
            target: "/mcp",
            headers: &[
                ("Host", "mcp.example.test"),
                ("Content-Type", "application/json"),
                ("Authorization", &auth),
            ],
            body: &list,
        };

        let seat_with =
            |issuer: &str, subject: &str, scope: &str, key: Option<OwnKey>, place: Option<&str>| {
                Seat {
                    issuer: issuer.into(),
                    subject: subject.into(),
                    scope: scope.into(),
                    server: Server {
                        door: PathBuf::from("/nonexistent-door-never-touched"),
                        key,
                        folder: None,
                        place: place.map(str::to_string),
                        forms: Forms::walked(&[]),
                    },
                    replies: Replies::new(0),
                }
            };

        let valid_place = Some(r#"{"world":"home"}"#);
        let rejected_seats: Vec<(&str, Option<Seat>)> = vec![
            ("absent seat binding", None),
            (
                "different issuer",
                Some(seat_with(
                    "https://other-issuer.example.test",
                    "alice",
                    &host.scope,
                    Some(make_key("diff-issuer")),
                    valid_place,
                )),
            ),
            (
                "wider scope profile",
                Some(seat_with(
                    &host.issuer,
                    "alice",
                    "mcp.read mcp.write",
                    Some(make_key("wider-scope")),
                    valid_place,
                )),
            ),
            (
                "different scope name",
                Some(seat_with(
                    &host.issuer,
                    "alice",
                    "mcp.write",
                    Some(make_key("other-scope")),
                    valid_place,
                )),
            ),
            (
                "mismatched subject",
                Some(seat_with(
                    &host.issuer,
                    "owner",
                    &host.scope,
                    Some(make_key("other-subject")),
                    valid_place,
                )),
            ),
            (
                "missing server.key with valid place",
                Some(seat_with(
                    &host.issuer,
                    "alice",
                    &host.scope,
                    None,
                    valid_place,
                )),
            ),
            (
                "missing server.place with valid key",
                Some(seat_with(
                    &host.issuer,
                    "alice",
                    &host.scope,
                    Some(make_key("no-place")),
                    None,
                )),
            ),
            (
                "empty JSON object server.place",
                Some(seat_with(
                    &host.issuer,
                    "alice",
                    &host.scope,
                    Some(make_key("empty-place")),
                    Some("{}"),
                )),
            ),
            (
                "non-object server.place",
                Some(seat_with(
                    &host.issuer,
                    "alice",
                    &host.scope,
                    Some(make_key("null-place")),
                    Some("null"),
                )),
            ),
            (
                "duplicate-key server.place",
                Some(seat_with(
                    &host.issuer,
                    "alice",
                    &host.scope,
                    Some(make_key("dup-place")),
                    Some(r#"{"world":"a","world":"b"}"#),
                )),
            ),
        ];

        for (label, seat) in rejected_seats {
            let mut spy = SpyAccess::with_token_and_seat(Some(valid_token(&host)), seat);
            let resp = handle(&host, post, NOW, &mut spy);
            assert_eq!(resp.status, 403, "{label}: {}", resp.body);
            assert_eq!(
                spy.lookup_args,
                vec![(host.issuer.clone(), secret.to_string())],
                "{label}"
            );
            assert_eq!(
                spy.seat_args,
                vec![(host.issuer.clone(), "alice".to_string(), host.scope.clone())],
                "{label}"
            );
            for (i, s, sc) in &spy.seat_args {
                assert!(!i.contains(secret) && !s.contains(secret) && !sc.contains(secret));
            }
            assert_no_bearer_leak(&resp, secret);
        }

        // Duplicate-key or malformed JSON body carrying bearer text must never reflect it.
        let dup_body = format!(r#"{{"{secret}":1,"{secret}":2}}"#);
        let mut spy = SpyAccess::with_token_and_seat(Some(valid_token(&host)), None);
        let dup_resp = handle(
            &host,
            Request {
                method: "POST",
                target: "/mcp",
                headers: &[
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("Authorization", &auth),
                ],
                body: &dup_body,
            },
            NOW,
            &mut spy,
        );
        assert_eq!(dup_resp.status, 400, "{}", dup_resp.body);
        assert_eq!(
            spy.lookup_args,
            vec![(host.issuer.clone(), secret.to_string())]
        );
        assert!(spy.seat_args.is_empty());
        assert_no_bearer_leak(&dup_resp, secret);
    }

    #[test]
    fn http_boundary_refuses_start_map_and_hides_local_key_folder() {
        let host = resource();
        let secret = "bearer-secret-local-helper-01";
        let auth = format!("Bearer {secret}");
        let canary = "local-key-folder-canary-987654";

        let dir = std::env::temp_dir().join(format!(
            "host-mcp-http-map-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let key = OwnKey::make(&dir).unwrap();
        std::fs::write(dir.join(host_node::hook::START_MAP), canary).unwrap();

        let seat = Seat {
            issuer: host.issuer.clone(),
            subject: "alice".into(),
            scope: host.scope.clone(),
            server: Server {
                door: PathBuf::from("/nonexistent-door.sock"),
                key: Some(key),
                folder: Some(dir.clone()),
                place: Some(r#"{"room":"home"}"#.into()),
                forms: Forms::walked(&[]),
            },
            replies: Replies::new(0),
        };

        let current_map = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": host_node::hook::MAP_TOOL,
                "arguments": {},
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {}
                }
            }
        })
        .to_string();
        let legacy_map = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": host_node::hook::MAP_TOOL,
                "arguments": {}
            }
        })
        .to_string();

        let mut spy = SpyAccess::with_token_and_seat(Some(valid_token(&host)), Some(seat));
        for body in [&current_map, &legacy_map] {
            let resp = handle(
                &host,
                Request {
                    method: "POST",
                    target: "/mcp",
                    headers: &[
                        ("Host", "mcp.example.test"),
                        ("Content-Type", "application/json"),
                        ("Authorization", &auth),
                    ],
                    body,
                },
                NOW,
                &mut spy,
            );
            assert_eq!(resp.status, 403, "{}", resp.body);
            assert!(
                !resp.body.contains(canary),
                "leaked local start-map: {}",
                resp.body
            );
            assert_no_bearer_leak(&resp, secret);
        }

        // Defense in depth: even direct KeyedServer::answer suppresses local folder reads,
        // while stdio Server::answer_within on the same Server remains unchanged.
        let held_seat = spy.seat.as_ref().unwrap();
        let parsed: Value = serde_json::from_str(&current_map).unwrap();
        let http_direct = held_seat
            .server
            .keyed()
            .unwrap()
            .answer(&held_seat.replies, &current_map, &parsed)
            .unwrap();
        let http_val: Value = serde_json::from_str(&http_direct).unwrap();
        assert_eq!(http_val["result"]["isError"], true, "{http_val}");
        assert!(!http_direct.contains(canary), "{http_direct}");

        let stdio_direct = held_seat
            .server
            .answer_within(&held_seat.replies, &current_map)
            .unwrap();
        let stdio_val: Value = serde_json::from_str(&stdio_direct).unwrap();
        assert_eq!(stdio_val["result"]["isError"], false, "{stdio_val}");
        assert_eq!(stdio_val["result"]["content"][0]["text"], canary);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
