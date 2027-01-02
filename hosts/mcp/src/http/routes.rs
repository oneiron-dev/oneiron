//! HTTP routing, transport header validation, media negotiation, and dispatch through
//! `mcp-http-protected-resource` (`access`) to both the current July `2026-07-28` dispatcher and
//! old-style `initialize` clients ("served, never refused").

use super::access::{
    Access, AdmittedSeat, CanonicalUrl, Configured, Denied, RESOURCE_METADATA_WELL_KNOWN,
    bind_seat, trim_ows, verify_token,
};
use super::media::{UploadRequest, UploadRoute, route_upload};
use super::post::{BodyFraming, BodyStream};
use super::{
    JsonError, Request, Response, ResponseBody, WireRequest, WireResponse, parse_json_unique,
};
use crate::{PROTOCOL_VERSIONS, Server};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Current per-request MCP revision served on the HTTP loopback POST binding alongside legacy
/// `initialize` revisions (`PROTOCOL_VERSIONS`).
pub(super) const JULY_REVISION: &str = "2026-07-28";

const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";

const SAFE_INTEGER: u64 = (1 << 53) - 1;

/// Mode distinguishing direct unit/boundary [`super::handle`] calls from the strict wire-level
/// loopback HTTP POST server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    ProtectedResource,
    LoopbackPost,
}

/// Handle one already-framed HTTP request against a validated [`Configured`] protected resource.
pub(super) fn handle_configured(
    host: &Configured<'_>,
    request: Request<'_>,
    now: u64,
    access: &mut dyn Access,
    mode: Mode,
) -> Response {
    let wire = handle_configured_wire(host, request.into(), now, access, mode);
    let body = match wire.body {
        ResponseBody::Text(text) => text,
        ResponseBody::Bytes(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
    };
    Response {
        status: wire.status,
        headers: wire.headers,
        body,
    }
}

/// Handle one already-framed HTTP request preserving raw binary payloads for binary media routes.
pub(super) fn handle_configured_wire(
    host: &Configured<'_>,
    request: WireRequest<'_>,
    now: u64,
    access: &mut dyn Access,
    mode: Mode,
) -> WireResponse {
    match route_wire(host, request, now, access, mode) {
        Ok(response) => response,
        Err(denied) => denied_response(Some(host), denied).into(),
    }
}

/// Handle one binary upload whose head alone was read: `request` carries no body, and `body` reads
/// it from the connection once the caller is admitted.
pub(super) fn handle_configured_upload(
    host: &Configured<'_>,
    request: WireRequest<'_>,
    body: &mut BodyStream<'_>,
    now: u64,
    access: &mut dyn Access,
) -> WireResponse {
    route_upload_head(host, request, body, now, access)
        .unwrap_or_else(|denied| denied_response(Some(host), denied).into())
}

fn route_upload_head(
    host: &Configured<'_>,
    request: WireRequest<'_>,
    body: &mut BodyStream<'_>,
    now: u64,
    access: &mut dyn Access,
) -> Result<WireResponse, Denied> {
    // A body of unknown length comes with no `Content-Length` to compare it with.
    let headers = parse_headers(request.headers, body.declared_len().unwrap_or(0))?;
    let (path, query) = parse_target(request.target)?;
    let route = UploadRoute::of(path).ok_or(Denied::NotFound)?;
    check_place(host, &host.endpoint, &headers)?;
    let upload = UploadRequest::new(route, request, query, &headers);
    route_upload(host, &upload, body, now, access)
}

fn route_wire(
    host: &Configured<'_>,
    request: WireRequest<'_>,
    now: u64,
    access: &mut dyn Access,
    mode: Mode,
) -> Result<WireResponse, Denied> {
    let body_len = request.body.len() as u64;
    let headers = parse_headers(request.headers, body_len)?;
    let (path, query) = parse_target(request.target)?;
    if let Some(blob_hex) = super::media::strip_media_artifact_path(path) {
        check_place(host, &host.endpoint, &headers)?;
        return super::media::route_media(host, request, blob_hex, query, &headers, now, access);
    }
    if let Some(route) = UploadRoute::of(path) {
        check_place(host, &host.endpoint, &headers)?;
        let upload = UploadRequest::new(route, request, query, &headers);
        let mut at_end = |_: &mut [u8]| Ok(0);
        let framing = BodyFraming::Fixed(body_len);
        let mut body = BodyStream::new(request.body, framing, body_len, &mut at_end);
        return route_upload(host, &upload, &mut body, now, access);
    }
    let request = Request {
        method: request.method,
        target: request.target,
        headers: request.headers,
        body: std::str::from_utf8(request.body).map_err(|_| Denied::BadRequest)?,
    };
    if !headers.accept.is_empty() && !accepts_json(&headers.accept) {
        return Err(Denied::NotAcceptable);
    }
    if is_metadata_path(host, path) && query.is_none() && request.method == "GET" {
        check_place(host, &host.metadata, &headers)?;
        if !request.body.is_empty() {
            return Err(Denied::BadRequest);
        }
        return Ok(metadata_response(host).into());
    }
    if path == host.endpoint.path {
        check_place(host, &host.endpoint, &headers)?;
        return route_endpoint(host, request, query, &headers, now, access, mode)
            .map(WireResponse::from);
    }
    if is_metadata_path(host, path) {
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

fn is_metadata_path(host: &Configured<'_>, path: &str) -> bool {
    path == host.metadata.path
        || path == RESOURCE_METADATA_WELL_KNOWN
        || (host.endpoint.path != "/"
            && path
                .strip_prefix(RESOURCE_METADATA_WELL_KNOWN)
                .is_some_and(|suffix| suffix == host.endpoint.path))
}

fn check_place(
    host: &Configured<'_>,
    route: &CanonicalUrl,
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
    mode: Mode,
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
    if headers.content_encoding.is_some() {
        return Err(Denied::UnsupportedMediaType);
    }
    match mode {
        Mode::LoopbackPost => {
            if !headers.content_type.is_some_and(is_json_content_type) {
                return Err(Denied::UnsupportedMediaType);
            }
        }
        Mode::ProtectedResource => {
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
        }
    }
    let bearer = headers.authorization.map(parse_bearer).transpose()?;
    match bearer {
        None => handle_anonymous(headers, request.body),
        Some(token) => handle_authenticated(host, headers, token, request.body, now, access),
    }
}

fn is_discover_request(value: &Value) -> bool {
    value.as_object().is_some_and(|obj| {
        obj.get("method").and_then(Value::as_str) == Some("server/discover")
            && obj.contains_key("id")
    })
}

fn valid_legacy_http_notification(value: &Value) -> bool {
    value.get("id").is_none()
        && value.get("jsonrpc").and_then(Value::as_str) == Some("2.0")
        && value
            .get("method")
            .and_then(Value::as_str)
            .is_some_and(|m| !m.is_empty())
        && matches!(
            value.get("params"),
            None | Some(Value::Null | Value::Object(_) | Value::Array(_))
        )
}

fn valid_legacy_http_request(value: &Value) -> bool {
    let valid_id = match value.get("id") {
        Some(Value::String(_)) => true,
        Some(Value::Number(n)) => n.is_i64() || n.is_u64(),
        _ => false,
    };
    valid_id
        && value.get("jsonrpc").and_then(Value::as_str) == Some("2.0")
        && value
            .get("method")
            .and_then(Value::as_str)
            .is_some_and(|m| !m.is_empty())
        && matches!(
            value.get("params"),
            None | Some(Value::Null | Value::Object(_) | Value::Array(_))
        )
}

fn handle_anonymous(headers: &Headers<'_>, body: &str) -> Result<Response, Denied> {
    let missing = Denied::Unauthorized {
        invalid_token: false,
    };
    let Ok(value) = parse_json_unique(body) else {
        return Err(missing);
    };
    if !value.is_object() || has_body_access_token(&value) || !is_discover_request(&value) {
        return Err(missing);
    }
    if let Some(early) = check_routing_headers(headers, &value)? {
        return Ok(early);
    }
    let answer = Server::answer_discover_static(body, &value).ok_or(missing)?;
    Ok(json_response(200, answer, false))
}

fn handle_authenticated(
    host: &Configured<'_>,
    headers: &Headers<'_>,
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
        Err(JsonError::DuplicateKey) => return Err(Denied::BadRequest),
        Err(JsonError::Invalid) => {
            let err = json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": {"code": -32700, "message": "the body is no JSON"}
            });
            return Ok(json_response(400, err.to_string(), true));
        }
    };
    if !value.is_object() {
        return Err(Denied::BadRequest);
    }
    if let Some(early) = check_routing_headers(headers, &value)? {
        return Ok(early);
    }
    if is_discover_request(&value) {
        let answer = Server::answer_discover_static(body, &value).ok_or(Denied::BadRequest)?;
        return Ok(json_response(200, answer, true));
    }
    let is_current = crate::current::is_current(&value);
    let requested = super::access::requested_call_place(&value, !is_current)?;
    if !access.select_place(requested.as_ref()) {
        return Err(Denied::AccessDenied);
    }
    let seat = bind_seat(host, &token, access)?;
    seat.check_call(&value, !is_current)?;
    if value.get("id").is_none() {
        let valid_notif = if is_current {
            crate::current::valid_http_notification(&value)
        } else {
            valid_legacy_http_notification(&value)
        };
        if !valid_notif {
            return Err(Denied::BadRequest);
        }
        return Ok(empty_response(202));
    }
    if !headers.mcp_params.is_empty() {
        validate_mcp_param_headers(&seat, &value, &headers.mcp_params)?;
    }
    let answer = if is_current {
        seat.answer_current(body, &value)
    } else {
        if !valid_legacy_http_request(&value) {
            return Err(Denied::BadRequest);
        }
        seat.answer_legacy(body, &value)
    };
    Ok(match answer {
        Some(answer) => json_response(200, answer, true),
        None => empty_response(202),
    })
}

/// Cross-check HTTP routing headers (`Mcp-Method`, `Mcp-Name`, `MCP-Protocol-Version`,
/// `Mcp-Param-*`) against the single JSON-RPC object before seat binding or dispatch.
fn check_routing_headers(headers: &Headers<'_>, value: &Value) -> Result<Option<Response>, Denied> {
    let body_method = value.get("method").and_then(Value::as_str);
    if let Some(hdr_method) = headers.mcp_method
        && body_method != Some(hdr_method)
    {
        return Err(Denied::BadRequest);
    }
    let body_name = value
        .get("params")
        .and_then(|p| p.get("name"))
        .and_then(Value::as_str);
    if let Some(hdr_name) = headers.mcp_name.as_deref()
        && body_name != Some(hdr_name)
    {
        return Err(Denied::BadRequest);
    }
    if !headers.mcp_params.is_empty() {
        let valid_op = matches!(body_method, Some("tools/call" | "events/poll"));
        let has_name = body_name.is_some_and(|n| !n.is_empty());
        let has_args = value
            .get("params")
            .and_then(|p| p.get("arguments"))
            .is_some_and(Value::is_object);
        if !valid_op || !has_name || !has_args {
            return Err(Denied::BadRequest);
        }
    }
    if let Some(hdr_version) = headers.protocol_version {
        if crate::current::is_current(value) {
            let body_version = value
                .get("params")
                .and_then(|p| p.get("_meta"))
                .and_then(|m| m.get(VERSION_KEY))
                .and_then(Value::as_str);
            if body_version != Some(hdr_version) {
                return Err(Denied::BadRequest);
            }
            if hdr_version != JULY_REVISION {
                let Some(id) = value.get("id") else {
                    return Err(Denied::BadRequest);
                };
                let err_body = Server::answer_unsupported_version_http(id, hdr_version);
                return Ok(Some(json_response(400, err_body, true)));
            }
        } else {
            // Old-style (`initialize` / legacy) client: `MCP-Protocol-Version` must name one of the
            // legacy revisions served by `initialize` (never `2026-07-28` without a current
            // envelope, never an unknown version). If `initialize` carries `params.protocolVersion`,
            // the header and body must agree.
            if !PROTOCOL_VERSIONS.contains(&hdr_version) {
                return Err(Denied::BadRequest);
            }
            if body_method == Some("initialize")
                && let Some(init_version) = value
                    .get("params")
                    .and_then(|p| p.get("protocolVersion"))
                    .and_then(Value::as_str)
                && init_version != hdr_version
            {
                return Err(Denied::BadRequest);
            }
        }
    }
    Ok(None)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ParamKind {
    String,
    Integer,
    Boolean,
}

struct DeclaredHeader {
    parameter: String,
    alias_lower: String,
    kind: ParamKind,
}

/// Extract valid root `x-mcp-header` declarations from a tool or event `inputSchema` (matching
/// `packs/pack-tool-connectors/src/http_call/mcp.rs`).
fn extract_header_declarations(schema: &Value) -> Result<Vec<DeclaredHeader>, Denied> {
    let Some(props) = schema.get("properties").and_then(Value::as_object) else {
        return Ok(Vec::new());
    };
    let mut seen_aliases = BTreeSet::new();
    let mut out = Vec::new();
    for (param_name, prop) in props {
        let Some(decl) = prop.get("x-mcp-header") else {
            continue;
        };
        let Some(alias_raw) = decl.as_str() else {
            return Err(Denied::BadRequest);
        };
        let alias_lower = alias_raw.to_ascii_lowercase();
        if !allowed_param_alias(&alias_lower) || !seen_aliases.insert(alias_lower.clone()) {
            return Err(Denied::BadRequest);
        }
        let kind = match prop.get("type").and_then(Value::as_str) {
            Some("string") => ParamKind::String,
            Some("integer") => ParamKind::Integer,
            Some("boolean") => ParamKind::Boolean,
            _ => return Err(Denied::BadRequest),
        };
        out.push(DeclaredHeader {
            parameter: param_name.clone(),
            alias_lower,
            kind,
        });
    }
    Ok(out)
}

/// Validate every incoming `Mcp-Param-*` header against the resolved tool's or event's declared
/// `x-mcp-header` root properties and the JSON `params.arguments` object before dispatch.
fn validate_mcp_param_headers(
    seat: &AdmittedSeat<'_>,
    value: &Value,
    mcp_params: &[McpParamHeader<'_>],
) -> Result<(), Denied> {
    let method = value
        .get("method")
        .and_then(Value::as_str)
        .ok_or(Denied::BadRequest)?;
    let name = value
        .get("params")
        .and_then(|p| p.get("name"))
        .and_then(Value::as_str)
        .ok_or(Denied::BadRequest)?;
    let args = value
        .get("params")
        .and_then(|p| p.get("arguments"))
        .and_then(Value::as_object)
        .ok_or(Denied::BadRequest)?;
    let schema = match method {
        "tools/call" => seat.tool_input_schema(name)?.ok_or(Denied::BadRequest)?,
        "events/poll" => crate::current::event_input_schema(name).ok_or(Denied::BadRequest)?,
        _ => return Err(Denied::BadRequest),
    };
    validate_params_against_schema(&schema, args, mcp_params)
}

pub(super) fn validate_params_against_schema(
    schema: &Value,
    args: &serde_json::Map<String, Value>,
    mcp_params: &[McpParamHeader<'_>],
) -> Result<(), Denied> {
    let declared = extract_header_declarations(schema)?;
    for header in mcp_params {
        let Some(binding) = declared
            .iter()
            .find(|d| d.alias_lower == header.alias_lower)
        else {
            return Err(Denied::BadRequest);
        };
        let Some(arg_val) = args.get(&binding.parameter) else {
            return Err(Denied::BadRequest);
        };
        if arg_val.is_null() {
            return Err(Denied::BadRequest);
        }
        let matches = match (binding.kind, arg_val) {
            (ParamKind::String, Value::String(s)) => {
                !s.chars().any(char::is_control) && header.decoded == *s
            }
            (ParamKind::Boolean, Value::Bool(b)) => header.raw == if *b { "true" } else { "false" },
            (ParamKind::Integer, Value::Number(n)) => n
                .as_i64()
                .filter(|i| i.unsigned_abs() <= SAFE_INTEGER)
                .is_some_and(|i| header.raw == i.to_string()),
            _ => false,
        };
        if !matches {
            return Err(Denied::BadRequest);
        }
    }
    Ok(())
}

pub(super) struct McpParamHeader<'a> {
    pub(super) alias_lower: String,
    pub(super) raw: &'a str,
    pub(super) decoded: String,
}

pub(super) struct Headers<'a> {
    host: &'a str,
    origin: Option<&'a str>,
    pub(super) authorization: Option<&'a str>,
    pub(super) content_type: Option<&'a str>,
    pub(super) content_encoding: Option<&'a str>,
    protocol_version: Option<&'a str>,
    mcp_method: Option<&'a str>,
    mcp_name: Option<String>,
    mcp_params: Vec<McpParamHeader<'a>>,
    pub(super) accept: Vec<&'a str>,
    pub(super) if_none_match: Vec<&'a str>,
}

fn parse_headers<'a>(raw: &[(&'a str, &'a str)], body_len: u64) -> Result<Headers<'a>, Denied> {
    let mut host = None;
    let mut origin = None;
    let mut authorization = None;
    let mut content_length = None;
    let mut content_type = None;
    let mut content_encoding = None;
    let mut protocol_version = None;
    let mut mcp_method = None;
    let mut mcp_name_raw = None;
    let mut has_transfer_encoding = false;
    let mut accept = Vec::new();
    let mut if_none_match = Vec::new();
    let mut mcp_params = Vec::new();
    let mut seen_param_aliases = BTreeSet::new();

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
        } else if name.eq_ignore_ascii_case("content-encoding") {
            take_once(&mut content_encoding, value)?;
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            has_transfer_encoding = true;
        } else if name.eq_ignore_ascii_case("expect") {
            return Err(Denied::ExpectationFailed);
        } else if name.eq_ignore_ascii_case("trailer")
            || name.eq_ignore_ascii_case("upgrade")
            || name.eq_ignore_ascii_case("mcp-session-id")
            || name.eq_ignore_ascii_case("last-event-id")
        {
            return Err(Denied::BadRequest);
        } else if name.eq_ignore_ascii_case("mcp-protocol-version") {
            take_once(&mut protocol_version, value)?;
        } else if name.eq_ignore_ascii_case("mcp-method") {
            take_once(&mut mcp_method, value)?;
        } else if name.eq_ignore_ascii_case("mcp-name") {
            take_once(&mut mcp_name_raw, value)?;
        } else if let Some(alias_raw) = strip_ascii_prefix(name, "mcp-param-") {
            let alias_lower = alias_raw.to_ascii_lowercase();
            if !allowed_param_alias(&alias_lower) || !seen_param_aliases.insert(alias_lower.clone())
            {
                return Err(Denied::BadRequest);
            }
            let trimmed = trim_ows(value);
            let decoded = decode_header_value(trimmed)?;
            mcp_params.push(McpParamHeader {
                alias_lower,
                raw: trimmed,
                decoded,
            });
        } else if name.eq_ignore_ascii_case("accept") {
            accept.push(value);
        } else if name.eq_ignore_ascii_case("if-none-match") {
            if_none_match.push(value);
        }
    }

    if has_transfer_encoding {
        return Err(if content_length.is_some() {
            Denied::BadRequest
        } else {
            Denied::NotImplemented
        });
    }
    let host = host.ok_or(Denied::BadRequest)?;
    if let Some(len) = content_length
        && parse_content_length(len) != Some(body_len)
    {
        return Err(Denied::BadRequest);
    }
    let protocol_version = match protocol_version {
        Some(raw_ver) => {
            let trimmed = trim_ows(raw_ver);
            if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_graphic()) {
                return Err(Denied::BadRequest);
            }
            Some(trimmed)
        }
        None => None,
    };
    let mcp_method = match mcp_method {
        Some(raw_method) => {
            let trimmed = trim_ows(raw_method);
            if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_graphic()) {
                return Err(Denied::BadRequest);
            }
            Some(trimmed)
        }
        None => None,
    };
    let mcp_name = match mcp_name_raw {
        Some(raw_name) => {
            let decoded = decode_header_value(trim_ows(raw_name))?;
            if decoded.is_empty() {
                return Err(Denied::BadRequest);
            }
            Some(decoded)
        }
        None => None,
    };
    Ok(Headers {
        host,
        origin,
        authorization,
        content_type,
        content_encoding,
        protocol_version,
        mcp_method,
        mcp_name,
        mcp_params,
        accept,
        if_none_match,
    })
}

fn strip_ascii_prefix<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// Allowed unprefixed lowercase `Mcp-Param-<alias>` name (aligned with
/// `packs/pack-tool-connectors/src/http_call/mcp.rs`).
pub(super) fn allowed_param_alias(alias_lower: &str) -> bool {
    const RESERVED: &[&str] = &[
        "host",
        "authorization",
        "proxy-authorization",
        "cookie",
        "content-type",
        "content-length",
        "content-encoding",
        "transfer-encoding",
        "connection",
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
        "x-real-ip",
    ];
    valid_header_name(alias_lower)
        && !alias_lower.starts_with("mcp-")
        && !alias_lower.starts_with("x-forwarded-")
        && !RESERVED.contains(&alias_lower)
}

/// Decode one Streamable HTTP Value Encoding field value (either plain ASCII without control chars
/// or strict RFC 4648 padded UTF-8 `=?base64?...?=`).
pub(super) fn decode_header_value(raw: &str) -> Result<String, Denied> {
    if let Some(rest) = raw.strip_prefix("=?base64?") {
        let encoded = rest.strip_suffix("?=").ok_or(Denied::BadRequest)?;
        let bytes = decode_base64_strict(encoded).ok_or(Denied::BadRequest)?;
        let text = String::from_utf8(bytes).map_err(|_| Denied::BadRequest)?;
        if text.chars().any(char::is_control) {
            return Err(Denied::BadRequest);
        }
        return Ok(text);
    }
    if !raw.is_ascii() || raw.chars().any(char::is_control) {
        return Err(Denied::BadRequest);
    }
    Ok(raw.to_string())
}

/// Strict RFC 4648 padded base64 decoder rejecting non-alphabet bytes, bad padding, and non-zero
/// unused trailing bits.
fn decode_base64_strict(input: &str) -> Option<Vec<u8>> {
    let bytes = input.as_bytes();
    if bytes.is_empty() {
        return Some(Vec::new());
    }
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let val = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    let last_idx = bytes.len() / 4 - 1;
    for (idx, chunk) in bytes.chunks_exact(4).enumerate() {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        if chunk[2] == b'=' {
            if idx != last_idx || chunk[3] != b'=' || (b & 0x0f) != 0 {
                return None;
            }
            out.push((a << 2) | (b >> 4));
        } else if chunk[3] == b'=' {
            if idx != last_idx {
                return None;
            }
            let c = val(chunk[2])?;
            if (c & 0x03) != 0 {
                return None;
            }
            out.push((a << 2) | (b >> 4));
            out.push((b << 4) | (c >> 2));
        } else {
            let c = val(chunk[2])?;
            let d = val(chunk[3])?;
            out.push((a << 2) | (b >> 4));
            out.push((b << 4) | (c >> 2));
            out.push((c << 6) | d);
        }
    }
    Some(out)
}

fn take_once<'a>(slot: &mut Option<&'a str>, value: &'a str) -> Result<(), Denied> {
    if slot.replace(value).is_some() {
        return Err(Denied::BadRequest);
    }
    Ok(())
}

pub(super) fn valid_header_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(is_tchar)
}

pub(super) fn is_tchar(b: u8) -> bool {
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

pub(super) fn valid_header_value(value: &str) -> bool {
    value
        .bytes()
        .all(|b| b == b'\t' || (b >= 0x20 && b != 0x7f))
}

pub(super) fn parse_content_length(raw: &str) -> Option<u64> {
    let trimmed = trim_ows(raw);
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    trimmed.parse::<u64>().ok()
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

pub(super) fn parse_bearer(raw: &str) -> Result<&str, Denied> {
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

pub(super) fn parse_quality<'a>(params: impl Iterator<Item = &'a str>) -> Option<f32> {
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

pub(super) fn denied_response(host: Option<&Configured<'_>>, denied: Denied) -> Response {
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
        Denied::RequestTimeout => (408, "request_timeout", None, None),
        Denied::Conflict => (409, "conflict", None, None),
        Denied::LengthRequired => (411, "length_required", None, None),
        Denied::PayloadTooLarge => (413, "payload_too_large", None, None),
        Denied::UnsupportedMediaType => (415, "unsupported_media_type", None, None),
        Denied::ExpectationFailed => (417, "expectation_failed", None, None),
        Denied::HeadersTooLarge => (431, "headers_too_large", None, None),
        Denied::InternalError => (500, "internal_error", None, None),
        Denied::NotImplemented => (501, "not_implemented", None, None),
        Denied::HttpVersionNotSupported => (505, "http_version_not_supported", None, None),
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
